import { useCallback, useEffect, useRef, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  AUDIO_EXTENSIONS,
  api,
  size,
  type DownloadState,
  type InstallProgress,
  type TranscriptionActivity,
  type TranscriptionJob,
  type TranscriptionSettings,
  type TranscriptionStatus,
  type WhisperModelInfo,
  type WhisperVariant,
} from "../api";
import { locale, msg, t, tc, tn } from "../i18n";
import { clock, jobPercent } from "../transcription";
import { confirmAction } from "../dialogs";
import { InfoTip } from "../components/InfoTip";

/** Ogni quanto si legge l'avanzamento dei lavori e dei download. */
const POLL_MS = 1000;

const VARIANT_LABEL: Record<WhisperVariant, string> = {
  cuda: msg("per GPU NVIDIA (CUDA), lavora anche sul processore"),
  cpu: msg("solo processore"),
};

const MODEL_NOTE: Record<string, string> = {
  "large-v3-turbo": msg("Veloce e preciso in 99 lingue: per le lingue che Parakeet non conosce."),
  "large-v3-turbo-q8_0": msg("Turbo con poco più di metà memoria e quasi la stessa qualità."),
  "large-v3-turbo-q5_0": msg("Turbo compresso: un terzo della memoria, qualità di poco inferiore."),
  "parakeet-tdt-0.6b-v3": msg("NVIDIA Parakeet: il più veloce, adatto al processore. Riconosce da solo la lingua."),
  "large-v3": msg("La qualità più alta di Whisper, ma lento: per i file difficili e per tradurre."),
  "large-v3-q5_0": msg("large-v3 compresso: un terzo della memoria, per tradurre anche sul processore."),
  medium: msg("Traduce con metà memoria di large-v3."),
  "medium-q5_0": msg("medium compresso: leggero, traduce anche sul processore."),
  small: msg("Veloce e leggero, meno preciso: per i PC con poca memoria."),
  "small-q5_1": msg("Il più leggero, il meno preciso."),
};

/** Le lingue di Parakeet TDT 0.6B v3 (le altre le riconosce solo Whisper). */
const PARAKEET_LANGUAGES = new Set([
  "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it",
  "lv", "lt", "mt", "pl", "pt", "ro", "sk", "sl", "es", "sv", "ru", "uk",
]);

type Use = "files" | "chat" | "translate";

const USE_LABEL: Record<Use, string> = {
  files: msg("file"),
  chat: msg("chat"),
  translate: msg("traduzione"),
};

/** A quali usi serve ogni modello scaricato (ADR 0034). */
function usesOf(status: TranscriptionStatus): Map<string, Use[]> {
  const settings = status.settings;
  const downloaded = status.models.filter((m) => m.path !== null);
  // Come nel nucleo: senza una scelta, traduce il primo scaricato che sa farlo.
  const translator = settings.translateModel ?? downloaded.find((m) => m.translates)?.path ?? null;
  const uses = new Map<string, Use[]>();
  const add = (path: string | null, use: Use) => {
    if (path === null || !downloaded.some((m) => m.path === path)) return;
    uses.set(path, [...(uses.get(path) ?? []), use]);
  };
  add(settings.model, "files");
  add(settings.chatModel ?? settings.model, "chat");
  add(translator, "translate");
  return uses;
}

/** Lingue proposte; i nomi vengono da `Intl`, nella lingua dell'interfaccia. */
const LANGUAGES = ["it", "en", "es", "fr", "de", "pt", "nl", "ro", "pl", "ru", "uk", "ar", "zh", "ja"];

