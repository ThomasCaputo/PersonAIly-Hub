import { useState } from "react";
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
} from "../api";
import { confirmAction } from "../dialogs";
import { msg, t } from "../i18n";
import { SERVICE_LABEL, TargetToggle, type MediaTarget } from "./MediaCloud";
import { LoraPicker, SeedField } from "./MediaEdit";

// Video → Crea in locale con Wan 2.2 oppure nel cloud con OpenAI Sora / Google Veo (ADR 0040, fase 4).

const VIDEO_FORMATS = [
  { id: "16:9", w: 16, h: 9, label: msg("Orizzontale (16:9)") },
  { id: "9:16", w: 9, h: 16, label: msg("Verticale (9:16)") },
  { id: "1:1", w: 1, h: 1, label: msg("Quadrato (1:1)") },
] as const;

export type VideoFormatId = (typeof VIDEO_FORMATS)[number]["id"] | "custom";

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

/** Arrotonda i fotogrammi alla forma `step * n + 1` (Wan: 4n + 1). */
export function alignVideoFrames(frames: number, step: number): number {
  const s = Math.max(1, step);
  if (frames <= s + 1) return s + 1;
  return Math.max(1, Math.round((frames - 1) / s)) * s + 1;
}

/** Le misure per un formato video con la stessa area di base del modello. */
export function videoFormatSize(model: MediaModelInfo, format: VideoFormatId): [number, number] | null {
  const v = model.video;
  const baseW = v?.width ?? 832;
  const baseH = v?.height ?? 480;
  if (format === "16:9") return [baseW, baseH];
  const preset = VIDEO_FORMATS.find((f) => f.id === format);
  if (!preset) return null;
  const area = baseW * baseH;
  const align = (val: number) => Math.max(model.sizeMultiple, Math.round(val / model.sizeMultiple) * model.sizeMultiple);
  const w = Math.sqrt((area * preset.w) / preset.h);
  return [align(w), align((w * preset.h) / preset.w)];
}

export type LocalVideoForm = {
  model: string;
  prompt: string;
  negativePrompt: string;
  format: VideoFormatId;
  width: number;
  height: number;
  durationSecs: number;
  fps: number;
  steps: number;
  cfg: number;
  randomSeed: boolean;
  seed: number;
  initImage: string | null;
  endImage: string | null;
  strength: number;
  loras: MediaLoraChoice[];
};

export function localVideoFormFor(model: MediaModelInfo, previous?: LocalVideoForm): LocalVideoForm {
  const v = model.video;
  const width = v?.width ?? 832;
  const height = v?.height ?? 480;
  const fps = v?.fps ?? 24;
  const defaultSecs = Math.max(1, Math.round(((v?.defaultFrames ?? 49) - 1) / fps));
  return {
    model: model.id,
    prompt: previous?.prompt ?? "",
    negativePrompt: previous?.negativePrompt ?? "",
    format: "16:9",
    width,
    height,
    durationSecs: defaultSecs,
    fps,
    steps: model.steps,
    cfg: model.cfg,
    randomSeed: previous?.randomSeed ?? true,
    seed: previous?.seed ?? 0,
    initImage: v?.initImage ? (previous?.initImage ?? null) : null,
    endImage: v?.endImage ? (previous?.endImage ?? null) : null,
    strength: previous?.strength ?? 0.85,
    loras: previous?.loras ?? [],
  };
}

export type CloudVideoForm = {
  providerId: string | null;
  model: string | null;
  prompt: string;
  negativePrompt: string;
  format: string;
  quality: string;
  durationSecs: number;
  initImage: string | null;
  endImage: string | null;
};

export function emptyCloudVideo(): CloudVideoForm {
  return {
    providerId: null,
    model: null,
    prompt: "",
    negativePrompt: "",
    format: "",
    quality: "720p",
    durationSecs: 4,
    initImage: null,
    endImage: null,
  };
}

function defaultCloudFormat(service: CloudMediaService): string {
  return service === "openAi" ? OPENAI_VIDEO_SIZES[0].id : GOOGLE_VIDEO_ASPECTS[0].id;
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

function formatDuration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return t("{s} s", { s });
  return t("{m} min {s} s", { m: Math.floor(s / 60), s: s % 60 });
}

