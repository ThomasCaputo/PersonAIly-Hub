import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  size,
  type DownloadState,
  type ImageRequest,
  type InstallProgress,
  type MediaLoraChoice,
  type MediaActivity,
  type MediaItem,
  type MediaJob,
  type MediaModelInfo,
  type MediaSettings,
  type MediaStatus,
  type MemoryMode,
  type ModelUse,
  type SdDevice,
  type SdUpdate,
  type SdVariant,
} from "../api";
import { msg, t, tc, tn } from "../i18n";
import { confirmAction } from "../dialogs";
import { InfoTip } from "../components/InfoTip";
import {
  EditSection,
  LoraPicker,
  UserFilesSection,
  editFormOf,
  emptyEditForm,
  modelFor,
  useSetting,
  type EditForm,
} from "./MediaEdit";
import {
  CloudModelFields,
  TargetToggle,
  cloudFormatsFor,
  cloudQualitiesFor,
  resolveCloudSelection,
  type MediaTarget,
} from "./MediaCloud";
import {
  VideoCreateSection,
  emptyCloudVideo,
  localVideoFormFor,
  type CloudVideoForm,
  type LocalVideoForm,
} from "./MediaVideo";
import {
  VideoEditSection,
  emptyVideoEditForm,
  videoEditFormOf,
  type VideoEditForm,
} from "./MediaVideoEdit";

/** Ogni quanto si legge l'avanzamento dei lavori e dei download. */
const POLL_MS = 1000;

const VARIANT_LABEL: Record<SdVariant, string> = {
  cuda: msg("per GPU NVIDIA (CUDA)"),
  vulkan: msg("per GPU NVIDIA, AMD e Intel (Vulkan)"),
  cpu: msg("solo processore"),
};

const MODEL_NOTE: Record<string, string> = {
  "Z-Image Turbo": msg("Veloce (9 passi) e fedele alla descrizione, anche con scritte in italiano e inglese."),
  "FLUX.1 schnell": msg("Velocissimo (4 passi), buono per prove e bozze."),
  "Qwen-Image": msg("Il più preciso con le scritte e le scene complesse, ma lento e pesante."),
  "SDXL base 1.0": msg("Il modello classico: leggero, con tanti stili e LoRA in giro."),
  "Wan 2.2 TI2V 5B": msg("Crea video dal testo, da un'immagine o tra primo e ultimo fotogramma; adatto anche a GPU da 12–16 GB."),
  "Wan 2.2 T2V A14B": msg("Alta qualità dal testo (modello doppio alto/basso rumore), pensato per 24 GB o più di VRAM."),
  "Wan 2.1 VACE 1.3B": msg("Modifica stile e contenuto di un video o lo continua; leggero, adatto anche a GPU da 8–12 GB."),
  "Wan 2.1 VACE 14B": msg("Alta qualità per modificare stile e contenuto di un video; pensato per 24 GB o più di VRAM."),
};

/** Le fasi del motore, come le chiama `sd-server`. */
const STAGE_LABEL: Record<string, string> = {
  preparing: msg("Preparazione"),
  starting: msg("Avvio del motore e caricamento del modello"),
  loading: msg("Caricamento del modello"),
  load: msg("Caricamento del modello"),
  conditioning: msg("Lettura della descrizione"),
  text_encode: msg("Lettura della descrizione"),
  sampling: msg("Creazione"),
  decoding: msg("Rifinitura dell'immagine"),
  vae_decode: msg("Rifinitura dell'immagine"),
  decode: msg("Rifinitura dell'immagine"),
  decoding_video: msg("Lettura dei fotogrammi del video"),
  upscaling: msg("Ingrandimento"),
  uploading: msg("Invio dell'immagine al servizio cloud"),
  cloud: msg("Creazione nel cloud"),
  encoding: msg("Codifica MP4"),
  polling: msg("Creazione video nel cloud"),
  downloading: msg("Download del video"),
};

/** Che cosa ha fatto un lavoro di "Modifica" o "Video", per le schede e la galleria. */
const MODE_LABEL: Record<string, string> = {
  instruct: msg("modificata a parole"),
  inpaint: msg("zona rifatta"),
  outpaint: msg("tela allargata"),
  upscale: msg("ingrandita"),
  createVideo: msg("video"),
  upscaleVideo: msg("video ingrandito"),
  editVideo: msg("video modificato"),
  extendVideo: msg("video continuato"),
};

function modeLabel(request: Partial<ImageRequest>): string | null {
  const mode = request.mode;
  if (!mode || mode === "create") return null;
  if (mode === "upscale") return `${t(MODE_LABEL.upscale)} ×${request.scale ?? 4}`;
  if (mode === "upscaleVideo") return `${t(MODE_LABEL.upscaleVideo)} ×${request.scale ?? 4}`;
  return MODE_LABEL[mode] ? t(MODE_LABEL[mode]) : null;
}

/** I formati proposti: larghezza e altezza in proporzione. */
const FORMATS = [
  { id: "1:1", w: 1, h: 1, label: msg("Quadrato (1:1)") },
  { id: "4:3", w: 4, h: 3, label: msg("Orizzontale (4:3)") },
  { id: "3:4", w: 3, h: 4, label: msg("Verticale (3:4)") },
  { id: "16:9", w: 16, h: 9, label: msg("Panoramico (16:9)") },
  { id: "9:16", w: 9, h: 16, label: msg("Storia (9:16)") },
  { id: "3:2", w: 3, h: 2, label: msg("Foto (3:2)") },
  { id: "2:3", w: 2, h: 3, label: msg("Foto verticale (2:3)") },
] as const;

type FormatId = (typeof FORMATS)[number]["id"] | "custom";

/** Le misure di un formato con l'area del lato di base del modello. */
function formatSize(model: MediaModelInfo, format: FormatId): [number, number] | null {
  const preset = FORMATS.find((f) => f.id === format);
  if (!preset) return null;
  const area = model.baseSide * model.baseSide;
  const align = (v: number) => Math.max(model.sizeMultiple, Math.round(v / model.sizeMultiple) * model.sizeMultiple);
  const w = Math.sqrt((area * preset.w) / preset.h);
  return [align(w), align((w * preset.h) / preset.w)];
}

/** Il modulo di "Crea". */
type Form = {
  model: string;
  prompt: string;
  negativePrompt: string;
  format: FormatId;
  width: number;
  height: number;
  count: number;
  randomSeed: boolean;
  seed: number;
  steps: number;
  cfg: number;
  initImage: string | null;
  strength: number;
  loras: MediaLoraChoice[];
};

function formFor(model: MediaModelInfo, previous?: Form): Form {
  const [width, height] = formatSize(model, "1:1")!;
  return {
    model: model.id,
    prompt: previous?.prompt ?? "",
    negativePrompt: previous?.negativePrompt ?? "",
    format: "1:1",
    width,
    height,
    count: previous?.count ?? 1,
    randomSeed: previous?.randomSeed ?? true,
    seed: previous?.seed ?? 0,
    steps: model.steps,
    cfg: model.cfg,
    initImage: previous?.initImage ?? null,
    strength: previous?.strength ?? 0.75,
    loras: previous?.loras ?? [],
  };
}

function requestOf(form: Form, memory: MemoryMode): ImageRequest {
  return {
    model: form.model,
    prompt: form.prompt,
    negativePrompt: form.negativePrompt,
    width: form.width,
    height: form.height,
    count: form.count,
    seed: form.randomSeed ? null : form.seed,
    steps: form.steps,
    cfg: form.cfg,
    initImage: form.initImage,
    strength: form.initImage ? form.strength : null,
    memory,
    mode: "create",
    loras: form.loras,
  };
}

/** Secondi in "1 min 20 s". */
function duration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return t("{s} s", { s });
  return t("{m} min {s} s", { m: Math.floor(s / 60), s: s % 60 });
}

