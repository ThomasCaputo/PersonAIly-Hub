import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  type CloudMediaProvider,
  type CloudMediaService,
  type ImageRequest,
  type MediaLoraChoice,
  type MediaModelInfo,
  type MediaSettings,
  type MediaStatus,
  type VideoSourceInfo,
} from "../api";
import { confirmAction } from "../dialogs";
import { msg, t } from "../i18n";
import { SERVICE_LABEL, TargetToggle, type MediaTarget } from "./MediaCloud";
import { LoraPicker, SeedField } from "./MediaEdit";

// Video → Modifica: ingrandisci (Real-ESRGAN), cambia stile o contenuto (Wan 2.1 VACE
// o servizio cloud) e continua partendo dall'ultimo fotogramma (ADR 0040, fase 5).

export type VideoEditTool = "editVideo" | "extendVideo" | "upscaleVideo";

export type VideoEditForm = {
  target: MediaTarget;
  source: string | null;
  /** Identificatore lato servizio (OpenAI Sora) per il remix diretto dalla galleria. */
  cloudVideoId: string | null;
  tool: VideoEditTool;
  model: string | null;
  prompt: string;
  negativePrompt: string;
  /** Fedeltà al video originale per Wan VACE (0.05–1.0). */
  strength: number;
  /** Secondi da aggiungere per "Continua". */
  durationSecs: number;
  /** Fattore di ingrandimento: 2 o 4. */
  scale: 2 | 4;
  randomSeed: boolean;
  seed: number;
  loras: MediaLoraChoice[];
  cloudProviderId: string | null;
  cloudModel: string | null;
  cloudFormat: string;
  cloudQuality: string;
};

const VIDEO_TOOLS: { id: VideoEditTool; label: string }[] = [
  { id: "editVideo", label: msg("Cambia stile") },
  { id: "extendVideo", label: msg("Continua") },
  { id: "upscaleVideo", label: msg("Ingrandisci") },
];

const OPENAI_VIDEO_SIZES = [
  { id: "1280x720", label: msg("Orizzontale (16:9) · 1280 × 720") },
  { id: "720x1280", label: msg("Verticale (9:16) · 720 × 1280") },
  { id: "1792x1024", label: msg("Panoramico · 1792 × 1024") },
  { id: "1024x1792", label: msg("Verticale ampio · 1024 × 1792") },
] as const;

const OPENAI_VIDEO_DURATIONS = [4, 8, 12] as const;

const GOOGLE_VIDEO_ASPECTS = [
  { id: "16:9", label: msg("Orizzontale (16:9)") },
  { id: "9:16", label: msg("Verticale (9:16)") },
] as const;

const GOOGLE_VIDEO_RESOLUTIONS = [
  { id: "720p", label: "720p" },
  { id: "1080p", label: "1080p" },
] as const;

const GOOGLE_VIDEO_DURATIONS = [4, 6, 8] as const;

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

function defaultCloudFormat(service: CloudMediaService): string {
  return service === "openAi" ? OPENAI_VIDEO_SIZES[0].id : GOOGLE_VIDEO_ASPECTS[0].id;
}

export function emptyVideoEditForm(previous?: Partial<VideoEditForm>): VideoEditForm {
  return {
    target: "local",
    source: null,
    cloudVideoId: null,
    tool: "editVideo",
    model: null,
    prompt: "",
    negativePrompt: "",
    strength: 0.85,
    durationSecs: 3,
    scale: 2,
    randomSeed: true,
    seed: 0,
    loras: [],
    cloudProviderId: null,
    cloudModel: null,
    cloudFormat: "",
    cloudQuality: "720p",
    ...previous,
  };
}

/** Ripristina il modulo Video → Modifica da una voce della galleria ("Rifai"). */
export function videoEditFormOf(request: Partial<ImageRequest>, seed: number | null): VideoEditForm | null {
  const mode = request.mode;
  if (mode !== "upscaleVideo" && mode !== "editVideo" && mode !== "extendVideo") return null;
  if (!request.sourceVideo) return null;
  return emptyVideoEditForm({
    target: request.providerId ? "cloud" : "local",
    source: request.sourceVideo,
    cloudVideoId: request.cloudVideoId ?? null,
    tool: mode,
    model: request.providerId ? null : (request.model ?? null),
    prompt: request.prompt ?? "",
    negativePrompt: request.negativePrompt ?? "",
    strength: request.strength ?? 0.85,
    durationSecs: request.durationSecs ?? (request.providerId ? 4 : 3),
    scale: request.scale === 4 ? 4 : 2,
    randomSeed: seed === null,
    seed: seed ?? 0,
    loras: request.loras ?? [],
    cloudProviderId: request.providerId ?? null,
    cloudModel: request.providerId ? (request.model ?? null) : null,
    cloudFormat: request.cloudFormat ?? "",
    cloudQuality: request.cloudQuality ?? "720p",
  });
}