function estimateVideo(settings: MediaSettings, model: MediaModelInfo, form: LocalVideoForm, frames: number): number | null {
  const perStep = settings.timings[model.id];
  if (!perStep) return null;
  const rest = settings.timings[`${model.id}:resto`] ?? 0;
  const mp = (form.width * form.height) / 1_000_000;
  return (perStep * form.steps + rest) * mp * (frames / 16);
}

export function VideoCreateSection({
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
  form: LocalVideoForm | null;
  setForm: (form: LocalVideoForm) => void;
  cloudForm: CloudVideoForm;
  setCloudForm: (form: CloudVideoForm) => void;
  onSettings: (patch: Partial<MediaSettings>) => void;
  onRefresh: () => void;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [refreshing, setRefreshing] = useState(false);

  const pickImage = async (title: string): Promise<string | null> => {
    const picked = await open({
      title,
      filters: [{ name: t("Immagini"), extensions: ["png", "jpg", "jpeg"] }],
    });
    return typeof picked === "string" ? picked : null;
  };

  if (target === "cloud") {
    const { provider, model: cloudModel } = resolveCloudVideoSelection(status, cloudForm.providerId, cloudForm.model);
    const updateCloud = (patch: Partial<CloudVideoForm>) => setCloudForm({ ...cloudForm, ...patch });
    const service = provider?.service ?? "openAi";
    const activeFormat = cloudForm.format || defaultCloudFormat(service);
    const activeQuality = service === "google" ? cloudForm.quality || "720p" : "";
    const durations = service === "openAi" ? OPENAI_VIDEO_DURATIONS : GOOGLE_VIDEO_DURATIONS;
    const activeDuration = durations.includes(cloudForm.durationSecs as never) ? cloudForm.durationSecs : durations[0];
    const sendsImages = cloudForm.initImage !== null || (service === "google" && cloudForm.endImage !== null);

    const refreshModels = async () => {
      if (!provider) return;
      setRefreshing(true);
      onError(null);
      try {
        await api.refreshMediaCloudModels(provider.id);
        onRefresh();
      } catch (e) {
        onError(String(e));
      } finally {
        setRefreshing(false);
      }
    };

    const createCloudVideo = async () => {
      if (!provider || !cloudModel) return;
      const resolutionSummary =
        service === "openAi" ? activeFormat : `${activeFormat} · ${activeQuality}`;
      // ADR 0040: i video cloud costano molto, conferma obbligatoria a ogni lavoro con durata e risoluzione.
      const ok = await confirmAction(
        t(
          "Creare un video nel cloud con {provider} ({model})? Durata: {secs} s, risoluzione: {res}. I video nel cloud possono avere un costo elevato in base al tuo piano sul servizio.",
          {
            provider: provider.name,
            model: cloudModel,
            secs: activeDuration,
            res: resolutionSummary,
          },
        ),
      );
      if (!ok) return;
      onError(null);
      try {
        const request: ImageRequest = {
          model: cloudModel,
          providerId: provider.id,
          cloudFormat: activeFormat,
          cloudQuality: service === "google" ? activeQuality : null,
          prompt: cloudForm.prompt,
          negativePrompt: service === "google" ? cloudForm.negativePrompt : "",
          width: 0,
          height: 0,
          count: 1,
          seed: null,
          steps: null,
          cfg: null,
          initImage: cloudForm.initImage,
          endImage: service === "google" ? cloudForm.endImage : null,
          durationSecs: activeDuration,
          strength: null,
          memory: "auto",
          mode: "createVideo",
          loras: [],
        };
        await api.startImageJob(request);
      } catch (e) {
        onError(String(e));
      }
      onChange();
    };

    const videoModels = provider?.videoModels ?? [];
    const canSubmit = provider !== null && provider.hasKey && cloudModel !== "" && cloudForm.prompt.trim() !== "";

    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Crea video")}</h2>
        <TargetToggle value={target} onChange={setTarget} />
        {status.cloudProviders.length === 0 || !provider ? (
          <div className="estimate bad">
            {t("Nessun servizio cloud per video configurato. Aggiungi OpenAI o Google AI Studio con la tua chiave API in Modelli → Provider cloud.")}
          </div>
        ) : (
          <>
            <div className="estimate" role="note">
              {sendsImages
                ? t("Le immagini scelte e la descrizione lasciano questo PC e vengono inviate a {provider} ({service}). Prima dell'avvio ti verrà chiesta una conferma.", {
                    provider: provider.name,
                    service: SERVICE_LABEL[provider.service],
                  })
                : t("La descrizione lascia questo PC e viene inviata a {provider} ({service}). Prima dell'avvio ti verrà chiesta una conferma.", {
                    provider: provider.name,
                    service: SERVICE_LABEL[provider.service],
                  })}
            </div>
            {!provider.hasKey && (
              <div className="estimate bad">
                {t("Inserisci la chiave API di {name} in Modelli → Provider cloud.", { name: provider.name })}
              </div>
            )}
            {status.cloudProviders.length > 1 && (
              <div className="field">
                <label htmlFor="video-cloud-provider">{t("Servizio cloud")}</label>
                <select
                  id="video-cloud-provider"
                  value={provider.id}
                  onChange={(e) => {
                    const next = status.cloudProviders.find((p) => p.id === e.target.value);
                    if (!next) return;
                    const nextModel = next.videoModels?.[0]?.id ?? "";
                    updateCloud({
                      providerId: next.id,
                      model: nextModel,
                      format: defaultCloudFormat(next.service),
                      quality: "720p",
                      durationSecs: next.service === "openAi" ? OPENAI_VIDEO_DURATIONS[0] : GOOGLE_VIDEO_DURATIONS[0],
                      endImage: next.service === "google" ? cloudForm.endImage : null,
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
              <label htmlFor="video-cloud-model">{t("Modello cloud")}</label>
              <div className="row">
                <select
                  id="video-cloud-model"
                  value={cloudModel}
                  onChange={(e) => {
                    updateCloud({ providerId: provider.id, model: e.target.value });
                    onSettings({ cloudVideoProviderId: provider.id, cloudVideoModel: e.target.value });
                  }}
                >
                  {videoModels.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.name !== m.id ? `${m.name} (${m.id})` : m.id}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  className="btn-link"
                  disabled={refreshing || !provider.hasKey}
                  onClick={refreshModels}
                >
                  {refreshing ? t("Aggiornamento…") : t("Aggiorna modelli")}
                </button>
              </div>
            </div>
            <div className="field">
              <label htmlFor="video-cloud-prompt">{t("Descrizione")}</label>
              <textarea
                id="video-cloud-prompt"
                rows={3}
                value={cloudForm.prompt}
                placeholder={t("Che cosa succede nella scena: soggetto, movimento, inquadratura, luce…")}
                onChange={(e) => updateCloud({ prompt: e.target.value })}
              />
            </div>
            {service === "google" && (
              <div className="field">
                <label htmlFor="video-cloud-negative">{t("Cosa evitare")}</label>
                <input
                  id="video-cloud-negative"
                  value={cloudForm.negativePrompt}
                  placeholder={t("Per esempio: scritte, sfocato, scatti")}
                  onChange={(e) => updateCloud({ negativePrompt: e.target.value })}
                />
              </div>
            )}
            <div className="row media-numbers">
              <div className="field">
                <label htmlFor="video-cloud-format">{service === "openAi" ? t("Risoluzione") : t("Formato")}</label>
                <select
                  id="video-cloud-format"
                  value={activeFormat}
                  onChange={(e) => updateCloud({ format: e.target.value })}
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
                  <label htmlFor="video-cloud-quality">{t("Risoluzione")}</label>
                  <select
                    id="video-cloud-quality"
                    value={activeQuality}
                    onChange={(e) => updateCloud({ quality: e.target.value })}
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
                <label htmlFor="video-cloud-duration">{t("Durata")}</label>
                <select
                  id="video-cloud-duration"
                  value={activeDuration}
                  onChange={(e) => updateCloud({ durationSecs: Number(e.target.value) })}
                >
                  {durations.map((s) => (
                    <option key={s} value={s}>
                      {t("{s} s", { s })}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            <div className="field">
              <span className="row">
                <span>{t("Primo fotogramma")}</span>
                {cloudForm.initImage ? (
                  <>
                    <span className="mono">{fileName(cloudForm.initImage)}</span>
                    <button type="button" className="btn-link" onClick={() => updateCloud({ initImage: null })}>
                      {t("Togli")}
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    className="btn-link"
                    onClick={async () => {
                      const picked = await pickImage(t("Scegli il primo fotogramma"));
                      if (picked) updateCloud({ initImage: picked });
                    }}
                  >
                    {t("Scegli…")}
                  </button>
                )}
              </span>
            </div>
            {service === "google" && (
              <div className="field">
                <span className="row">
                  <span>{t("Ultimo fotogramma")}</span>
                  {cloudForm.endImage ? (
                    <>
                      <span className="mono">{fileName(cloudForm.endImage)}</span>
                      <button type="button" className="btn-link" onClick={() => updateCloud({ endImage: null })}>
                        {t("Togli")}
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      className="btn-link"
                      onClick={async () => {
                        const picked = await pickImage(t("Scegli l'ultimo fotogramma"));
                        if (picked) updateCloud({ endImage: picked });
                      }}
                    >
                      {t("Scegli…")}
                    </button>
                  )}
                </span>
              </div>
            )}
            <div className="row">
              <button type="button" className="btn primary" disabled={!canSubmit} onClick={createCloudVideo}>
                {t("Crea video")}
              </button>
            </div>
          </>
        )}
      </section>
    );
  }

  const readyModels = status.models.filter((m) => m.ready && m.uses.includes("createVideo"));
  const model = form ? (readyModels.find((m) => m.id === form.model) ?? null) : null;

  if (status.active === null || !form || !model) {
    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Crea video")}</h2>
        <TargetToggle value={target} onChange={setTarget} />
        <div className="estimate bad">
          {status.active === null
            ? t("Per creare video in locale installa stable-diffusion.cpp (in fondo alla pagina) e scarica un modello Wan, oppure passa a Servizio cloud.")
            : t("Scarica un modello video (qui sotto, in Modelli → Per creare video), oppure passa a Servizio cloud.")}
        </div>
      </section>
    );
  }

  const v = model.video;
  const frameStep = v?.frameStep ?? 4;
  const maxFrames = v?.maxFrames ?? 121;
  const frames = alignVideoFrames(Math.max(5, Math.round(form.durationSecs * form.fps) + 1), frameStep);
  const megapixels = (form.width * form.height) / 1_000_000;
  const tooLarge = megapixels > model.maxMegapixels * 1.05;
  const tooLong = frames > maxFrames;
  const expected = estimateVideo(status.settings, model, form, frames);

  const update = (patch: Partial<LocalVideoForm>) => setForm({ ...form, ...patch });

  const createLocalVideo = async () => {
    onError(null);
    try {
      const request: ImageRequest = {
        model: form.model,
        prompt: form.prompt,
        negativePrompt: form.negativePrompt,
        width: form.width,
        height: form.height,
        count: 1,
        seed: form.randomSeed ? null : form.seed,
        steps: form.steps,
        cfg: form.cfg,
        initImage: v?.initImage ? form.initImage : null,
        endImage: v?.endImage ? form.endImage : null,
        strength: form.initImage ? form.strength : null,
        durationSecs: form.durationSecs,
        fps: form.fps,
        videoFrames: frames,
        memory: "auto",
        mode: "createVideo",
        loras: form.loras,
      };
      await api.startImageJob(request);
    } catch (e) {
      onError(String(e));
    }
    onChange();
  };

  return (
    <section className="section" ref={sectionRef}>
      <h2>{t("Crea video")}</h2>
      <TargetToggle value={target} onChange={setTarget} />
      <div className="field">
        <label htmlFor="video-model">{t("Modello")}</label>
        <select
          id="video-model"
          value={model.id}
          onChange={(e) => {
            const next = readyModels.find((m) => m.id === e.target.value);
            if (next) setForm(localVideoFormFor(next, form));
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
        <label htmlFor="video-prompt">{t("Descrizione")}</label>
        <textarea
          id="video-prompt"
          rows={3}
          value={form.prompt}
          placeholder={t("Che cosa succede nella scena: soggetto, movimento, inquadratura, luce…")}
          onChange={(e) => update({ prompt: e.target.value })}
        />
      </div>
      {model.negative && (
        <div className="field">
          <label htmlFor="video-negative">{t("Cosa evitare")}</label>
          <input
            id="video-negative"
            value={form.negativePrompt}
            placeholder={t("Per esempio: scritte, sfocato, scatti")}
            onChange={(e) => update({ negativePrompt: e.target.value })}
          />
        </div>
      )}
      <div className="field">
        <label htmlFor="video-format">{t("Formato")}</label>
        <div className="row">
          <select
            id="video-format"
            value={form.format}
            onChange={(e) => {
              const format = e.target.value as VideoFormatId;
              const sized = videoFormatSize(model, format);
              update(sized ? { format, width: sized[0], height: sized[1] } : { format });
            }}
          >
            {VIDEO_FORMATS.map((f) => (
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
                max={2048}
                step={model.sizeMultiple}
                value={form.width}
                onChange={(e) => update({ width: Number(e.target.value) || 0 })}
              />
              <span>×</span>
              <input
                type="number"
                aria-label={t("Altezza")}
                min={64}
                max={2048}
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
            {t("Più grande di quanto {model} è abituato a fare (circa {mp} megapixel): possono uscire artefatti.", {
              model: model.name,
              mp: model.maxMegapixels,
            })}
          </span>
        )}
      </div>
      <div className="row media-numbers">
        <div className="field">
          <label htmlFor="video-duration">{t("Durata (secondi)")}</label>
          <input
            id="video-duration"
            type="number"
            min={1}
            max={20}
            value={form.durationSecs}
            onChange={(e) => update({ durationSecs: Math.max(1, Math.min(20, Math.floor(Number(e.target.value) || 1))) })}
          />
        </div>
        <div className="field">
          <label htmlFor="video-steps">{t("Passi")}</label>
          <input
            id="video-steps"
            type="number"
            min={1}
            max={100}
            value={form.steps}
            onChange={(e) => update({ steps: Math.max(1, Number(e.target.value) || 1) })}
          />
        </div>
        <div className="field">
          <label htmlFor="video-cfg">{t("Aderenza alla descrizione (guidance)")}</label>
          <input
            id="video-cfg"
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
        {t("{frames} fotogrammi a {fps} fps (consigliati fino a {max} fotogrammi per {model}).", {
          frames,
          fps: form.fps,
          max: maxFrames,
          model: model.name,
        })}
      </span>
      {tooLong && (
        <span className="dim note block">
          {t("Durata superiore a quella consigliata per {model}: la qualità può calare e la memoria richiesta cresce.", {
            model: model.name,
          })}
        </span>
      )}
      <SeedField randomSeed={form.randomSeed} seed={form.seed} onChange={(patch) => update(patch)} />
      {v?.initImage && (
        <div className="field">
          <span className="row">
            <span>{t("Primo fotogramma")}</span>
            {form.initImage ? (
              <>
                <span className="mono">{fileName(form.initImage)}</span>
                <button type="button" className="btn-link" onClick={() => update({ initImage: null })}>
                  {t("Togli")}
                </button>
              </>
            ) : (
              <button
                type="button"
                className="btn-link"
                onClick={async () => {
                  const picked = await pickImage(t("Scegli il primo fotogramma"));
                  if (picked) update({ initImage: picked });
                }}
              >
                {t("Scegli…")}
              </button>
            )}
          </span>
        </div>
      )}
      {v?.endImage && (
        <div className="field">
          <span className="row">
            <span>{t("Ultimo fotogramma")}</span>
            {form.endImage ? (
              <>
                <span className="mono">{fileName(form.endImage)}</span>
                <button type="button" className="btn-link" onClick={() => update({ endImage: null })}>
                  {t("Togli")}
                </button>
              </>
            ) : (
              <button
                type="button"
                className="btn-link"
                onClick={async () => {
                  const picked = await pickImage(t("Scegli l'ultimo fotogramma"));
                  if (picked) update({ endImage: picked });
                }}
              >
                {t("Scegli…")}
              </button>
            )}
          </span>
        </div>
      )}
      <LoraPicker loras={status.settings.loras} value={form.loras} onChange={(loras) => update({ loras })} />
      <div className="row">
        <button type="button" className="btn primary" disabled={form.prompt.trim() === ""} onClick={createLocalVideo}>
          {t("Crea video")}
        </button>
        <span className="dim">
          {expected !== null
            ? t("Circa {time} su questo PC.", { time: formatDuration(expected) })
            : t("Il tempo si stima dopo il primo video con questo modello.")}
        </span>
      </div>
    </section>
  );
}