/** Quanto dovrebbe durare, dalle misure fatte su questo PC (null finché non c'è un lavoro finito). */
function estimate(settings: MediaSettings, model: MediaModelInfo, form: Form): number | null {
  const perStep = settings.timings[model.id];
  if (!perStep) return null;
  const rest = settings.timings[`${model.id}:resto`] ?? 0;
  const mp = (form.width * form.height) / 1_000_000;
  return (perStep * form.steps + rest) * mp * form.count;
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** Il modulo di "Crea" nel cloud. */
type CloudCreateForm = {
  providerId: string | null;
  model: string | null;
  prompt: string;
  format: string;
  quality: string;
  count: number;
  initImage: string | null;
};

function emptyCloudCreate(): CloudCreateForm {
  return {
    providerId: null,
    model: null,
    prompt: "",
    format: "auto",
    quality: "auto",
    count: 1,
    initImage: null,
  };
}

/** Immagini e video con stable-diffusion.cpp o con i servizi cloud (ADR 0040). */
export function MediaArea({
  mode = "all",
  onOpenModels,
}: {
  /** "studio" = solo creazione, modifica, lavori e galleria; "models" = motori, modelli e impostazioni media; "all" = completo. */
  mode?: "studio" | "models" | "all";
  onOpenModels?: () => void;
} = {}) {
  const [tab, setTab] = useState<"images" | "video">("images");
  const [status, setStatus] = useState<MediaStatus | null>(null);
  const [activity, setActivity] = useState<MediaActivity | null>(null);
  const [items, setItems] = useState<MediaItem[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [createTarget, setCreateTarget] = useState<MediaTarget>("local");
  const [form, setForm] = useState<Form | null>(null);
  const [cloudForm, setCloudForm] = useState<CloudCreateForm>(() => emptyCloudCreate());
  const [videoTarget, setVideoTarget] = useState<MediaTarget>("local");
  const [videoView, setVideoView] = useState<"create" | "edit">("create");
  const [videoForm, setVideoForm] = useState<LocalVideoForm | null>(null);
  const [cloudVideoForm, setCloudVideoForm] = useState<CloudVideoForm>(() => emptyCloudVideo());
  const [videoEditForm, setVideoEditForm] = useState<VideoEditForm>(() => emptyVideoEditForm());
  const [view, setView] = useState<"create" | "edit">("create");
  const [editForm, setEditForm] = useState<EditForm>(() => emptyEditForm());
  const finishedDownloads = useRef<Set<string>>(new Set());
  const wasInstalling = useRef(false);
  const seenResults = useRef(0);
  const formRef = useRef<HTMLElement>(null);

  const refresh = useCallback(() => {
    api
      .mediaStatus()
      .then(setStatus)
      .catch((e) => setError(String(e)));
  }, []);

  const refreshItems = useCallback(() => {
    api
      .mediaItems()
      .then(setItems)
      .catch((e) => setError(String(e)));
  }, []);

  const poll = useCallback(() => {
    api
      .mediaActivity()
      .then((next) => {
        setActivity(next);
        const done = next.downloads.filter((d) => d.phase === "done" && !finishedDownloads.current.has(d.id));
        done.forEach((d) => finishedDownloads.current.add(d.id));
        const installing = next.installing || (next.install?.running ?? false);
        const installEnded = wasInstalling.current && !installing;
        wasInstalling.current = installing;
        // Le immagini nuove compaiono nella galleria e i tempi misurati nelle stime.
        const results = next.jobs.reduce((n, j) => n + j.results.length, 0);
        const newResults = results !== seenResults.current;
        seenResults.current = results;
        if (newResults) refreshItems();
        if (done.length > 0 || installEnded || newResults) refresh();
      })
      .catch(() => {});
  }, [refresh, refreshItems]);

  useEffect(() => {
    refresh();
    refreshItems();
    poll();
    const timer = window.setInterval(poll, POLL_MS);
    return () => window.clearInterval(timer);
  }, [refresh, refreshItems, poll]);

  // Il modulo parte dal modello scelto (o dal primo scaricato).
  const readyModels = status?.models.filter((m) => m.ready && m.uses.includes("createImage")) ?? [];
  const readyVideoModels = status?.models.filter((m) => m.ready && m.uses.includes("createVideo")) ?? [];
  useEffect(() => {
    if (!status || form) return;
    const ready = status.models.filter((m) => m.ready && m.uses.includes("createImage"));
    const model = ready.find((m) => m.id === status.settings.model) ?? ready[0] ?? null;
    if (model) setForm(formFor(model));
  }, [status, form]);
  useEffect(() => {
    if (!status || videoForm) return;
    const ready = status.models.filter((m) => m.ready && m.uses.includes("createVideo"));
    const model = ready.find((m) => m.id === status.settings.videoModel) ?? ready[0] ?? null;
    if (model) setVideoForm(localVideoFormFor(model));
  }, [status, videoForm]);

  const act = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
    refresh();
    poll();
  };

  const saveSettings = (patch: Partial<MediaSettings>) => {
    if (!status) return;
    const settings = { ...status.settings, ...patch };
    setStatus({ ...status, settings });
    act(() => api.setMediaSettings(settings));
  };

  /** Rimette nel modulo descrizione e impostazioni di una voce della galleria. */
  const reuse = (item: MediaItem, asStart: boolean) => {
    if (!status) return;
    const r = item.request ?? {};
    // Un video modificato si rifà in Video → Modifica.
    const editedVideo = asStart ? null : videoEditFormOf(r, item.seed);
    if (editedVideo) {
      setVideoEditForm(editedVideo);
      setTab("video");
      setVideoView("edit");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
      return;
    }
    // Un video creato si rifà in Video → Crea.
    if (!asStart && (item.kind === "video" || r.mode === "createVideo")) {
      if (r.providerId) {
        setCloudVideoForm({
          providerId: r.providerId,
          model: r.model ?? item.modelId,
          prompt: item.prompt,
          negativePrompt: item.negativePrompt,
          format: r.cloudFormat ?? "",
          quality: r.cloudQuality ?? "720p",
          durationSecs: r.durationSecs ?? 4,
          initImage: r.initImage ?? null,
          endImage: r.endImage ?? null,
        });
        setVideoTarget("cloud");
      } else {
        const model = status.models.find((m) => m.id === item.modelId && m.ready) ?? readyVideoModels[0];
        if (model) {
          const base = localVideoFormFor(model, videoForm ?? undefined);
          setVideoForm({
            ...base,
            prompt: item.prompt,
            negativePrompt: item.negativePrompt,
            format: "custom",
            width: item.width || base.width,
            height: item.height || base.height,
            durationSecs: r.durationSecs ?? base.durationSecs,
            fps: r.fps ?? base.fps,
            steps: r.steps ?? model.steps,
            cfg: r.cfg ?? model.cfg,
            randomSeed: item.seed === null,
            seed: item.seed ?? 0,
            initImage: r.initImage ?? null,
            endImage: r.endImage ?? null,
            loras: r.loras ?? [],
          });
          setVideoTarget("local");
        }
      }
      setTab("video");
      setVideoView("create");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
      return;
    }
    // Un lavoro di "Modifica" si rifà in "Modifica".
    const edited = asStart ? null : editFormOf(r, item.seed);
    if (edited) {
      setEditForm(edited);
      setTab("images");
      setView("edit");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
      return;
    }
    if (!asStart && r.providerId) {
      setCloudForm({
        providerId: r.providerId,
        model: r.model ?? item.modelId,
        prompt: item.prompt,
        format: r.cloudFormat ?? "auto",
        quality: r.cloudQuality ?? "auto",
        count: 1,
        initImage: r.initImage ?? null,
      });
      setCreateTarget("cloud");
      setTab("images");
      setView("create");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
      return;
    }
    if (asStart && createTarget === "cloud") {
      act(async () => {
        const path = await api.mediaItemPath(item.id);
        setCloudForm((prev) => ({ ...prev, initImage: path }));
      });
      setTab("images");
      setView("create");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
      return;
    }
    const model = status.models.find((m) => m.id === item.modelId && m.ready) ?? readyModels[0];
    if (!model) return;
    const base = formFor(model, form ?? undefined);
    if (asStart) {
      act(async () => {
        const path = await api.mediaItemPath(item.id);
        setForm({ ...base, ...(form ?? {}), model: model.id, initImage: path });
      });
    } else {
      setForm({
        ...base,
        prompt: item.prompt,
        negativePrompt: item.negativePrompt,
        format: "custom",
        width: item.width,
        height: item.height,
        count: 1,
        randomSeed: item.seed === null,
        seed: item.seed ?? 0,
        steps: r.steps ?? model.steps,
        cfg: r.cfg ?? model.cfg,
        // Con la stessa immagine di partenza, se c'era: così esce la stessa.
        initImage: r.initImage ?? null,
        strength: r.strength ?? base.strength,
        loras: r.loras ?? [],
      });
      setCreateTarget("local");
    }
    setTab("images");
    setView("create");
    formRef.current?.scrollIntoView({ behavior: "smooth" });
  };

  /** Porta un'immagine della galleria in Immagini → Modifica o un video in Video → Modifica. */
  const edit = (item: MediaItem) =>
    act(async () => {
      const path = await api.mediaItemPath(item.id);
      if (item.kind === "video") {
        setVideoEditForm((previous) => ({
          ...previous,
          source: path,
          cloudVideoId: item.request?.cloudVideoId ?? null,
        }));
        setTab("video");
        setVideoView("edit");
      } else {
        setEditForm((previous) => ({ ...previous, source: path, maskFile: null }));
        setTab("images");
        setView("edit");
      }
      formRef.current?.scrollIntoView({ behavior: "smooth" });
    });

  /** Usa un'immagine della galleria come primo fotogramma in Video → Crea. */
  const sendToVideo = (item: MediaItem) =>
    act(async () => {
      const path = await api.mediaItemPath(item.id);
      setCloudVideoForm((prev) => ({ ...prev, initImage: path }));
      if (videoForm) {
        setVideoForm({ ...videoForm, initImage: path });
      } else if (readyVideoModels[0]) {
        setVideoForm({ ...localVideoFormFor(readyVideoModels[0]), initImage: path });
      }
      setTab("video");
      setVideoView("create");
      formRef.current?.scrollIntoView({ behavior: "smooth" });
    });

  if (!status) {
    return (
      <div className={mode === "models" ? "pane-body" : "workspace"}>
        {mode !== "models" && (
          <div className="workspace-bar">
            <div className="workspace-title">
              <h1>{t("Immagini e video")}</h1>
            </div>
          </div>
        )}
        <div className="pane-body">
          {error ? <p className="error pre">{tc(error)}</p> : <p className="dim">{t("Caricamento…")}</p>}
        </div>
      </div>
    );
  }

  if (mode === "models") {
    return (
      <div className="workspace-body cols-2">
        <section className="pane">
          <div className="pane-head">
            <h2>{t("Modelli immagini, video e LoRA")}</h2>
          </div>
          <div className="pane-body">
            <ModelsSection status={status} activity={activity} act={act} onUse={(model) => saveSettings(useSetting(model))} />
          </div>
        </section>

        <section className="pane">
          <div className="pane-head">
            <h2>{t("Motore e impostazioni media")}</h2>
          </div>
          <div className="pane-body">
            <EngineSection status={status} activity={activity} act={act} onChange={saveSettings} />
            <SettingsSection status={status} onChange={saveSettings} />
            {error && (
              <p className="error pre" role="alert">
                {tc(error)}
              </p>
            )}
          </div>
        </section>
      </div>
    );
  }

  const activeView = tab === "video" ? videoView : view;
  const setActiveView = (next: "create" | "edit") => (tab === "video" ? setVideoView(next) : setView(next));

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Immagini e video")}</h1>
          <InfoTip
            text={
              tab === "video"
                ? t("Crea e modifica video su questo PC con Wan e Real-ESRGAN (salvati in MP4), oppure con OpenAI Sora o Google Veo.")
                : t("Crea e modifica immagini su questo PC con stable-diffusion.cpp, oppure con un servizio cloud che scegli tu.")
            }
          />
        </div>

        <div className="workspace-tabs" role="tablist">
          <button
            role="tab"
            aria-selected={tab === "images"}
            className={tab === "images" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("images")}
          >
            {t("Immagini")}
          </button>
          <button
            role="tab"
            aria-selected={tab === "video"}
            className={tab === "video" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("video")}
          >
            {t("Video")}
          </button>
        </div>

        <div className="workspace-actions">
          <div className="workspace-tabs" role="tablist">
            <button
              role="tab"
              aria-selected={activeView === "create"}
              className={activeView === "create" ? "workspace-tab active" : "workspace-tab"}
              onClick={() => setActiveView("create")}
            >
              {t("Crea")}
            </button>
            <button
              role="tab"
              aria-selected={activeView === "edit"}
              className={activeView === "edit" ? "workspace-tab active" : "workspace-tab"}
              onClick={() => setActiveView("edit")}
            >
              {t("Modifica")}
            </button>
          </div>
          {onOpenModels && (
            <button className="btn compact" onClick={onOpenModels}>
              {t("Modelli e motore")} ↗
            </button>
          )}
        </div>
      </div>

      <div className="workspace-body cols-2-wide">
        <section className="pane">
          <div className="pane-body">
            {tab === "video" ? (
              videoView === "create" ? (
                <VideoCreateSection
                  sectionRef={formRef}
                  status={status}
                  target={videoTarget}
                  setTarget={setVideoTarget}
                  form={videoForm}
                  setForm={setVideoForm}
                  cloudForm={cloudVideoForm}
                  setCloudForm={setCloudVideoForm}
                  onSettings={saveSettings}
                  onRefresh={refresh}
                  onError={setError}
                  onChange={poll}
                />
              ) : (
                <VideoEditSection
                  sectionRef={formRef}
                  status={status}
                  form={videoEditForm}
                  setForm={setVideoEditForm}
                  onSettings={saveSettings}
                  onRefresh={refresh}
                  onError={setError}
                  onChange={poll}
                />
              )
            ) : view === "create" ? (
              <CreateSection
                sectionRef={formRef}
                status={status}
                target={createTarget}
                setTarget={setCreateTarget}
                form={form}
                setForm={setForm}
                cloudForm={cloudForm}
                setCloudForm={setCloudForm}
                onSettings={saveSettings}
                onRefresh={refresh}
                onError={setError}
                onChange={poll}
              />
            ) : (
              <EditSection
                sectionRef={formRef}
                status={status}
                form={editForm}
                setForm={setEditForm}
                onSettings={saveSettings}
                onRefresh={refresh}
                onError={setError}
                onChange={poll}
              />
            )}
          </div>
        </section>

        <section className="pane">
          <div className="pane-body">
            <JobsSection activity={activity} onError={setError} onChange={poll} />
            <GallerySection items={items} onReuse={reuse} onEdit={edit} onVideo={sendToVideo} onError={setError} onChange={refreshItems} />
            {mode === "all" && (
              <>
                <ModelsSection status={status} activity={activity} act={act} onUse={(model) => saveSettings(useSetting(model))} />
                <SettingsSection status={status} onChange={saveSettings} />
                <EngineSection status={status} activity={activity} act={act} onChange={saveSettings} />
              </>
            )}
          </div>
        </section>
      </div>

      {error && (
        <p className="error pre workspace-error" role="alert">
          {tc(error)}
        </p>
      )}
    </div>
  );
}