function localModelsFor(status: MediaStatus, tool: VideoEditTool): MediaModelInfo[] {
  return status.models.filter((m) => {
    if (!m.ready) return false;
    if (tool === "upscaleVideo") return m.uses.includes("upscale");
    if (tool === "editVideo") return m.uses.includes("editVideo");
    return (m.uses.includes("createVideo") || m.uses.includes("editVideo")) && Boolean(m.video?.initImage);
  });
}

function preferredLocalModel(status: MediaStatus, tool: VideoEditTool, explicit: string | null): MediaModelInfo | null {
  const ready = localModelsFor(status, tool);
  if (ready.length === 0) return null;
  const fromSetting =
    tool === "upscaleVideo"
      ? status.settings.upscaleModel
      : tool === "editVideo"
        ? status.settings.videoEditModel
        : status.settings.videoModel ?? status.settings.videoEditModel;
  const recommended =
    tool === "upscaleVideo"
      ? status.recommendedByUse.upscale
      : tool === "editVideo"
        ? status.recommendedByUse.editVideo
        : status.recommendedByUse.createVideo;
  return (
    ready.find((m) => m.id === explicit) ??
    ready.find((m) => m.id === fromSetting) ??
    ready.find((m) => m.id === recommended) ??
    ready[0]
  );
}

function resolveCloudVideoSelection(
  status: MediaStatus,
  providerId: string | null,
  modelId: string | null,
): { provider: CloudMediaProvider | null; model: string } {
  const providers = status.cloudProviders;
  const provider =
    providers.find((p) => p.id === providerId) ??
    providers.find((p) => p.id === status.settings.cloudVideoProviderId) ??
    providers.find((p) => p.hasKey) ??
    providers[0] ??
    null;
  if (!provider) return { provider: null, model: "" };
  const models = provider.videoModels ?? [];
  const model =
    models.find((m) => m.id === modelId)?.id ??
    (provider.id === status.settings.cloudVideoProviderId
      ? models.find((m) => m.id === status.settings.cloudVideoModel)?.id
      : undefined) ??
    models[0]?.id ??
    "";
  return { provider, model };
}