function languageName(code: string): string {
  try {
    return new Intl.DisplayNames([locale()], { type: "language" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** Trascrizione di file audio con whisper.cpp: lavori, modelli, opzioni e motore (ADR 0031). */
export function TranscriptionArea({
  mode = "all",
  onOpenModels,
}: {
  /** "studio" = solo lavori e opzioni (in Audio & Voce); "models" = solo motori/modelli (in Modelli & Motori); "all" = completo. */
  mode?: "studio" | "models" | "all";
  onOpenModels?: () => void;
} = {}) {
  const [status, setStatus] = useState<TranscriptionStatus | null>(null);
  const [activity, setActivity] = useState<TranscriptionActivity | null>(null);
  const [error, setError] = useState<string | null>(null);
  const finishedDownloads = useRef<Set<string>>(new Set());
  const wasInstalling = useRef(false);

  const refresh = useCallback(() => {
    api
      .transcriptionStatus()
      .then(setStatus)
      .catch((e) => setError(String(e)));
  }, []);

  const poll = useCallback(() => {
    api
      .transcriptionActivity()
      .then((next) => {
        setActivity(next);
        // Un modello appena scaricato compare nell'elenco (e può diventare quello in uso).
        const done = next.downloads.filter((d) => d.phase === "done" && !finishedDownloads.current.has(d.id));
        done.forEach((d) => finishedDownloads.current.add(d.id));
        // Anche a installazione finita: la versione nuova compare tra quelle installate.
        const installing = next.installing || (next.install?.running ?? false);
        const installEnded = wasInstalling.current && !installing;
        wasInstalling.current = installing;
        if (done.length > 0 || installEnded) refresh();
      })
      .catch(() => {});
  }, [refresh]);

  useEffect(() => {
    refresh();
    poll();
    const timer = window.setInterval(poll, POLL_MS);
    return () => window.clearInterval(timer);
  }, [refresh, poll]);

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

  const saveSettings = (patch: Partial<TranscriptionSettings>) => {
    if (!status) return;
    const settings = { ...status.settings, ...patch };
    setStatus({ ...status, settings });
    act(() => api.setTranscriptionSettings(settings));
  };

  if (!status) {
    return (
      <div className={mode === "models" ? "pane-body" : "workspace-body"}>
        {error ? <p className="error pre">{tc(error)}</p> : <p className="dim">{t("Caricamento…")}</p>}
      </div>
    );
  }

  const ready = status.active !== null && status.settings.model !== null;

  if (mode === "models") {
    return (
      <>
        <WhisperEngineSection status={status} activity={activity} act={act} />
        <ModelsSection status={status} activity={activity} act={act} />
        <UsesSection status={status} onChange={saveSettings} />
        {error && (
          <p className="error pre" role="alert">
            {tc(error)}
          </p>
        )}
      </>
    );
  }

  if (mode === "studio") {
    return (
      <div className="workspace-body cols-2-wide">
        <section className="pane">
          <div className="pane-head">
            <h2>
              {t("Opzioni di trascrizione")}
              <InfoTip
                text={t(
                  "Trascrive file audio su questo PC con whisper.cpp: le registrazioni non lasciano il computer.",
                )}
              />
            </h2>
            {!ready && onOpenModels && (
              <button className="btn compact" onClick={onOpenModels}>
                {t("Configura motore")} ↗
              </button>
            )}
          </div>
          <div className="pane-body">
            <OptionsSection
              status={status}
              vadDownload={activity?.downloads.find((d) => d.id === "vad") ?? null}
              act={act}
              onChange={saveSettings}
            />
          </div>
        </section>

        <section className="pane">
          <div className="pane-head">
            <h2>{t("Trascrivi file")}</h2>
          </div>
          <div className="pane-body">
            <JobsSection
              status={status}
              activity={activity}
              ready={ready}
              onError={setError}
              onChange={poll}
              onOpenModels={onOpenModels}
            />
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

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Trascrizione")}</h1>
          <InfoTip
            text={t(
              "Trascrive file audio su questo PC con whisper.cpp: le registrazioni non lasciano il computer.",
            )}
          />
        </div>
      </div>
      <div className="workspace-body cols-2-wide">
        <div className="pane-stack">
          <section className="pane">
            <div className="pane-body">
              <JobsSection status={status} activity={activity} ready={ready} onError={setError} onChange={poll} />
            </div>
          </section>
          <section className="pane">
            <div className="pane-body">
              <OptionsSection
                status={status}
                vadDownload={activity?.downloads.find((d) => d.id === "vad") ?? null}
                act={act}
                onChange={saveSettings}
              />
            </div>
          </section>
        </div>

        <section className="pane">
          <div className="pane-body">
            <ModelsSection status={status} activity={activity} act={act} />
            <UsesSection status={status} onChange={saveSettings} />
            <WhisperEngineSection status={status} activity={activity} act={act} />
            {error && (
              <p className="error pre" role="alert">
                {tc(error)}
              </p>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}

// ── Lavori ───────────────────────────────────────────────────────────────

function JobsSection({
  status,
  activity,
  ready,
  onError,
  onChange,
  onOpenModels,
}: {
  status: TranscriptionStatus;
  activity: TranscriptionActivity | null;
  ready: boolean;
  onError: (error: string | null) => void;
  onChange: () => void;
  onOpenModels?: () => void;
}) {
  // Quelli partiti dalla chat si vedono e si chiudono lì.
  const jobs = (activity?.jobs ?? []).filter((j) => !j.attachment);
  const server = activity?.server ?? null;

  const pick = async () => {
    const picked = await open({
      multiple: true,
      title: t("Scegli i file audio da trascrivere"),
      filters: [{ name: t("File audio"), extensions: AUDIO_EXTENSIONS }],
    });
    const paths = picked === null ? [] : Array.isArray(picked) ? picked : [picked];
    onError(null);
    for (const path of paths) {
      try {
        await api.startTranscription(path, false, false);
      } catch (e) {
        onError(String(e));
      }
    }
    onChange();
  };

  return (
    <section className="section">
      <div className="section-head">
        <h2>{t("Trascrivi file")}</h2>
        <button className="btn primary" disabled={!ready} onClick={pick}>
          {t("Scegli file audio…")}
        </button>
      </div>
      {!ready && (
        <div className="estimate bad">
          {status.active === null
            ? t("Per trascrivere installa whisper.cpp (in fondo alla pagina) e scarica un modello.")
            : t("Scarica o scegli un modello di trascrizione.")}
          {onOpenModels && (
            <>
              {" "}
              <button className="btn-link" onClick={onOpenModels}>
                {t("Apri Modelli & Motori")}
              </button>
            </>
          )}
        </div>
      )}
      {ready && jobs.length === 0 && (
        <p className="dim note">
          {t("MP3, M4A/AAC, FLAC, OGG Vorbis e WAV. Il risultato si salva in .txt o, con i tempi, in .srt.")}
        </p>
      )}
      {server && (
        <p className="dim note">
          {server.gpu
            ? t("{model} è in memoria sulla GPU; si chiude da solo dopo 5 minuti senza lavoro.", { model: server.modelName })
            : t("{model} è in memoria sul processore; si chiude da solo dopo 5 minuti senza lavoro.", {
                model: server.modelName,
              })}
        </p>
      )}
      <div className="engine-list" aria-live="polite">
        {jobs.map((job) => (
          <JobCard key={job.id} job={job} onError={onError} onChange={onChange} />
        ))}
      </div>
    </section>
  );
}

/** Che cosa sta facendo un lavoro, in una riga. */
function jobLabel(job: TranscriptionJob): string {
  switch (job.phase) {
    case "queued":
      return t("In coda");
    case "running": {
      const where = job.gpu ? t("sulla GPU") : t("sul processore");
      if (job.totalSecs && job.totalSecs > 0) {
        return t("Trascrizione {where}: {done} di {total} (pezzo {chunk} di {chunks})", {
          where,
          done: clock(job.doneSecs),
          total: clock(job.totalSecs),
          chunk: Math.min(job.chunk + 1, job.chunks ?? job.chunk + 1),
          chunks: job.chunks ?? "?",
        });
      }
      return t("Trascrizione {where}: {done} di audio", { where, done: clock(job.doneSecs) });
    }
    case "done":
      return t("Fatto: {duration} di audio, {chars} caratteri", { duration: clock(job.doneSecs), chars: job.chars });
    case "cancelled":
      return t("Interrotta");
    case "failed":
      return t("Non riuscita");
  }
}

function JobCard({
  job,
  onError,
  onChange,
}: {
  job: TranscriptionJob;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const active = job.phase === "queued" || job.phase === "running";
  const stem = job.fileName.replace(/\.[^.]+$/, "");

  const run = async (action: () => Promise<unknown>) => {
    onError(null);
    try {
      await action();
    } catch (e) {
      onError(String(e));
    }
    onChange();
  };

  const saveAs = (srt: boolean) =>
    run(async () => {
      const extension = srt ? "srt" : "txt";
      const path = await save({
        title: srt ? t("Salva i sottotitoli") : t("Salva la trascrizione"),
        defaultPath: `${stem}.${extension}`,
        filters: [{ name: srt ? t("Sottotitoli SRT") : t("Testo"), extensions: [extension] }],
      });
      if (path) await api.saveTranscription(job.id, path);
    });

  const copy = () =>
    run(async () => {
      await navigator.clipboard.writeText(await api.transcriptionText(job.id, false));
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });

  const retryOnCpu = () =>
    run(async () => {
      await api.startTranscription(job.path, true, false);
      await api.dismissTranscription(job.id);
    });

  return (
    <div className={job.phase === "failed" ? "estimate bad" : "estimate"}>
      <div className="hub-progress-head">
        <span>
          <strong>{job.fileName}</strong> <span className="dim">· {jobLabel(job)}</span>
          {job.language && job.phase === "done" && <span className="dim"> · {languageName(job.language)}</span>}
        </span>
        <span className="row">
          {active && (
            <button className="btn" onClick={() => run(() => api.cancelTranscription(job.id))}>
              {t("Interrompi")}
            </button>
          )}
          {job.phase === "done" && (
            <>
              <button className="btn" onClick={() => saveAs(false)}>
                {t("Salva .txt")}
              </button>
              <button className="btn" onClick={() => saveAs(true)}>
                {t("Salva .srt")}
              </button>
              <button className="btn" onClick={copy}>
                {copied ? t("Copiato") : t("Copia il testo")}
              </button>
            </>
          )}
          {job.retryOnCpu && (
            <button className="btn" onClick={retryOnCpu}>
              {t("Trascrivi sul processore")}
            </button>
          )}
          {!active && (
            <button
              className="conversation-delete"
              aria-label={t("Togli dall'elenco")}
              title={t("Togli dall'elenco")}
              onClick={() => run(() => api.dismissTranscription(job.id))}
            >
              ×
            </button>
          )}
        </span>
      </div>
      {job.error && <div className="pre">{tc(job.error)}</div>}
      {active && (
        <div
          className="meter-track engine-progress"
          role="progressbar"
          aria-label={job.fileName}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={jobPercent(job)}
        >
          <div className={job.totalSecs ? "meter-fill" : "meter-fill indeterminate"} style={{ width: `${job.totalSecs ? jobPercent(job) : 100}%` }} />
        </div>
      )}
    </div>
  );
}

// ── Modelli ──────────────────────────────────────────────────────────────

function ModelsSection({
  status,
  activity,
  act,
}: {
  status: TranscriptionStatus;
  activity: TranscriptionActivity | null;
  act: (action: () => Promise<unknown>) => void;
}) {
  const [adding, setAdding] = useState<{ path: string; engine: "auto" | "whisper" | "parakeet" } | null>(null);
  const downloads = activity?.downloads ?? [];
  const vram = status.hasNvidia && (status.active?.endsWith("-cuda") ?? false);
  const uses = usesOf(status);

  const addFile = async () => {
    const picked = await open({
      title: t("Scegli un modello di trascrizione"),
      filters: [{ name: t("Modelli di trascrizione (.bin, .gguf)"), extensions: ["bin", "gguf"] }],
    });
    if (typeof picked !== "string") return;
    const isGguf = picked.toLowerCase().endsWith(".gguf");
    setAdding({ path: picked, engine: isGguf ? "parakeet" : "auto" });
  };

  const confirmAdd = () => {
    if (!adding) return;
    const engine = adding.engine === "auto" ? null : adding.engine;
    const path = adding.path;
    setAdding(null);
    act(() => api.addWhisperModel(path, engine));
  };

  return (
    <section className="section">
      <div className="section-head">
        <h2>{t("Modelli")}</h2>
        <button className="btn" onClick={addFile}>
          {t("Aggiungi un file…")}
        </button>
      </div>
      {adding && (
        <div className="estimate">
          <span className="mono block">{adding.path}</span>
          <div className="field">
            <label htmlFor="whisper-custom-engine">{t("Motore del modello")}</label>
            <select
              id="whisper-custom-engine"
              value={adding.engine}
              onChange={(e) => setAdding({ ...adding, engine: e.target.value as "auto" | "whisper" | "parakeet" })}
            >
              <option value="auto">{t("Automatico (dal nome del file)")}</option>
              <option value="whisper">{t("Whisper (.bin ggml)")}</option>
              <option value="parakeet">{t("Parakeet (.bin o .gguf)")}</option>
            </select>
          </div>
          <div className="row">
            <button className="btn primary" onClick={confirmAdd}>
              {t("Aggiungi")}
            </button>
            <button className="btn-link" onClick={() => setAdding(null)}>
              {t("Annulla")}
            </button>
          </div>
        </div>
      )}
      <div className="engine-list">
        {status.models.map((model) => (
          <ModelRow
            key={model.path ?? model.catalogId ?? model.name}
            model={model}
            uses={model.path !== null ? (uses.get(model.path) ?? []) : []}
            recommended={model.catalogId === status.recommendedModel}
            vram={vram}
            download={downloads.find((d) => d.id === model.catalogId) ?? null}
            act={act}
          />
        ))}
      </div>
      <p className="dim note">
        {t("Da Hugging Face (ggerganov/whisper.cpp e ggml-org/parakeet-GGUF), controllati con la loro impronta. La memoria indicata è una stima.")}
      </p>
    </section>
  );
}

function ModelRow({
  model,
  uses,
  recommended,
  vram,
  download,
  act,
}: {
  model: WhisperModelInfo;
  uses: Use[];
  recommended: boolean;
  vram: boolean;
  download: DownloadState | null;
  act: (action: () => Promise<unknown>) => void;
}) {
  const downloading = download?.phase === "downloading";
  const note = model.catalogId ? MODEL_NOTE[model.catalogId] : null;
  const memory = vram
    ? t("circa {size} di VRAM", { size: size(model.memoryBytes) })
    : t("circa {size} di RAM", { size: size(model.memoryBytes) });
  const languages = model.engine === "parakeet" ? t("25 lingue europee") : t("99 lingue");

  return (
    <div className="folder whisper-model">
      <span>
        <strong>{model.name}</strong>
        {recommended && <span className="badge">{t("Consigliato per questo PC")}</span>}
        {uses.length > 0 && (
          <span className="badge">{t("In uso: {uses}", { uses: uses.map((u) => t(USE_LABEL[u])).join(", ") })}</span>
        )}
        <span className="dim">
          {" "}
          · {size(model.sizeBytes)} · {memory} · {languages} · {model.translates ? t("traduce") : t("non traduce")}
          {model.path === null && !model.catalogId && ` · ${t("file non trovato")}`}
        </span>
        {note && <span className="dim note block">{t(note)}</span>}
        {download && <WhisperDownload download={download} />}
      </span>
      <span className="row">
        {model.path !== null && !uses.includes("files") && (
          <button className="btn-link" onClick={() => act(() => api.addWhisperModel(model.path!))}>
            {t("Usa per i file")}
          </button>
        )}
        {model.path === null && model.catalogId && !downloading && (
          <button className="btn" onClick={() => act(() => api.startWhisperModelDownload(model.catalogId!))}>
            {download?.phase === "cancelled" ? t("Riprendi") : t("Scarica")}
          </button>
        )}
        {(model.path !== null || !model.catalogId) && (
          <button
            className="btn-link"
            onClick={async () => {
              const question = t("Eliminare {name} dal disco? Per usarlo di nuovo andrà riscaricato.", {
                name: model.name,
              });
              if (model.owned && !(await confirmAction(question))) return;
              act(() => api.removeWhisperModel(model.path ?? ""));
            }}
            title={model.owned ? t("Cancella il file dal disco") : t("Toglie il modello dall'elenco, il file resta")}
          >
            {model.owned ? t("Elimina") : t("Togli")}
          </button>
        )}
      </span>
    </div>
  );
}

// ── A cosa servono ───────────────────────────────────────────────────────

function UsesSection({
  status,
  onChange,
}: {
  status: TranscriptionStatus;
  onChange: (patch: Partial<TranscriptionSettings>) => void;
}) {
  const settings = status.settings;
  const downloaded = status.models.filter((m) => m.path !== null);
  const translators = downloaded.filter((m) => m.translates);
  if (downloaded.length === 0) return null;

  const option = (m: WhisperModelInfo) => (
    <option key={m.path!} value={m.path!}>
      {m.name}
    </option>
  );

  return (
    <section className="section">
      <h2>{t("A cosa servono")}</h2>
      <p className="dim note">{t("Un modello per ogni uso: per esempio uno veloce per la chat e uno che traduce.")}</p>
      <div className="field">
        <label htmlFor="use-files">{t("File della pagina Trascrizione")}</label>
        <select id="use-files" value={settings.model ?? ""} onChange={(e) => onChange({ model: e.target.value || null })}>
          {settings.model === null && <option value="">{t("Nessuno")}</option>}
          {downloaded.map(option)}
        </select>
      </div>
      <div className="field">
        <label htmlFor="use-chat">{t("Audio allegati in chat")}</label>
        <select id="use-chat" value={settings.chatModel ?? ""} onChange={(e) => onChange({ chatModel: e.target.value || null })}>
          <option value="">{t("Come per i file")}</option>
          {downloaded.map(option)}
        </select>
      </div>
      <div className="field">
        <label htmlFor="use-translate">{t("Traduzione in inglese")}</label>
        <select
          id="use-translate"
          value={settings.translateModel ?? ""}
          onChange={(e) => onChange({ translateModel: e.target.value || null })}
        >
          <option value="">{t("Il migliore tra quelli scaricati che traducono")}</option>
          {translators.map(option)}
        </select>
        {translators.length === 0 && <span className="dim note">{t(NO_TRANSLATOR)}</span>}
      </div>
    </section>
  );
}

const NO_TRANSLATOR = msg(
  "Nessun modello scaricato sa tradurre: per tradurre scarica large-v3, medium o small (i turbo e Parakeet non traducono).",
);

function WhisperDownload({ download }: { download: DownloadState }) {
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
          {download.phase === "cancelled" && t("Download interrotto al {percent}%.", { percent })}
          {download.phase === "failed" && (download.error ? tc(download.error) : t("Download non riuscito."))}
        </span>
        {download.phase === "downloading" ? (
          <button className="btn-link" onClick={() => api.cancelWhisperDownload(download.id)}>
            {t("Interrompi")}
          </button>
        ) : (
          <button className="btn-link" onClick={() => api.dismissWhisperDownload(download.id)}>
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

// ── Opzioni ──────────────────────────────────────────────────────────────

function OptionsSection({
  status,
  vadDownload,
  act,
  onChange,
}: {
  status: TranscriptionStatus;
  vadDownload: DownloadState | null;
  act: (action: () => Promise<unknown>) => void;
  onChange: (patch: Partial<TranscriptionSettings>) => void;
}) {
  const settings = status.settings;
  const cuda = status.active?.endsWith("-cuda") ?? false;
  const downloaded = status.models.filter((m) => m.path !== null);
  const canTranslate = downloaded.some((m) => m.translates);
  // Parakeet riconosce da solo la lingua tra le sue 25 e non la si può fissare.
  const parakeetInUse = downloaded.some(
    (m) => m.engine === "parakeet" && (m.path === settings.model || m.path === (settings.chatModel ?? settings.model)),
  );
  const languages =
    settings.language && !LANGUAGES.includes(settings.language) ? [...LANGUAGES, settings.language] : LANGUAGES;

  return (
    <section className="section">
      <h2>{t("Opzioni")}</h2>
      <div className="field">
        <label htmlFor="transcription-language">{t("Lingua del parlato")}</label>
        <select
          id="transcription-language"
          value={settings.language ?? ""}
          onChange={(e) => onChange({ language: e.target.value || null })}
        >
          <option value="">{t("Riconosci da sola")}</option>
          {languages.map((code) => (
            <option key={code} value={code}>
              {languageName(code)}
            </option>
          ))}
        </select>
        <span className="dim note">{t("Fissarla è più affidabile con i file corti o rumorosi.")}</span>
        {parakeetInUse && (
          <span
            className={settings.language && !PARAKEET_LANGUAGES.has(settings.language) ? "estimate bad block" : "dim note block"}
          >
            {t("Parakeet riconosce da solo la lingua tra 25 lingue europee: la lingua scelta qui vale solo per Whisper.")}
          </span>
        )}
      </div>
      <div className="field">
        <label className="check">
          <input type="checkbox" checked={settings.translate} onChange={(e) => onChange({ translate: e.target.checked })} />
          <span>{t("Traduci in inglese invece di trascrivere")}</span>
        </label>
        {settings.translate && !canTranslate && (
          <span className="estimate bad block" role="alert">
            {t(NO_TRANSLATOR)}
          </span>
        )}
      </div>
      <div className="field">
        <label className="check">
          <input type="checkbox" checked={settings.vad} onChange={(e) => onChange({ vad: e.target.checked })} />
          <span>{t("Salta le parti senza voce (filtro VAD)")}</span>
        </label>
        <span className="dim note">
          {t("Evita le frasi inventate su musica, rumore e silenzi lunghi, e rende più veloci i file con molte pause. Vale per Whisper; Parakeet non ne ha bisogno.")}
        </span>
        {settings.vad && !status.vadReady && downloaded.some((m) => m.engine === "whisper") && (
          <span className="row">
            <span className="dim note">{t("Il filtro non è ancora scaricato: finché manca, si trascrive senza.")}</span>
            {vadDownload?.phase !== "downloading" && (
              <button className="btn-link" onClick={() => act(() => api.startWhisperModelDownload("vad"))}>
                {t("Scarica il filtro (885 KB)")}
              </button>
            )}
          </span>
        )}
        {vadDownload && <WhisperDownload download={vadDownload} />}
      </div>
      {cuda && (
        <div className="field">
          <label htmlFor="transcription-device">{t("Dove lavora")}</label>
          <select
            id="transcription-device"
            value={settings.device}
            onChange={(e) => onChange({ device: e.target.value as TranscriptionSettings["device"] })}
          >
            <option value="auto">{t("Sulla GPU, se il modello entra nella VRAM libera")}</option>
            <option value="cpu">{t("Sempre sul processore (lascia libera la VRAM)")}</option>
          </select>
          <span className="dim note">
            {t("Sulla GPU il modello sta accanto ai modelli di chat caricati: se non c'è posto la trascrizione lo dice e propone il processore.")}
          </span>
        </div>
      )}
    </section>
  );
}

// ── Motore ───────────────────────────────────────────────────────────────

function WhisperEngineSection({
  status,
  activity,
  act,
}: {
  status: TranscriptionStatus;
  activity: TranscriptionActivity | null;
  act: (action: () => Promise<unknown>) => void;
}) {
  const [choice, setChoice] = useState<WhisperVariant | null>(null);
  const picked = choice ?? status.settings.variant ?? status.recommended;
  const pickedSize = status.variants.find((v) => v.variant === picked)?.downloadBytes ?? 0;
  const installed = new Set(status.engines.map((e) => e.variant));
  // Lo stato dell'installazione è nel nucleo: resta giusto anche dopo aver
  // lasciato la pagina ed esserci tornati.
  const current = activity?.install ?? null;
  const busy = (activity?.installing ?? false) || (current?.running ?? false);
  const progress: InstallProgress | null = busy ? (current?.progress ?? null) : null;
  const failed = current && !current.running && current.error ? current : null;

  const install = () => act(() => api.startWhisperInstall(picked));

  const percent = progress ? Math.round((progress.doneBytes / Math.max(1, progress.totalBytes)) * 100) : 0;

  return (
    <section className="section">
      <h2>{t("Motore")}</h2>
      {status.engines.length === 0 && !busy && (
        <div className="estimate bad">
          {tn("Per trascrivere serve {engine}, che non è ancora installato.", { engine: <strong>whisper.cpp</strong> })}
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
                    <button
                      className="btn-link"
                      onClick={() => act(() => api.setTranscriptionSettings({ ...status.settings, variant: engine.variant }))}
                    >
                      {t("Usa questa")}
                    </button>
                  )}
                  <button className="btn-link" disabled={busy} onClick={() => act(() => api.removeWhisper(engine.dirName))}>
                    {t("Elimina")}
                  </button>
                </span>
              </div>
            );
          })}
        </div>
      )}
      {!busy && (
        <div className="field">
          <label htmlFor="whisper-variant">
            {status.engines.length === 0 ? t("Variante da installare") : t("Installa un'altra variante")}
          </label>
          <div className="row">
            <select id="whisper-variant" value={picked} onChange={(e) => setChoice(e.target.value as WhisperVariant)}>
              {status.variants.map((v) => (
                <option key={v.variant} value={v.variant}>
                  {t(VARIANT_LABEL[v.variant])}
                  {v.variant === status.recommended ? ` — ${t("consigliata per questo PC")}` : ""}
                  {installed.has(v.variant) ? ` — ${t("installata")}` : ""}
                </option>
              ))}
            </select>
            <button className={status.engines.length === 0 ? "btn primary" : "btn"} onClick={install}>
              {installed.has(picked) ? t("Reinstalla") : t("Scarica e installa")}
            </button>
          </div>
          <span className="dim note">
            {t("Versione {build} {variant} — download di {size} da github.com/ggml-org/whisper.cpp", {
              build: status.build,
              variant: t(VARIANT_LABEL[picked]),
              size: size(pickedSize),
            })}
          </span>
          {!status.variants.some((v) => v.variant === "cuda") ? (
            <span className="dim note">
              {t("Su questo sistema whisper.cpp pubblica solo la versione per processore.")}
            </span>
          ) : (
            !status.hasNvidia && (
              <span className="dim note">
                {t("Per le GPU AMD e Intel whisper.cpp non pubblica una versione dedicata: si trascrive sul processore.")}
              </span>
            )
          )}
        </div>
      )}
      {failed && (
        <div className="estimate bad" role="alert">
          <div className="hub-progress-head">
            <span>
              {t("Installazione di whisper.cpp {variant} non riuscita.", { variant: t(VARIANT_LABEL[failed.variant]) })}
            </span>
            <button className="btn-link" onClick={() => act(() => api.dismissWhisperInstall())}>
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
              ? t("Installazione di whisper.cpp in corso…")
              : progress.phase === "download"
                ? t("Download di whisper.cpp: {percent}% ({done} di {total})", {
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