// ── Crea ─────────────────────────────────────────────────────────────────

function CreateSection({
  sectionRef,
  status,
  target,
  setTarget,
  form,
  setForm,
  cloudForm,
  setCloudForm,
  onSettings,
  onRefresh,
  onError,
  onChange,
}: {
  sectionRef: React.RefObject<HTMLElement | null>;
  status: MediaStatus;
  target: MediaTarget;
  setTarget: (target: MediaTarget) => void;
  form: Form | null;
  setForm: (form: Form) => void;
  cloudForm: CloudCreateForm;
  setCloudForm: (form: CloudCreateForm) => void;
  onSettings: (patch: Partial<MediaSettings>) => void;
  onRefresh: () => void;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const readyModels = status.models.filter((m) => m.ready && m.uses.includes("createImage"));
  const model = form ? (readyModels.find((m) => m.id === form.model) ?? null) : null;

  if (target === "cloud") {
    const { provider, model: cloudModel } = resolveCloudSelection(status, cloudForm.providerId, cloudForm.model);
    const updateCloud = (patch: Partial<CloudCreateForm>) => setCloudForm({ ...cloudForm, ...patch });
    const pickCloudStart = async () => {
      const picked = await open({
        title: t("Scegli l'immagine di partenza"),
        filters: [{ name: t("Immagini"), extensions: ["png", "jpg", "jpeg"] }],
      });
      if (typeof picked === "string") updateCloud({ initImage: picked });
    };
    const createCloud = async () => {
      if (!provider || !cloudModel) return;
      onError(null);
      try {
        await api.startImageJob({
          model: cloudModel,
          providerId: provider.id,
          cloudFormat: cloudForm.format === "auto" ? null : cloudForm.format,
          cloudQuality: cloudForm.quality === "auto" ? null : cloudForm.quality,
          prompt: cloudForm.prompt,
          negativePrompt: "",
          width: 0,
          height: 0,
          count: Math.min(10, Math.max(1, cloudForm.count)),
          seed: null,
          steps: null,
          cfg: null,
          initImage: cloudForm.initImage,
          strength: null,
          memory: "auto",
          mode: "create",
          loras: [],
        });
      } catch (e) {
        onError(String(e));
      }
      onChange();
    };
    const canSubmit = provider !== null && provider.hasKey && cloudModel !== "" && cloudForm.prompt.trim() !== "";
    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Crea")}</h2>
        <TargetToggle value={target} onChange={setTarget} />
        <CloudModelFields
          idPrefix="create"
          status={status}
          provider={provider}
          model={cloudModel}
          sendsImage={cloudForm.initImage !== null}
          onSelect={(providerId, nextModel) =>
            updateCloud({ providerId, model: nextModel, format: "auto", quality: "auto" })
          }
          onSettings={onSettings}
          onRefresh={onRefresh}
          onError={onError}
        />
        {provider && (
          <>
            <div className="field">
              <label htmlFor="media-cloud-prompt">{t("Descrizione")}</label>
              <textarea
                id="media-cloud-prompt"
                rows={3}
                value={cloudForm.prompt}
                placeholder={t("Che cosa vuoi vedere: soggetto, luogo, luce, stile…")}
                onChange={(e) => updateCloud({ prompt: e.target.value })}
              />
            </div>
            <div className="row media-numbers">
              <div className="field">
                <label htmlFor="media-cloud-format">{t("Formato")}</label>
                <select
                  id="media-cloud-format"
                  value={cloudForm.format}
                  onChange={(e) => updateCloud({ format: e.target.value })}
                >
                  {cloudFormatsFor(provider.service).map((f) => (
                    <option key={f.id} value={f.id}>
                      {t(f.label)}
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="media-cloud-quality">
                  {provider.service === "openAi" ? t("Qualità") : t("Risoluzione")}
                </label>
                <select
                  id="media-cloud-quality"
                  value={cloudForm.quality}
                  onChange={(e) => updateCloud({ quality: e.target.value })}
                >
                  {cloudQualitiesFor(provider.service).map((q) => (
                    <option key={q.id} value={q.id}>
                      {t(q.label)}
                    </option>
                  ))}
                </select>
              </div>
              <div className="field">
                <label htmlFor="media-cloud-count">{t("Quante immagini")}</label>
                <input
                  id="media-cloud-count"
                  type="number"
                  min={1}
                  max={10}
                  value={cloudForm.count}
                  onChange={(e) => updateCloud({ count: Math.max(1, Math.min(10, Number(e.target.value) || 1)) })}
                />
              </div>
            </div>
            <div className="field">
              <span className="row">
                <span>{t("Immagine di partenza")}</span>
                {cloudForm.initImage ? (
                  <>
                    <span className="mono">{fileName(cloudForm.initImage)}</span>
                    <button className="btn-link" onClick={() => updateCloud({ initImage: null })}>
                      {t("Togli")}
                    </button>
                  </>
                ) : (
                  <button className="btn-link" onClick={pickCloudStart}>
                    {t("Scegli…")}
                  </button>
                )}
              </span>
            </div>
            <div className="row">
              <button className="btn primary" disabled={!canSubmit} onClick={createCloud}>
                {t("Crea")}
              </button>
            </div>
          </>
        )}
      </section>
    );
  }

  if (status.active === null || !form || !model) {
    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Crea")}</h2>
        <TargetToggle value={target} onChange={setTarget} />
        <div className="estimate bad">
          {status.active === null
            ? t("Per creare immagini in locale installa stable-diffusion.cpp (in fondo alla pagina) e scarica un modello, oppure passa a Servizio cloud.")
            : t("Scarica un modello di immagini (qui sotto, in Modelli), oppure passa a Servizio cloud.")}
        </div>
      </section>
    );
  }

  const update = (patch: Partial<Form>) => setForm({ ...form, ...patch });
  const megapixels = (form.width * form.height) / 1_000_000;
  const tooLarge = megapixels > model.maxMegapixels * 1.05;
  const expected = estimate(status.settings, model, form);

  const pickStart = async () => {
    const picked = await open({
      title: t("Scegli l'immagine di partenza"),
      filters: [{ name: t("Immagini"), extensions: ["png", "jpg", "jpeg"] }],
    });
    if (typeof picked === "string") update({ initImage: picked });
  };

  const create = async () => {
    onError(null);
    try {
      await api.startImageJob(requestOf(form, "auto"));
    } catch (e) {
      onError(String(e));
    }
    onChange();
  };

  return (
    <section className="section" ref={sectionRef}>
      <h2>{t("Crea")}</h2>
      <TargetToggle value={target} onChange={setTarget} />
      <div className="field">
        <label htmlFor="media-model">{t("Modello")}</label>
        <select
          id="media-model"
          value={model.id}
          onChange={(e) => {
            const next = readyModels.find((m) => m.id === e.target.value);
            if (next) setForm(formFor(next, form));
          }}
        >
          {readyModels.map((m) => (
            <option key={m.id} value={m.id}>
              {m.displayName}
            </option>
          ))}
        </select>
      </div>
      <div className="field">
        <label htmlFor="media-prompt">{t("Descrizione")}</label>
        <textarea
          id="media-prompt"
          rows={3}
          value={form.prompt}
          placeholder={t("Che cosa vuoi vedere: soggetto, luogo, luce, stile…")}
          onChange={(e) => update({ prompt: e.target.value })}
        />
      </div>
      {model.negative && (
        <div className="field">
          <label htmlFor="media-negative">{t("Cosa evitare")}</label>
          <input
            id="media-negative"
            value={form.negativePrompt}
            placeholder={t("Per esempio: sfocato, scritte, mani deformi")}
            onChange={(e) => update({ negativePrompt: e.target.value })}
          />
        </div>
      )}
      <div className="field">
        <label htmlFor="media-format">{t("Formato")}</label>
        <div className="row">
          <select
            id="media-format"
            value={form.format}
            onChange={(e) => {
              const format = e.target.value as FormatId;
              const sized = formatSize(model, format);
              update(sized ? { format, width: sized[0], height: sized[1] } : { format });
            }}
          >
            {FORMATS.map((f) => (
              <option key={f.id} value={f.id}>
                {t(f.label)}
              </option>
            ))}
            <option value="custom">{t("Misure a scelta")}</option>
          </select>
          {form.format === "custom" ? (
            <>
              <input
                type="number"
                aria-label={t("Larghezza")}
                min={64}
                max={4096}
                step={model.sizeMultiple}
                value={form.width}
                onChange={(e) => update({ width: Number(e.target.value) || 0 })}
              />
              <span>×</span>
              <input
                type="number"
                aria-label={t("Altezza")}
                min={64}
                max={4096}
                step={model.sizeMultiple}
                value={form.height}
                onChange={(e) => update({ height: Number(e.target.value) || 0 })}
              />
            </>
          ) : (
            <span className="dim">
              {form.width} × {form.height}
            </span>
          )}
        </div>
        {tooLarge && (
          <span className="dim note block">
            {t("Più grande di quanto {model} è abituato a fare (circa {mp} megapixel): possono uscire soggetti ripetuti.", {
              model: model.name,
              mp: model.maxMegapixels,
            })}
          </span>
        )}
      </div>
      <div className="row media-numbers">
        <div className="field">
          <label htmlFor="media-count">{t("Quante immagini")}</label>
          <input
            id="media-count"
            type="number"
            min={1}
            max={100}
            value={form.count}
            onChange={(e) => update({ count: Math.max(1, Number(e.target.value) || 1) })}
          />
        </div>
        <div className="field">
          <label htmlFor="media-steps">{t("Passi")}</label>
          <input
            id="media-steps"
            type="number"
            min={1}
            max={200}
            value={form.steps}
            onChange={(e) => update({ steps: Math.max(1, Number(e.target.value) || 1) })}
          />
        </div>
        <div className="field">
          <label htmlFor="media-cfg">{t("Aderenza alla descrizione (guidance)")}</label>
          <input
            id="media-cfg"
            type="number"
            min={0}
            max={30}
            step={0.5}
            value={form.cfg}
            onChange={(e) => update({ cfg: Number(e.target.value) || 0 })}
          />
        </div>
      </div>
      <span className="dim note block">
        {t("Passi e guidance partono dai valori consigliati per {model} ({steps} passi, guidance {cfg}).", {
          model: model.name,
          steps: model.steps,
          cfg: model.cfg,
        })}
      </span>
      <div className="field">
        <span className="row">
          <label className="check">
            <input type="radio" checked={form.randomSeed} onChange={() => update({ randomSeed: true })} />
            <span>{t("Seme casuale")}</span>
          </label>
          <label className="check">
            <input type="radio" checked={!form.randomSeed} onChange={() => update({ randomSeed: false })} />
            <span>{t("Seme fisso")}</span>
          </label>
          {!form.randomSeed && (
            <input
              type="number"
              aria-label={t("Seme")}
              min={0}
              max={4294967295}
              value={form.seed}
              onChange={(e) => update({ seed: Math.max(0, Math.floor(Number(e.target.value) || 0)) })}
            />
          )}
        </span>
        <span className="dim note">{t("Con lo stesso seme e le stesse impostazioni esce la stessa immagine.")}</span>
      </div>
      <div className="field">
        <span className="row">
          <span>{t("Immagine di partenza")}</span>
          {form.initImage ? (
            <>
              <span className="mono">{fileName(form.initImage)}</span>
              <button className="btn-link" onClick={() => update({ initImage: null })}>
                {t("Togli")}
              </button>
            </>
          ) : (
            <button className="btn-link" onClick={pickStart}>
              {t("Scegli…")}
            </button>
          )}
        </span>
        {form.initImage && (
          <span className="row">
            <label htmlFor="media-strength">{t("Quanto cambiarla")}</label>
            <input
              id="media-strength"
              type="range"
              min={0.05}
              max={1}
              step={0.05}
              value={form.strength}
              onChange={(e) => update({ strength: Number(e.target.value) })}
            />
            <span className="dim">{Math.round(form.strength * 100)}%</span>
          </span>
        )}
      </div>
      <LoraPicker loras={status.settings.loras} value={form.loras} onChange={(loras) => update({ loras })} />
      <div className="row">
        <button className="btn primary" disabled={form.prompt.trim() === ""} onClick={create}>
          {t("Crea")}
        </button>
        <span className="dim">
          {expected !== null
            ? t("Circa {time} su questo PC.", { time: duration(expected) })
            : t("Il tempo si stima dopo la prima immagine con questo modello.")}
        </span>
      </div>
    </section>
  );
}

// ── Lavori ───────────────────────────────────────────────────────────────

function JobsSection({
  activity,
  onError,
  onChange,
}: {
  activity: MediaActivity | null;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const jobs = [...(activity?.jobs ?? [])].reverse();
  if (jobs.length === 0) return null;
  return (
    <section className="section">
      <h2>{t("Lavori")}</h2>
      {activity?.server && (
        <p className="dim note">{t("Il motore resta acceso con il modello in memoria e si chiude da solo dopo 5 minuti senza lavoro.")}</p>
      )}
      <div className="engine-list" aria-live="polite">
        {jobs.map((job) => (
          <JobCard key={job.id} job={job} onError={onError} onChange={onChange} />
        ))}
      </div>
    </section>
  );
}

function jobLabel(job: MediaJob): string {
  switch (job.phase) {
    case "queued":
      return t("In coda");
    case "running": {
      const stage = STAGE_LABEL[job.stage] ? t(STAGE_LABEL[job.stage]) : t("Al lavoro");
      const isVideoMulti = job.request.mode === "editVideo" || job.request.mode === "extendVideo";
      const image =
        job.request.count > 1
          ? ` · ${
              isVideoMulti
                ? t("pezzo {n} di {total}", { n: Math.max(1, job.image), total: job.request.count })
                : t("immagine {n} di {total}", { n: Math.max(1, job.image), total: job.request.count })
            }`
          : "";
      const step =
        job.stage === "sampling" && job.steps > 0
          ? ` · ${t("passo {step} di {steps}", { step: job.step, steps: job.steps })}`
          : job.stage === "upscaling" && job.steps > 0
            ? ` · ${
                job.request.mode === "upscaleVideo"
                  ? t("fotogramma {step} di {steps}", { step: job.step, steps: job.steps })
                  : t("riquadro {step} di {steps}", { step: job.step, steps: job.steps })
              }`
            : job.progressPercent != null
              ? ` · ${job.progressPercent}%`
              : "";
      return `${stage}${image}${step}`;
    }
    case "done":
      return t("Fatto in {time}", { time: duration(job.elapsedSecs) });
    case "cancelled":
      return t("Interrotto");
    case "failed":
      return job.memoryChoice ? t("Serve più memoria") : t("Non riuscito");
  }
}

function jobPercent(job: MediaJob): number {
  if (job.phase !== "running") return 0;
  if (job.progressPercent != null) return Math.min(100, Math.max(0, job.progressPercent));
  if (job.steps === 0) return 0;
  const count = Math.max(1, job.request.count);
  const image = Math.max(0, job.image - 1);
  const step =
    job.stage === "sampling" || job.stage === "upscaling"
      ? job.step
      : job.stage === "decoding" || job.stage === "vae_decode" || job.stage === "encoding"
        ? job.steps
        : 0;
  return Math.min(100, Math.round(((image + step / job.steps) / count) * 100));
}

function JobCard({
  job,
  onError,
  onChange,
}: {
  job: MediaJob;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [preview, setPreview] = useState<string | null>(null);
  const previewUrl = useRef<string | null>(null);
  const active = job.phase === "queued" || job.phase === "running";

  // L'anteprima nuova sostituisce la vecchia, che si libera.
  useEffect(() => {
    if (job.previewRev === 0 || !active) return;
    let cancelled = false;
    api
      .mediaJobPreview(job.id)
      .then((url) => {
        if (!url) return;
        if (cancelled) {
          URL.revokeObjectURL(url);
          return;
        }
        if (previewUrl.current) URL.revokeObjectURL(previewUrl.current);
        previewUrl.current = url;
        setPreview(url);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [job.id, job.previewRev, active]);
  useEffect(
    () => () => {
      if (previewUrl.current) URL.revokeObjectURL(previewUrl.current);
    },
    [],
  );

  const run = async (action: () => Promise<unknown>) => {
    onError(null);
    try {
      await action();
    } catch (e) {
      onError(String(e));
    }
    onChange();
  };

  const retry = (memory: MemoryMode) =>
    run(async () => {
      await api.startImageJob({ ...job.request, memory });
      await api.dismissMediaJob(job.id);
    });

  const choice = job.memoryChoice;
  const percent = jobPercent(job);

  return (
    <div className={job.phase === "failed" ? "estimate bad" : "estimate"}>
      <div className="hub-progress-head">
        <span>
          <strong>
            {job.request.prompt === ""
              ? (modeLabel(job.request) ?? "")
              : job.request.prompt.length > 80
                ? `${job.request.prompt.slice(0, 80)}…`
                : job.request.prompt}
          </strong>{" "}
          <span className="dim">
            {job.origin !== "local" && `· ${job.origin} `}· {job.modelName}
            {job.request.prompt !== "" && modeLabel(job.request) && ` · ${modeLabel(job.request)}`} · {jobLabel(job)}
            {job.phase === "running" && job.estimateSecs !== null && ` · ${t("{done} di circa {total}", { done: duration(job.elapsedSecs), total: duration(job.estimateSecs) })}`}
            {job.offload && ` · ${t("pesi in RAM")}`}
            {job.freedGpu && ` · ${t("modelli di chat scaricati per il lavoro")}`}
          </span>
        </span>
        <span className="row">
          {active && (
            <button className="btn" onClick={() => run(() => api.cancelMediaJob(job.id))}>
              {t("Interrompi")}
            </button>
          )}
          {!active && (
            <button
              className="conversation-delete"
              aria-label={t("Togli dall'elenco")}
              title={t("Togli dall'elenco")}
              onClick={() => run(() => api.dismissMediaJob(job.id))}
            >
              ×
            </button>
          )}
        </span>
      </div>
      {job.error && <div className="pre">{tc(job.error)}</div>}
      {job.notice && <div className="dim note block pre">{tc(job.notice)}</div>}
      {choice && (
        <div className="row media-memory-choice">
          {choice.canFreeGpu && (
            <button className="btn primary" onClick={() => retry("freeGpu")}>
              {t("Libera la GPU (i modelli di chat tornano dopo)")}
            </button>
          )}
          <button className="btn" onClick={() => retry("offload")}>
            {t("Sposta parti sulla RAM (più lento)")}
          </button>
          <button className="btn-link" onClick={() => run(() => api.dismissMediaJob(job.id))}>
            {t("Annulla")}
          </button>
          {choice.freeBytes > 0 && choice.offloadGpuBytes > choice.freeBytes && (
            <span className="dim note block">
              {t("Anche con la RAM servono circa {need} di VRAM e ne sono liberi {free}: probabilmente non basta, meglio un'immagine più piccola.", {
                need: size(choice.offloadGpuBytes),
                free: size(choice.freeBytes),
              })}
            </span>
          )}
          {choice.offloadRamBytes > choice.ramAvailableBytes && (
            <span className="dim note block">
              {t("Con la RAM servono circa {need} e ne sono liberi {free}: il sistema userà la memoria su disco (swap/paging), molto più lenta.", {
                need: size(choice.offloadRamBytes),
                free: size(choice.ramAvailableBytes),
              })}
            </span>
          )}
        </div>
      )}
      {active && (
        <div
          className="meter-track engine-progress"
          role="progressbar"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={percent}
        >
          <div className={percent > 0 ? "meter-fill" : "meter-fill indeterminate"} style={{ width: `${percent > 0 ? percent : 100}%` }} />
        </div>
      )}
      {active && preview && <img className="media-preview" src={preview} alt={t("Anteprima")} />}
    </div>
  );
}

// ── Galleria ─────────────────────────────────────────────────────────────

function GallerySection({
  items,
  onReuse,
  onEdit,
  onVideo,
  onError,
  onChange,
}: {
  items: MediaItem[];
  onReuse: (item: MediaItem, asStart: boolean) => void;
  onEdit: (item: MediaItem) => void;
  onVideo: (item: MediaItem) => void;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [selected, setSelected] = useState<number | null>(null);
  const item = items.find((i) => i.id === selected) ?? null;

  const run = async (action: () => Promise<unknown>) => {
    onError(null);
    try {
      await action();
    } catch (e) {
      onError(String(e));
    }
    onChange();
  };

  const remove = async (target: MediaItem) => {
    const msgText =
      target.kind === "video"
        ? t("Eliminare questo video? Il file viene cancellato dal disco.")
        : t("Eliminare questa immagine? Il file viene cancellato dal disco.");
    if (!(await confirmAction(msgText))) return;
    if (selected === target.id) setSelected(null);
    run(() => api.deleteMediaItem(target.id));
  };

  return (
    <section className="section">
      <h2>{t("Galleria")}</h2>
      {items.length === 0 && <p className="dim note">{t("Le immagini e i video creati compaiono qui.")}</p>}
      {item && (
        <GalleryDetail
          item={item}
          onReuse={onReuse}
          onEdit={() => onEdit(item)}
          onVideo={() => onVideo(item)}
          onReveal={() => run(() => api.revealMediaItem(item.id))}
          onDelete={() => remove(item)}
          onClose={() => setSelected(null)}
        />
      )}
      <div className="media-grid">
        {items.map((i) => (
          <button
            key={i.id}
            className={i.id === selected ? "media-thumb active" : "media-thumb"}
            title={i.prompt}
            onClick={() => setSelected(i.id === selected ? null : i.id)}
          >
            {i.exists ? (
              <>
                <Thumbnail id={i.id} alt={i.prompt} isVideo={i.kind === "video"} />
                {i.kind === "video" && <span className="media-thumb-badge">{t("Video")}</span>}
              </>
            ) : (
              <span className="dim">{t("File non trovato")}</span>
            )}
          </button>
        ))}
      </div>
    </section>
  );
}

/** Una miniatura che si carica quando arriva sullo schermo. */
function Thumbnail({ id, alt, isVideo }: { id: number; alt: string; isVideo: boolean }) {
  const [url, setUrl] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);

  useEffect(() => {
    let created: string | null = null;
    let cancelled = false;
    const element = ref.current;
    if (!element) return;
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      observer.disconnect();
      api
        .mediaItemThumbnail(id)
        .then((next) => {
          if (cancelled) {
            if (next) URL.revokeObjectURL(next);
            return;
          }
          created = next;
          setUrl(next);
          setLoaded(true);
        })
        .catch(() => !cancelled && setLoaded(true));
    });
    observer.observe(element);
    return () => {
      cancelled = true;
      observer.disconnect();
      if (created) URL.revokeObjectURL(created);
    };
  }, [id]);

  return (
    <span ref={ref}>
      {url ? (
        <img src={url} alt={alt} loading="lazy" />
      ) : loaded && isVideo ? (
        <span className="media-thumb-video">{alt.slice(0, 48) || t("Video")}</span>
      ) : null}
    </span>
  );
}

function GalleryDetail({
  item,
  onReuse,
  onEdit,
  onVideo,
  onReveal,
  onDelete,
  onClose,
}: {
  item: MediaItem;
  onReuse: (item: MediaItem, asStart: boolean) => void;
  onEdit: () => void;
  onVideo: () => void;
  onReveal: () => void;
  onDelete: () => void;
  onClose: () => void;
}) {
  const [url, setUrl] = useState<string | null>(null);
  const [videoFailed, setVideoFailed] = useState(false);
  const isVideo = item.kind === "video";
  const isSequence = isVideo && !item.path.toLowerCase().endsWith(".mp4");

  useEffect(() => {
    let created: string | null = null;
    let cancelled = false;
    setVideoFailed(false);
    if (item.exists && !isSequence) {
      const loader = isVideo ? api.mediaItemVideo(item.id) : api.mediaItemImage(item.id);
      loader
        .then((next) => {
          if (cancelled) {
            if (next) URL.revokeObjectURL(next);
            return;
          }
          created = next;
          setUrl(next);
        })
        .catch(() => {});
    }
    return () => {
      cancelled = true;
      if (created) URL.revokeObjectURL(created);
      setUrl(null);
    };
  }, [item.id, item.exists, isVideo, isSequence]);

  const request = item.request ?? {};
  return (
    <div className="media-detail">
      {url &&
        (isVideo ? (
          videoFailed ? (
            <div className="estimate">
              {t("Impossibile riprodurre il video nell'app (codec non disponibile nel sistema): aprilo dalla cartella.")}
            </div>
          ) : (
            <video
              src={url}
              controls
              playsInline
              loop
              aria-label={item.prompt || t("Video")}
              onError={() => setVideoFailed(true)}
            />
          )
        ) : (
          <img src={url} alt={item.prompt} />
        ))}
      {isSequence && item.exists && (
        <div className="estimate">
          {t("Video salvato come sequenza di PNG: apri la cartella per vedere tutti i fotogrammi.")}
        </div>
      )}
      <div className="media-detail-info">
        {item.prompt && <p>{item.prompt}</p>}
        {item.negativePrompt && (
          <p className="dim">
            {t("Cosa evitare")}: {item.negativePrompt}
          </p>
        )}
        <p className="dim">
          {item.origin !== "local" && `${item.origin} · `}
          {item.modelName}
          {item.width > 0 && item.height > 0 && ` · ${item.width} × ${item.height}`}
          {request.durationSecs != null && ` · ${t("{s} s", { s: request.durationSecs })}`}
          {request.fps != null && ` · ${request.fps} fps`}
          {item.seed !== null && ` · ${t("seme {seed}", { seed: item.seed })}`}
          {request.steps != null && ` · ${t("{n} passi", { n: request.steps })}`}
          {request.cfg != null && ` · ${t("guidance {cfg}", { cfg: request.cfg })}`}
          {request.initImage && ` · ${t("da un'immagine di partenza")}`}
          {request.endImage && ` · ${t("con ultimo fotogramma")}`}
          {modeLabel(request) && ` · ${modeLabel(request)}`}
          {(request.loras?.length ?? 0) > 0 && ` · ${t("con {n} LoRA", { n: request.loras!.length })}`}
        </p>
        <p className="dim mono">{item.path}</p>
        <div className="row">
          <button className="btn" onClick={() => onReuse(item, false)} title={t("Rimette descrizione e impostazioni nel modulo, con lo stesso seme")}>
            {t("Rifai")}
          </button>
          {item.exists && (
            <button className="btn" onClick={onEdit}>
              {t("Modifica")}
            </button>
          )}
          {item.exists && !isVideo && (
            <button className="btn" onClick={() => onReuse(item, true)}>
              {t("Usa come partenza")}
            </button>
          )}
          {item.exists && !isVideo && (
            <button className="btn" onClick={onVideo}>
              {t("Usa per video")}
            </button>
          )}
          {item.exists && (
            <button className="btn" onClick={onReveal}>
              {t("Mostra nella cartella")}
            </button>
          )}
          <button className="btn" onClick={onDelete}>
            {t("Elimina")}
          </button>
          <button className="btn-link" onClick={onClose}>
            {t("Chiudi")}
          </button>
        </div>
      </div>
    </div>
  );
}

// ── Modelli ──────────────────────────────────────────────────────────────

const FIT_LABEL: Record<MediaModelInfo["fit"], string> = {
  gpu: msg("Entra nella GPU"),
  offload: msg("Con una parte in RAM (più lento)"),
  tooBig: msg("Troppo grande per questo PC"),
  cpu: msg("Sul processore (lento)"),
  unmeasured: msg("Memoria della GPU non letta: si prova"),
};

/** I gruppi della sezione Modelli: i modelli del catalogo per uso, poi quelli aggiunti. */
const MODEL_GROUPS: { use: ModelUse; title: string }[] = [
  { use: "createImage", title: msg("Per creare") },
  { use: "editImage", title: msg("Per modificare a parole") },
  { use: "inpaint", title: msg("Per rifare una zona e allargare") },
  { use: "upscale", title: msg("Per ingrandire") },
  { use: "createVideo", title: msg("Per creare video") },
  { use: "editVideo", title: msg("Per modificare video") },
];

function ModelsSection({
  status,
  activity,
  act,
  onUse,
}: {
  status: MediaStatus;
  activity: MediaActivity | null;
  act: (action: () => Promise<unknown>) => Promise<void>;
  onUse: (model: MediaModelInfo) => void;
}) {
  const downloads = activity?.downloads ?? [];
  // Come per i moduli: senza una scelta si usa il consigliato o il primo scaricato.
  const inUse = (model: MediaModelInfo) => {
    const use = model.uses[0] ?? "createImage";
    return modelFor(status, use)?.id === model.id;
  };
  const recommended = (model: MediaModelInfo) => {
    const use = model.uses[0] ?? "createImage";
    return model.id === (use === "createImage" ? status.recommendedModel : status.recommendedByUse[use]);
  };
  const row = (model: MediaModelInfo) => (
    <ModelRow
      key={model.id}
      model={model}
      vram={status.memory.vramTotalBytes !== null}
      inUse={inUse(model)}
      recommended={recommended(model)}
      download={downloads.find((d) => d.id === model.id) ?? null}
      act={act}
      onUse={() => onUse(model)}
    />
  );
  const user = status.models.filter((m) => m.user);
  return (
    <section className="section">
      <h2>{t("Modelli")}</h2>
      {MODEL_GROUPS.map((group) => {
        const models = status.models.filter((m) => !m.user && m.uses[0] === group.use);
        if (models.length === 0) return null;
        return (
          <div key={group.use}>
            <h3>{t(group.title)}</h3>
            {group.use === "inpaint" && (
              <p className="dim note">{t("Per rifare una zona vanno bene anche i modelli per creare; questi sono fatti apposta e riescono meglio.")}</p>
            )}
            <div className="engine-list">{models.map(row)}</div>
          </div>
        );
      })}
      <h3>{t("Aggiunti da te")}</h3>
      {user.length > 0 && <div className="engine-list">{user.map(row)}</div>}
      <UserFilesSection status={status} act={act} />
      <p className="dim note">
        {t("Da Hugging Face, controllati con la loro impronta. I file in comune tra più modelli si scaricano una volta sola. La memoria indicata è una stima per un'immagine alla misura di base.")}
      </p>
    </section>
  );
}

function ModelRow({
  model,
  vram,
  inUse,
  recommended,
  download,
  act,
  onUse,
}: {
  model: MediaModelInfo;
  vram: boolean;
  inUse: boolean;
  recommended: boolean;
  download: DownloadState | null;
  act: (action: () => Promise<unknown>) => Promise<void>;
  onUse: () => void;
}) {
  const downloading = download?.phase === "downloading";
  const note = model.user ? null : MODEL_NOTE[model.name];
  const partial = !model.ready && model.missingBytes < model.downloadBytes;
  // Si elimina solo ciò che non serve ad altri modelli scaricati.
  const ownFiles = model.files.some((f) => f.ready && !f.shared);
  return (
    <div className="folder whisper-model">
      <span>
        <strong>{model.displayName}</strong>
        {recommended && <span className="badge">{t("Consigliato per questo PC")}</span>}
        {inUse && model.ready && <span className="badge">{t("In uso")}</span>}
        <span className="dim">
          {" "}
          · {model.ready ? size(model.downloadBytes) : model.user ? t("file non trovato") : t("{size} da scaricare", { size: size(model.missingBytes) })}
          {vram && ` · ${t("circa {size} di VRAM", { size: size(model.vramBytes) })}`}
          {" · "}
          {t(FIT_LABEL[model.fit])}
        </span>
        {note && <span className="dim note block">{t(note)}</span>}
        {model.user ? (
          <span className="dim note block">
            {t("Aggiunto da te: la licenza è quella di chi l'ha pubblicato.")}
            {model.files.length > 1 && ` ${t("Gli altri file vengono dal modello del catalogo di base.")}`}
          </span>
        ) : (
          <span className="dim note block">
            {t("Licenza")}:{" "}
            <button
              type="button"
              className="btn-link"
              title={model.licenseUrl}
              onClick={() => api.openExternal(model.licenseUrl).catch(() => {})}
            >
              {model.license}
            </button>
            {!model.commercial && <strong> · {t("uso commerciale vietato")}</strong>}
            {partial && ` · ${t("alcuni file ci sono già")}`}
          </span>
        )}
        {download && <ModelDownload download={download} />}
      </span>
      <span className="row">
        {model.ready && !inUse && (
          <button className="btn-link" onClick={onUse}>
            {t("Usa")}
          </button>
        )}
        {!model.ready && !downloading && !model.user && (
          <button className="btn" onClick={() => act(() => api.startMediaModelDownload(model.id))}>
            {download?.phase === "cancelled" ? t("Riprendi") : t("Scarica")}
          </button>
        )}
        {(model.ready || ownFiles || model.user) && !downloading && (
          <button
            className="btn-link"
            onClick={async () => {
              const question = model.user
                ? t("Togliere {name}? La sua copia nella cartella dei modelli viene cancellata; il file che avevi scelto resta.", {
                    name: model.displayName,
                  })
                : t("Eliminare {name} dal disco? I file in comune con altri modelli restano.", {
                    name: model.displayName,
                  });
              if (await confirmAction(question)) act(() => api.removeMediaModel(model.id));
            }}
          >
            {t("Elimina")}
          </button>
        )}
      </span>
    </div>
  );
}

function ModelDownload({ download }: { download: DownloadState }) {
  const percent = download.totalBytes > 0 ? Math.round((download.doneBytes / download.totalBytes) * 100) : 0;
  if (download.phase === "done") return null;
  return (
    <span className="block whisper-download">
      <span className="hub-progress-head">
        <span className={download.phase === "failed" ? "error" : "dim"}>
          {download.phase === "downloading" &&
            t("Download: {percent}% ({done} di {total})", {
              percent,
              done: size(download.doneBytes),
              total: size(download.totalBytes),
            })}
          {download.phase === "downloading" && <span className="mono"> · {download.file}</span>}
          {download.phase === "cancelled" && t("Download interrotto al {percent}%.", { percent })}
          {download.phase === "failed" && (download.error ? tc(download.error) : t("Download non riuscito."))}
        </span>
        {download.phase === "downloading" ? (
          <button className="btn-link" onClick={() => api.cancelMediaDownload(download.id)}>
            {t("Interrompi")}
          </button>
        ) : (
          <button className="btn-link" onClick={() => api.dismissMediaDownload(download.id)}>
            {t("Togli dall'elenco")}
          </button>
        )}
      </span>
      {download.phase === "downloading" && (
        <span className="meter-track engine-progress block">
          <span className="meter-fill block" style={{ width: `${percent}%` }} />
        </span>
      )}
    </span>
  );
}

// ── Impostazioni ─────────────────────────────────────────────────────────

function SettingsSection({
  status,
  onChange,
}: {
  status: MediaStatus;
  onChange: (patch: Partial<MediaSettings>) => void;
}) {
  const settings = status.settings;
  const readyCloud = status.cloudProviders.filter((p) => p.hasKey && p.models.length > 0);
  const toolCloudProvider = readyCloud.find((p) => p.id === settings.toolProviderId) ?? null;
  const toolCloudModel =
    toolCloudProvider?.models.find((m) => m.id === settings.toolCloudModel)?.id ??
    toolCloudProvider?.models[0]?.id ??
    "";
  const pickFolder = async () => {
    const picked = await open({ directory: true, title: t("Scegli la cartella per le immagini") });
    if (typeof picked === "string") onChange({ outputDir: picked });
  };
  return (
    <section className="section">
      <h2>{t("Impostazioni")}</h2>
      <div className="field">
        <label htmlFor="media-tool-target">{t("Strumenti in chat, agenti e companion (create_image / edit_image)")}</label>
        <div className="row">
          <select
            id="media-tool-target"
            value={toolCloudProvider?.id ?? ""}
            onChange={(e) => {
              const id = e.target.value;
              if (!id) {
                onChange({ toolProviderId: null, toolCloudModel: null });
              } else {
                const chosen = readyCloud.find((p) => p.id === id);
                onChange({ toolProviderId: id, toolCloudModel: chosen?.models[0]?.id ?? null });
              }
            }}
          >
            <option value="">{t("Questo PC (modelli scelti nella pagina)")}</option>
            {readyCloud.map((p) => (
              <option key={p.id} value={p.id}>
                {t("{name} (servizio cloud)", { name: p.name })}
              </option>
            ))}
          </select>
          {toolCloudProvider && (
            <select
              aria-label={t("Modello cloud per gli strumenti")}
              value={toolCloudModel}
              onChange={(e) => onChange({ toolCloudModel: e.target.value || null })}
            >
              {toolCloudProvider.models.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
          )}
        </div>
        <span className="dim note">
          {toolCloudProvider
            ? t("Con un servizio cloud, descrizione e immagini lasciano il PC: ogni chiamata chiede sempre conferma prima di partire.")
            : t("Usa i modelli locali scelti in questa pagina, senza internet. Le immagini create compaiono in chat e finiscono nella galleria.")}
        </span>
      </div>
      <div className="field">
        <span>{t("Cartella delle immagini")}</span>
        <span className="row">
          <span className="mono">{status.outputDir}</span>
          <button className="btn-link" onClick={pickFolder}>
            {t("Cambia…")}
          </button>
          {settings.outputDir && (
            <button className="btn-link" onClick={() => onChange({ outputDir: null })}>
              {t("Torna a quella di base")}
            </button>
          )}
        </span>
      </div>
      <div className="field">
        <label className="check">
          <input type="checkbox" checked={settings.pngMetadata} onChange={(e) => onChange({ pngMetadata: e.target.checked })} />
          <span>{t("Scrivi descrizione e impostazioni dentro i PNG")}</span>
        </label>
        <span className="dim note">
          {t("Altri programmi (per esempio ComfyUI) le leggono. Toglile se condividi le immagini e non vuoi far vedere la descrizione.")}
        </span>
      </div>
    </section>
  );
}

// ── Motore ───────────────────────────────────────────────────────────────

function EngineSection({
  status,
  activity,
  act,
  onChange,
}: {
  status: MediaStatus;
  activity: MediaActivity | null;
  act: (action: () => Promise<unknown>) => void;
  onChange: (patch: Partial<MediaSettings>) => void;
}) {
  const [choice, setChoice] = useState<SdVariant | null>(null);
  const [devices, setDevices] = useState<SdDevice[] | null>(null);
  const [update, setUpdate] = useState<SdUpdate | null>(null);
  const [checking, setChecking] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const picked = choice ?? status.settings.variant ?? status.recommendedVariant;
  const pickedSize = status.variants.find((v) => v.variant === picked)?.downloadBytes ?? 0;
  const installed = new Set(status.engines.map((e) => e.variant));
  const current = activity?.install ?? null;
  const busy = (activity?.installing ?? false) || (current?.running ?? false);
  const progress: InstallProgress | null = busy ? (current?.progress ?? null) : null;
  const failed = current && !current.running && current.error ? current : null;
  const percent = progress ? Math.round((progress.doneBytes / Math.max(1, progress.totalBytes)) * 100) : 0;

  // I dispositivi della versione in uso: per scegliere la GPU se ce n'è più d'una.
  useEffect(() => {
    if (status.active === null || busy) return;
    let cancelled = false;
    api
      .mediaDevices()
      .then((list) => !cancelled && setDevices(list))
      .catch(() => !cancelled && setDevices(null));
    return () => {
      cancelled = true;
    };
  }, [status.active, busy]);

  const check = async () => {
    setChecking(true);
    setUpdateError(null);
    try {
      setUpdate(await api.checkSdUpdate(true));
    } catch (e) {
      setUpdateError(String(e));
    }
    setChecking(false);
  };

  return (
    <section className="section">
      <h2>{t("Motore")}</h2>
      {status.engines.length === 0 && !busy && (
        <div className="estimate bad">
          {tn("Per creare immagini serve {engine}, che non è ancora installato.", { engine: <strong>stable-diffusion.cpp</strong> })}
        </div>
      )}
      {status.engines.length > 0 && (
        <div className="engine-list">
          {status.engines.map((engine) => {
            const inUse = engine.dirName === status.active;
            return (
              <div key={engine.dirName} className="folder">
                <span>
                  <span className="mono">{engine.dirName}</span>
                  {engine.variant && <span className="dim"> · {t(VARIANT_LABEL[engine.variant])}</span>}
                  {inUse && <span className="badge">{t("In uso")}</span>}
                </span>
                <span className="row">
                  {!inUse && engine.variant && (
                    <button className="btn-link" onClick={() => onChange({ variant: engine.variant, device: null })}>
                      {t("Usa questa")}
                    </button>
                  )}
                  <button className="btn-link" disabled={busy} onClick={() => act(() => api.removeSd(engine.dirName))}>
                    {t("Elimina")}
                  </button>
                </span>
              </div>
            );
          })}
        </div>
      )}
      {devices && devices.length > 1 && (
        <div className="field">
          <label htmlFor="media-device">{t("Dove lavora")}</label>
          <select
            id="media-device"
            value={status.settings.device ?? ""}
            onChange={(e) => onChange({ device: e.target.value || null })}
          >
            <option value="">{t("Lo sceglie il motore")}</option>
            {devices.map((d) => (
              <option key={d.name} value={d.name}>
                {d.description} ({d.name})
              </option>
            ))}
          </select>
        </div>
      )}
      {status.engines.length > 0 && !busy && (
        <div className="field">
          <span className="row">
            <button className="btn-link" disabled={checking} onClick={check}>
              {checking ? t("Controllo…") : t("Cerca aggiornamenti")}
            </button>
            {update && !update.available && <span className="dim">{t("È già la versione più recente ({build}).", { build: update.latest })}</span>}
            {update?.available && (
              <>
                <span>{t("C'è la versione {build} ({size}).", { build: update.latest, size: size(update.downloadBytes) })}</span>
                <button className="btn" onClick={() => act(() => api.startSdInstall(update.variant, true))}>
                  {t("Aggiorna")}
                </button>
              </>
            )}
          </span>
          {updateError && <span className="error pre block">{tc(updateError)}</span>}
        </div>
      )}
      {!busy && (
        <div className="field">
          <label htmlFor="sd-variant">
            {status.engines.length === 0 ? t("Variante da installare") : t("Installa un'altra variante")}
          </label>
          <div className="row">
            <select id="sd-variant" value={picked} onChange={(e) => setChoice(e.target.value as SdVariant)}>
              {status.variants.map((v) => (
                <option key={v.variant} value={v.variant}>
                  {t(VARIANT_LABEL[v.variant])}
                  {v.variant === status.recommendedVariant ? ` — ${t("consigliata per questo PC")}` : ""}
                  {installed.has(v.variant) ? ` — ${t("installata")}` : ""}
                </option>
              ))}
            </select>
            <button className={status.engines.length === 0 ? "btn primary" : "btn"} onClick={() => act(() => api.startSdInstall(picked, false))}>
              {installed.has(picked) ? t("Reinstalla") : t("Scarica e installa")}
            </button>
          </div>
          <span className="dim note">
            {t("Versione {build} {variant} — download di {size} da github.com/leejet/stable-diffusion.cpp", {
              build: status.build,
              variant: t(VARIANT_LABEL[picked]),
              size: size(pickedSize),
            })}
          </span>
        </div>
      )}
      {failed && (
        <div className="estimate bad" role="alert">
          <div className="hub-progress-head">
            <span>{t("Installazione di stable-diffusion.cpp {variant} non riuscita.", { variant: t(VARIANT_LABEL[failed.variant]) })}</span>
            <button className="btn-link" onClick={() => act(() => api.dismissSdInstall())}>
              {t("Togli dall'elenco")}
            </button>
          </div>
          <div className="pre">{tc(failed.error!)}</div>
        </div>
      )}
      {busy && (
        <div className="estimate">
          <div>
            {!progress
              ? t("Installazione di stable-diffusion.cpp in corso…")
              : progress.phase === "download"
                ? t("Download di stable-diffusion.cpp: {percent}% ({done} di {total})", {
                    percent,
                    done: size(progress.doneBytes),
                    total: size(progress.totalBytes),
                  })
                : t("Estrazione dei file…")}
          </div>
          {progress && (
            <div className="meter-track engine-progress">
              <div className="meter-fill" style={{ width: `${percent}%` }} />
            </div>
          )}
        </div>
      )}
    </section>
  );
}