export function VideoEditSection({
  sectionRef,
  status,
  form,
  setForm,
  onSettings,
  onRefresh,
  onError,
  onChange,
}: {
  sectionRef: React.RefObject<HTMLElement | null>;
  status: MediaStatus;
  form: VideoEditForm;
  setForm: (form: VideoEditForm) => void;
  onSettings: (patch: Partial<MediaSettings>) => void;
  onRefresh: () => void;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [info, setInfo] = useState<VideoSourceInfo | null>(null);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [previewFailed, setPreviewFailed] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [busy, setBusy] = useState(false);

  const update = (patch: Partial<VideoEditForm>) => setForm({ ...form, ...patch });

  // Metadati e anteprima del video scelto, letti dal nucleo senza decodificare tutto.
  useEffect(() => {
    setInfo(null);
    setPreviewUrl(null);
    setPreviewFailed(false);
    if (!form.source) {
      return;
    }
    let created: string | null = null;
    let cancelled = false;
    api
      .mediaSourceVideoInfo(form.source)
      .then((next) => {
        if (!cancelled) setInfo(next);
      })
      .catch((e) => !cancelled && onError(String(e)));
    api
      .mediaSourceVideo(form.source)
      .then((url) => {
        if (cancelled) {
          if (url) URL.revokeObjectURL(url);
          return;
        }
        created = url;
        setPreviewUrl(url);
      })
      .catch(() => !cancelled && setPreviewUrl(null));
    return () => {
      cancelled = true;
      if (created) URL.revokeObjectURL(created);
    };
  }, [form.source, onError]);

  const pickSource = async () => {
    const picked = await open({
      title: t("Scegli il video da modificare"),
      filters: [{ name: t("Video"), extensions: ["mp4", "mov", "avi", "mkv", "webm"] }],
    });
    if (typeof picked === "string") {
      update({ source: picked, cloudVideoId: null });
    }
  };

  const isCloud = form.target === "cloud";
  const { provider: cloudProvider, model: cloudModel } = resolveCloudVideoSelection(
    status,
    form.cloudProviderId,
    form.cloudModel,
  );
  const service = cloudProvider?.service ?? "openAi";
  const cloudDurations = service === "openAi" ? OPENAI_VIDEO_DURATIONS : GOOGLE_VIDEO_DURATIONS;
  const activeCloudDuration = cloudDurations.includes(form.durationSecs as never)
    ? form.durationSecs
    : cloudDurations[0];
  const activeCloudFormat = form.cloudFormat || defaultCloudFormat(service);
  const activeCloudQuality = service === "google" ? form.cloudQuality || "720p" : "";
  const isOpenAiRemix = isCloud && form.tool === "editVideo" && service === "openAi" && form.cloudVideoId !== null;

  const localModels = localModelsFor(status, form.tool);
  const localModel = preferredLocalModel(status, form.tool, form.model);

  const refreshCloudModels = async () => {
    if (!cloudProvider) return;
    setRefreshing(true);
    onError(null);
    try {
      await api.refreshMediaCloudModels(cloudProvider.id);
      onRefresh();
    } catch (e) {
      onError(String(e));
    } finally {
      setRefreshing(false);
    }
  };

  if (!isCloud && status.active === null) {
    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Modifica video")}</h2>
        <TargetToggle value={form.target} onChange={(target) => update({ target })} />
        <div className="estimate bad">
          {t("Per modificare video in locale installa stable-diffusion.cpp (in fondo alla pagina) e scarica un modello, oppure passa a Servizio cloud.")}
        </div>
      </section>
    );
  }

  const cloudUnsupported = isCloud && form.tool === "upscaleVideo";
  const needsPrompt = form.tool !== "upscaleVideo";
  const engineReady = isCloud
    ? cloudProvider !== null && cloudProvider.hasKey && cloudModel !== "" && !cloudUnsupported
    : localModel !== null;
  const ready =
    engineReady &&
    form.source !== null &&
    (!needsPrompt || form.prompt.trim() !== "");

  const start = async () => {
    if (!form.source) return;
    if (isCloud) {
      if (!cloudProvider || !cloudModel) return;
      const resolutionSummary = isOpenAiRemix
        ? info
          ? `${info.width} × ${info.height}`
          : t("originale")
        : service === "openAi"
          ? activeCloudFormat
          : `${activeCloudFormat} · ${activeCloudQuality}`;
      const durText = isOpenAiRemix
        ? info
          ? Math.max(1, Math.round(info.durationSecs))
          : activeCloudDuration
        : activeCloudDuration;
      // ADR 0040: i video cloud costano molto, conferma obbligatoria a ogni lavoro con durata e risoluzione.
      const ok = await confirmAction(
        t(
          "Modificare un video nel cloud con {provider} ({model})? Durata: {secs} s, risoluzione: {res}. I video nel cloud possono avere un costo elevato in base al tuo piano sul servizio.",
          {
            provider: cloudProvider.name,
            model: cloudModel,
            secs: durText,
            res: resolutionSummary,
          },
        ),
      );
      if (!ok) return;
    } else if (!localModel) {
      return;
    }

    onError(null);
    setBusy(true);
    try {
      const request: ImageRequest = isCloud
        ? {
            model: cloudModel,
            providerId: cloudProvider!.id,
            cloudFormat: isOpenAiRemix ? null : activeCloudFormat,
            cloudQuality: service === "google" ? activeCloudQuality : null,
            prompt: form.prompt,
            negativePrompt: service === "google" ? form.negativePrompt : "",
            width: 0,
            height: 0,
            count: 1,
            seed: null,
            steps: null,
            cfg: null,
            initImage: null,
            endImage: null,
            strength: null,
            durationSecs: isOpenAiRemix ? null : activeCloudDuration,
            memory: "auto",
            mode: form.tool,
            sourceVideo: form.source,
            cloudVideoId: isOpenAiRemix ? form.cloudVideoId : null,
            loras: [],
          }
        : {
            model: localModel!.id,
            prompt: form.tool === "upscaleVideo" ? "" : form.prompt,
            negativePrompt:
              form.tool !== "upscaleVideo" && localModel!.negative ? form.negativePrompt : "",
            width: 0,
            height: 0,
            count: 1,
            seed: form.randomSeed || form.tool === "upscaleVideo" ? null : form.seed,
            steps: null,
            cfg: null,
            initImage: null,
            endImage: null,
            strength: form.tool === "editVideo" ? form.strength : null,
            durationSecs: form.tool === "extendVideo" ? form.durationSecs : null,
            scale: form.scale,
            memory: "auto",
            mode: form.tool,
            sourceVideo: form.source,
            loras: form.tool === "upscaleVideo" ? [] : form.loras,
          };
      await api.startImageJob(request);
    } catch (e) {
      onError(String(e));
    }
    setBusy(false);
    onChange();
  };

  const missingModelText =
    form.tool === "upscaleVideo"
      ? t("Scarica Real-ESRGAN (qui sotto, in Modelli → Per ingrandire).")
      : form.tool === "editVideo"
        ? t("Scarica un modello Wan 2.1 VACE (qui sotto, in Modelli → Per modificare video), oppure passa a Servizio cloud.")
        : t("Scarica Wan 2.2 TI2V 5B (Modelli → Per creare video) o Wan 2.1 VACE (Per modificare video), oppure passa a Servizio cloud.");

  const willChunk =
    !isCloud &&
    form.tool === "editVideo" &&
    info !== null &&
    localModel?.video != null &&
    info.frameCount > localModel.video.defaultFrames;

  return (
    <section className="section" ref={sectionRef}>
      <h2>{t("Modifica video")}</h2>
      <TargetToggle value={form.target} onChange={(target) => update({ target })} />

      <div className="field">
        <span className="row">
          <span>{t("Video da modificare")}</span>
          {form.source && <span className="mono">{fileName(form.source)}</span>}
          <button type="button" className="btn-link" onClick={pickSource}>
            {form.source ? t("Cambia…") : t("Scegli…")}
          </button>
          {info && (
            <span className="dim">
              {info.width} × {info.height} · {info.fps} fps · {t("{s} s", { s: Math.max(1, Math.round(info.durationSecs)) })} ·{" "}
              {t("{n} fotogrammi", { n: info.frameCount })}
            </span>
          )}
        </span>
        {!form.source && (
          <span className="dim note">{t("Oppure scegli un video della galleria e premi Modifica.")}</span>
        )}
      </div>

      {previewUrl && !previewFailed && (
        <video
          className="media-source"
          src={previewUrl}
          controls
          playsInline
          aria-label={t("Video da modificare")}
          onError={() => setPreviewFailed(true)}
        />
      )}
      {previewFailed && (
        <p className="dim note">
          {t("Anteprima video non riproducibile in finestra (codec di sistema mancante): la modifica funziona comunque.")}
        </p>
      )}

      <div className="field">
        <div className="segmented" role="tablist">
          {VIDEO_TOOLS.map((tool) => (
            <button
              key={tool.id}
              type="button"
              role="tab"
              aria-selected={form.tool === tool.id}
              className={form.tool === tool.id ? "active" : ""}
              onClick={() => update({ tool: tool.id, model: null })}
            >
              {t(tool.label)}
            </button>
          ))}
        </div>
      </div>

      {isCloud ? (
        status.cloudProviders.length === 0 || !cloudProvider ? (
          <div className="estimate bad">
            {t("Nessun servizio cloud per video configurato. Aggiungi OpenAI o Google AI Studio con la tua chiave API in Modelli → Provider cloud.")}
          </div>
        ) : (
          <>
            <div className="estimate" role="note">
              {isOpenAiRemix
                ? t("La descrizione lascia questo PC e viene inviata a {provider} ({service}) per il remix del video originale. Prima dell'avvio ti verrà chiesta una conferma.", {
                    provider: cloudProvider.name,
                    service: SERVICE_LABEL[cloudProvider.service],
                  })
                : t("I fotogrammi estratti dal video e la descrizione lasciano questo PC e vengono inviati a {provider} ({service}). Prima dell'avvio ti verrà chiesta una conferma.", {
                    provider: cloudProvider.name,
                    service: SERVICE_LABEL[cloudProvider.service],
                  })}
            </div>
            {!cloudProvider.hasKey && (
              <div className="estimate bad">
                {t("Inserisci la chiave API di {name} in Modelli → Provider cloud.", { name: cloudProvider.name })}
              </div>
            )}
            {form.tool === "upscaleVideo" && (
              <div className="estimate bad">
                {t("L'ingrandimento dei video è disponibile solo in locale (con Real-ESRGAN).")}
              </div>
            )}
            {!cloudUnsupported && (
              <>
                {status.cloudProviders.length > 1 && (
                  <div className="field">
                    <label htmlFor="video-edit-cloud-provider">{t("Servizio cloud")}</label>
                    <select
                      id="video-edit-cloud-provider"
                      value={cloudProvider.id}
                      onChange={(e) => {
                        const next = status.cloudProviders.find((p) => p.id === e.target.value);
                        if (!next) return;
                        const nextModel = next.videoModels?.[0]?.id ?? "";
                        update({
                          cloudProviderId: next.id,
                          cloudModel: nextModel,
                          cloudFormat: defaultCloudFormat(next.service),
                          cloudQuality: "720p",
                          durationSecs: next.service === "openAi" ? OPENAI_VIDEO_DURATIONS[0] : GOOGLE_VIDEO_DURATIONS[0],
                        });
                        onSettings({ cloudVideoProviderId: next.id, cloudVideoModel: nextModel || null });
                      }}
                    >
                      {status.cloudProviders.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name} ({SERVICE_LABEL[p.service]}){!p.hasKey ? ` — ${t("chiave mancante")}` : ""}
                        </option>
                      ))}
                    </select>
                  </div>
                )}
                <div className="field">
                  <label htmlFor="video-edit-cloud-model">{t("Modello cloud")}</label>
                  <div className="row">
                    <select
                      id="video-edit-cloud-model"
                      value={cloudModel}
                      onChange={(e) => {
                        update({ cloudProviderId: cloudProvider.id, cloudModel: e.target.value });
                        onSettings({ cloudVideoProviderId: cloudProvider.id, cloudVideoModel: e.target.value });
                      }}
                    >
                      {(cloudProvider.videoModels ?? []).map((m) => (
                        <option key={m.id} value={m.id}>
                          {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      className="btn-link"
                      disabled={refreshing || !cloudProvider.hasKey}
                      onClick={refreshCloudModels}
                    >
                      {refreshing ? t("Aggiornamento…") : t("Aggiorna modelli")}
                    </button>
                  </div>
                </div>
                {!isOpenAiRemix && (
                  <div className="row media-numbers">
                    <div className="field">
                      <label htmlFor="video-edit-cloud-format">
                        {service === "openAi" ? t("Risoluzione") : t("Formato")}
                      </label>
                      <select
                        id="video-edit-cloud-format"
                        value={activeCloudFormat}
                        onChange={(e) => update({ cloudFormat: e.target.value })}
                      >
                        {(service === "openAi" ? OPENAI_VIDEO_SIZES : GOOGLE_VIDEO_ASPECTS).map((f) => (
                          <option key={f.id} value={f.id}>
                            {t(f.label)}
                          </option>
                        ))}
                      </select>
                    </div>
                    {service === "google" && (
                      <div className="field">
                        <label htmlFor="video-edit-cloud-quality">{t("Risoluzione")}</label>
                        <select
                          id="video-edit-cloud-quality"
                          value={activeCloudQuality}
                          onChange={(e) => update({ cloudQuality: e.target.value })}
                        >
                          {GOOGLE_VIDEO_RESOLUTIONS.map((r) => (
                            <option key={r.id} value={r.id}>
                              {r.label}
                            </option>
                          ))}
                        </select>
                      </div>
                    )}
                    <div className="field">
                      <label htmlFor="video-edit-cloud-duration">
                        {form.tool === "extendVideo" ? t("Durata da aggiungere") : t("Durata")}
                      </label>
                      <select
                        id="video-edit-cloud-duration"
                        value={activeCloudDuration}
                        onChange={(e) => update({ durationSecs: Number(e.target.value) })}
                      >
                        {cloudDurations.map((s) => (
                          <option key={s} value={s}>
                            {t("{s} s", { s })}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>
                )}
              </>
            )}
          </>
        )
      ) : localModel === null ? (
        <div className="estimate bad">{missingModelText}</div>
      ) : (
        localModels.length > 1 && (
          <div className="field">
            <label htmlFor="video-edit-model">{t("Modello")}</label>
            <select
              id="video-edit-model"
              value={localModel.id}
              onChange={(e) => {
                update({ model: e.target.value });
                if (form.tool === "editVideo") onSettings({ videoEditModel: e.target.value });
                else if (form.tool === "upscaleVideo") onSettings({ upscaleModel: e.target.value });
              }}
            >
              {localModels.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.displayName}
                </option>
              ))}
            </select>
          </div>
        )
      )}

      {form.tool === "upscaleVideo" && !isCloud && (
        <div className="field">
          <div className="segmented">
            {([2, 4] as const).map((scale) => (
              <button
                key={scale}
                type="button"
                className={form.scale === scale ? "active" : ""}
                onClick={() => update({ scale })}
              >
                ×{scale}
              </button>
            ))}
          </div>
          {info && (
            <span className="dim note">
              {t("Diventa {w} × {h} pixel.", { w: info.width * form.scale, h: info.height * form.scale })}
              {form.scale === 2 && ` ${t("(il modello ingrandisce ×4, poi l'app riduce ogni fotogramma a metà)")}`}
            </span>
          )}
        </div>
      )}

      {form.tool !== "upscaleVideo" && !cloudUnsupported && (
        <>
          <div className="field">
            <label htmlFor="video-edit-prompt">
              {form.tool === "editVideo" ? t("Come cambiare stile o contenuto") : t("Come continua la scena")}
            </label>
            <textarea
              id="video-edit-prompt"
              rows={3}
              value={form.prompt}
              placeholder={
                form.tool === "editVideo"
                  ? t("Per esempio: in stile acquerello, atmosfera notturna con luci al neon, neve che cade…")
                  : t("Per esempio: la telecamera avanza lentamente mentre il sole tramonta…")
              }
              onChange={(e) => update({ prompt: e.target.value })}
            />
          </div>

          {((!isCloud && localModel?.negative) || (isCloud && service === "google")) && (
            <div className="field">
              <label htmlFor="video-edit-negative">{t("Cosa evitare")}</label>
              <input
                id="video-edit-negative"
                value={form.negativePrompt}
                placeholder={t("Per esempio: scritte, sfocato, scatti")}
                onChange={(e) => update({ negativePrompt: e.target.value })}
              />
            </div>
          )}

          {!isCloud && form.tool === "editVideo" && (
            <div className="field">
              <span className="row">
                <label htmlFor="video-edit-strength">{t("Fedeltà al video originale")}</label>
                <input
                  id="video-edit-strength"
                  type="range"
                  min={0.1}
                  max={1}
                  step={0.05}
                  value={form.strength}
                  onChange={(e) => update({ strength: Number(e.target.value) })}
                />
                <span className="dim">{Math.round(form.strength * 100)}%</span>
              </span>
              <span className="dim note">
                {t("Più in alto mantiene fedelmente movimento e inquadratura; più in basso lascia più libertà al modello.")}
              </span>
            </div>
          )}

          {willChunk && (
            <span className="dim note block">
              {t("Il video verrà lavorato automaticamente a pezzi sovrapposti e unito alla fine, in base alla memoria di questo PC.")}
            </span>
          )}

          {!isCloud && form.tool === "extendVideo" && (
            <div className="field">
              <label htmlFor="video-extend-duration">{t("Secondi da aggiungere")}</label>
              <input
                id="video-extend-duration"
                type="number"
                min={1}
                max={30}
                value={form.durationSecs}
                onChange={(e) =>
                  update({ durationSecs: Math.max(1, Math.min(30, Math.floor(Number(e.target.value) || 1))) })
                }
              />
              <span className="dim note">
                {t("Il video parte dall'ultimo fotogramma; durate lunghe vengono create in più segmenti concatenati.")}
              </span>
            </div>
          )}

          {!isCloud && (
            <>
              <SeedField randomSeed={form.randomSeed} seed={form.seed} onChange={(patch) => update(patch)} />
              <LoraPicker loras={status.settings.loras} value={form.loras} onChange={(loras) => update({ loras })} />
            </>
          )}
        </>
      )}

      <div className="row">
        <button type="button" className="btn primary" disabled={!ready || busy} onClick={start}>
          {form.tool === "editVideo"
            ? t("Modifica video")
            : form.tool === "extendVideo"
              ? t("Continua video")
              : t("Ingrandisci video")}
        </button>
      </div>
    </section>
  );
}
