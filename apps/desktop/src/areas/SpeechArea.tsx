import { useCallback, useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  SPEECH_MAX_CHARS,
  SPEECH_PREVIEW_KEY,
  api,
  onVoiceEvent,
  type AudioFormat,
  type SpeechFileRequest,
  type SpeechJob,
  type SpeechVoice,
  type VoiceRef,
} from "../api";
import { msg, num, t, tc } from "../i18n";
import { clock } from "../transcription";
import { InfoTip } from "../components/InfoTip";

/** Ogni quanto si legge l'avanzamento dei lavori. */
const POLL_MS = 1000;

/**
 * Il testo e le scelte restano finché l'app è aperta: lasciando la pagina e
 * tornandoci non si perde un testo lungo appena incollato.
 */
const draft = {
  text: "",
  language: "auto",
  voice: "",
  rate: null as number | null,
  format: "mp3" as AudioFormat,
};

const SOURCE_LABEL: Record<SpeechJob["source"], string> = {
  page: msg("dalla pagina"),
  tool: msg("chiesto da un modello"),
  api: msg("dall'API locale"),
};

const encode = (voice: VoiceRef) => `${voice.engine}:${voice.id}`;

function decode(value: string): VoiceRef | null {
  const at = value.indexOf(":");
  if (at < 0) return null;
  const engine = value.slice(0, at);
  return engine === "windows" || engine === "piper" || engine === "custom" || engine === "sample"
    ? { engine, id: value.slice(at + 1) }
    : null;
}

/** Il nome proposto per il file: le prime parole del testo. */
export function suggestedName(text: string): string {
  const words = text
    .replace(/[#*_`>|[\](){}]/g, " ")
    .split(/\s+/)
    .map((w) => w.replace(/[^\p{L}\p{N}'-]/gu, ""))
    .filter((w) => w.length > 0)
    .slice(0, 6)
    .join(" ")
    .slice(0, 60)
    .trim();
  return words || t("sintesi");
}

/** Byte in KB o MB. */
function fileSize(bytes: number): string {
  return bytes < 1024 ** 2
    ? `${num(Math.max(1, Math.round(bytes / 1024)))} KB`
    : `${num(bytes / 1024 ** 2, { maximumFractionDigits: 1 })} MB`;
}

/** Dal testo a un file MP3 o WAV con le voci dell'app (ADR 0039). */
export function SpeechArea({
  embedded = false,
  onOpenModels,
}: {
  embedded?: boolean;
  onOpenModels?: () => void;
} = {}) {
  const [text, setText] = useState(draft.text);
  const [language, setLanguage] = useState(draft.language);
  const [voice, setVoice] = useState(draft.voice);
  const [rate, setRate] = useState<number>(draft.rate ?? 1);
  // La prima volta la velocità parte da quella delle impostazioni.
  const [rateChosen] = useState(draft.rate !== null);
  const [format, setFormat] = useState<AudioFormat>(draft.format);
  const [voices, setVoices] = useState<SpeechVoice[] | null>(null);
  const [jobs, setJobs] = useState<SpeechJob[]>([]);
  const [speaking, setSpeaking] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    Object.assign(draft, { text, language, voice, rate, format });
  }, [text, language, voice, rate, format]);

  useEffect(() => {
    api
      .speechVoices()
      .then(setVoices)
      .catch((e) => setError(String(e)));
    if (!rateChosen) {
      api
        .voiceSettings()
        .then((settings) => setRate(settings.rate))
        .catch(() => {});
    }
    let stop: (() => void) | undefined;
    let gone = false;
    onVoiceEvent((event) => {
      if (event.type === "speaking") setSpeaking(event.key);
      if (event.type === "speakError") setError(event.message);
    }).then((unlisten) => (gone ? unlisten() : (stop = unlisten)));
    return () => {
      gone = true;
      stop?.();
    };
  }, [rateChosen]);

  const poll = useCallback(() => {
    api
      .speechJobs()
      .then(setJobs)
      .catch(() => {});
  }, []);

  useEffect(() => {
    poll();
    const timer = window.setInterval(poll, POLL_MS);
    return () => window.clearInterval(timer);
  }, [poll]);

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
    poll();
  };

  const chars = [...text].length;
  const tooLong = chars > SPEECH_MAX_CHARS;
  const empty = text.trim().length === 0;
  const chosen = voices?.find((v) => encode(v) === voice) ?? null;

  const request = (destination: string): SpeechFileRequest => ({
    text,
    destination,
    format,
    voice: decode(voice),
    language: language === "auto" ? null : language,
    rate,
  });

  const openFile = () =>
    run(async () => {
      const picked = await open({
        title: t("Scegli il testo da leggere"),
        filters: [{ name: t("Testo"), extensions: ["txt", "md", "markdown"] }],
      });
      if (typeof picked === "string") setText(await api.readSpeechText(picked));
    });

  const listen = () => {
    if (speaking === SPEECH_PREVIEW_KEY) {
      api.stopReading().catch(() => {});
      return;
    }
    run(() => api.previewSpeechFile(request("")));
  };

  const create = () =>
    run(async () => {
      const path = await save({
        title: t("Salva il file audio"),
        defaultPath: `${suggestedName(text)}.${format}`,
        filters: [{ name: format === "mp3" ? "MP3" : "WAV", extensions: [format] }],
      });
      if (path) await api.startSpeechFile(request(path));
    });

  const windowsVoices = voices?.filter((v) => v.engine === "windows") ?? [];
  const piperVoices = voices?.filter((v) => v.engine === "piper") ?? [];
  const customVoices = voices?.filter((v) => v.engine === "custom") ?? [];
  const sampleVoices = voices?.filter((v) => v.engine === "sample") ?? [];

  const body = (
    <div className="workspace-body cols-2-editor">
      <section className="pane">
        <div className="pane-head">
          <h2>
            {t("Testo")}
            <InfoTip
              text={t(
                "Legge un testo con le voci dell'app e lo salva in un file MP3 o WAV. Tutto avviene su questo PC: il testo non esce dal computer.",
              )}
            />
          </h2>
          <span className="row">
            <button className="btn compact" onClick={openFile}>
              {t("Apri un file…")}
            </button>
            <button className="btn compact" disabled={empty} onClick={() => setText("")}>
              {t("Svuota")}
            </button>
          </span>
        </div>
        <div className="pane-body">
          <div className="speech-textarea-wrap">
            <textarea
              id="speech-text"
              aria-label={t("Testo da leggere")}
              rows={12}
              value={text}
              placeholder={t("Incolla o scrivi il testo da leggere. Il Markdown si legge come testo: i blocchi di codice si saltano.")}
              onChange={(e) => setText(e.target.value)}
            />
          </div>
          <p className={tooLong ? "error note" : "dim note"} style={{ margin: 0 }}>
            {t("{n} di {max} caratteri", { n: chars, max: SPEECH_MAX_CHARS })}
            {tooLong && ` · ${t("Il testo è troppo lungo: dividilo in più file.")}`}
          </p>
        </div>
      </section>

      <div className="pane-stack">
        <section className="pane">
          <div className="pane-head">
            <h2>{t("Voce e formato")}</h2>
            {onOpenModels && (
              <button className="btn-link" onClick={onOpenModels}>
                {t("Gestisci voci")} ↗
              </button>
            )}
          </div>
          <div className="pane-body">
            <div className="form-grid-2">
              <div className="field">
                <label htmlFor="speech-language">{t("Lingua del testo")}</label>
                <select id="speech-language" value={language} onChange={(e) => setLanguage(e.target.value)}>
                  <option value="auto">{t("Riconosci dal testo")}</option>
                  <option value="it">{t("Italiano")}</option>
                  <option value="en">{t("Inglese")}</option>
                </select>
              </div>

              <div className="field">
                <label htmlFor="speech-rate">
                  {t("Velocità")}{" "}
                  <span className="dim">{num(rate, { minimumFractionDigits: 1, maximumFractionDigits: 1 })}×</span>
                </label>
                <input
                  id="speech-rate"
                  type="range"
                  min={0.5}
                  max={2}
                  step={0.1}
                  value={rate}
                  onChange={(e) => setRate(Number(e.target.value))}
                />
              </div>
            </div>

            <div className="field">
              <label htmlFor="speech-voice">{t("Voce")}</label>
              <select id="speech-voice" value={voice} onChange={(e) => setVoice(e.target.value)}>
                <option value="">{t("Quella scelta in Modelli & Motori → Audio per la lingua del testo")}</option>
                {windowsVoices.length > 0 && (
                  <optgroup label={t("Voci di sistema")}>
                    {windowsVoices.map((v) => (
                      <option key={encode(v)} value={encode(v)}>
                        {v.name} ({v.language})
                      </option>
                    ))}
                  </optgroup>
                )}
                {piperVoices.length > 0 && (
                  <optgroup label={t("Voci Piper scaricate")}>
                    {piperVoices.map((v) => (
                      <option key={encode(v)} value={encode(v)}>
                        {v.name} ({v.language})
                      </option>
                    ))}
                  </optgroup>
                )}
                {customVoices.length > 0 && (
                  <optgroup label={t("Modelli vocali caricati")}>
                    {customVoices.map((v) => (
                      <option key={encode(v)} value={encode(v)}>
                        {v.name} ({v.language})
                      </option>
                    ))}
                  </optgroup>
                )}
                {sampleVoices.length > 0 && (
                  <optgroup label={t("Voci campionate")}>
                    {sampleVoices.map((v) => (
                      <option key={encode(v)} value={encode(v)}>
                        {v.name} ({v.language})
                      </option>
                    ))}
                  </optgroup>
                )}
              </select>
              {chosen?.license && (
                <p className={chosen.commercial === false ? "estimate bad note" : "dim note"}>
                  {t("Licenza della voce: {license}.", { license: chosen.license })}{" "}
                  {chosen.commercial === false && t("Non permette l'uso commerciale del file creato.")}{" "}
                  {chosen.licenseUrl && (
                    <button
                      className="btn-link"
                      onClick={() => chosen.licenseUrl && api.openExternal(chosen.licenseUrl).catch(() => {})}
                    >
                      {t("Leggi la licenza")}
                    </button>
                  )}
                </p>
              )}
              {chosen?.engine === "windows" && (
                <p className="dim note">
                  {t("Le voci di sistema si usano secondo la licenza del sistema operativo: controllala prima di distribuire il file.")}
                </p>
              )}
              {voices !== null && piperVoices.length === 0 && customVoices.length === 0 && sampleVoices.length === 0 && (
                <p className="dim note">
                  {t("Voci più naturali (Piper), modelli caricati o voci campionate si gestiscono in Modelli & Motori → Audio.")}
                </p>
              )}
            </div>

            <fieldset className="field">
              <legend>{t("Formato")}</legend>
              <label className="row">
                <input type="radio" name="speech-format" checked={format === "mp3"} onChange={() => setFormat("mp3")} />
                {t("MP3 (128 kbps): file piccoli, da ascoltare ovunque")}
              </label>
              <label className="row">
                <input type="radio" name="speech-format" checked={format === "wav"} onChange={() => setFormat("wav")} />
                {t("WAV: senza perdita di qualità, file circa 5 volte più grandi")}
              </label>
            </fieldset>

            <div className="row speech-actions">
              <button className="btn" disabled={empty || tooLong} onClick={listen}>
                {speaking === SPEECH_PREVIEW_KEY ? t("Ferma") : t("Ascolta l'inizio")}
              </button>
              <button className="btn primary" disabled={empty || tooLong} onClick={create}>
                {t("Crea il file…")}
              </button>
            </div>
            {error && (
              <p className="error pre" role="alert">
                {tc(error)}
              </p>
            )}
          </div>
        </section>

        {jobs.length > 0 && (
          <section className="pane">
            <div className="pane-head">
              <h2>{t("File audio")}</h2>
            </div>
            <div className="pane-body">
              <div className="engine-list" aria-live="polite">
                {jobs.map((job) => (
                  <JobCard key={job.id} job={job} run={run} />
                ))}
              </div>
            </div>
          </section>
        )}
      </div>
    </div>
  );

  if (embedded) return body;

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Sintesi vocale")}</h1>
        </div>
      </div>
      {body}
    </div>
  );
}

/** Che cosa sta facendo un lavoro, in una riga. */
function jobLabel(job: SpeechJob): string {
  switch (job.phase) {
    case "queued":
      return t("In coda");
    case "running": {
      const left =
        job.done > 0 ? (job.elapsedSecs / job.done) * (job.total - job.done) : null;
      const base = t("Frase {done} di {total} · {audio} di audio", {
        done: job.done,
        total: job.total,
        audio: clock(job.audioSecs),
      });
      return left !== null && job.done >= 3 ? `${base} · ${t("circa {left} alla fine", { left: clock(left) })}` : base;
    }
    case "done":
      return t("Fatto: {audio} di audio", { audio: clock(job.audioSecs) }) +
        (job.sizeBytes !== null ? `, ${fileSize(job.sizeBytes)}` : "");
    case "cancelled":
      return t("Interrotta");
    case "failed":
      return t("Non riuscita");
  }
}

function JobCard({ job, run }: { job: SpeechJob; run: (action: () => Promise<unknown>) => Promise<void> }) {
  const active = job.phase === "queued" || job.phase === "running";
  const percent = job.total > 0 ? Math.round((job.done / job.total) * 100) : 0;
  return (
    <div className={job.phase === "failed" ? "estimate bad" : "estimate"}>
      <div className="hub-progress-head">
        <span>
          <strong>{job.source === "api" ? t("Richiesta dell'API") : job.fileName}</strong>{" "}
          <span className="dim">· {jobLabel(job)}</span>
          <span className="dim">
            {" "}
            · {job.voiceName}
            {job.source !== "page" && ` · ${t(SOURCE_LABEL[job.source])}`}
          </span>
        </span>
        <span className="row">
          {active && (
            <button className="btn" onClick={() => run(() => api.cancelSpeechJob(job.id))}>
              {t("Interrompi")}
            </button>
          )}
          {job.phase === "done" && job.source !== "api" && (
            <button className="btn" onClick={() => run(() => api.revealSpeechFile(job.id))}>
              {t("Mostra nella cartella")}
            </button>
          )}
          {!active && (
            <button
              className="conversation-delete"
              aria-label={t("Togli dall'elenco")}
              title={t("Togli dall'elenco")}
              onClick={() => run(() => api.dismissSpeechJob(job.id))}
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
          aria-valuenow={percent}
        >
          <div className="meter-fill" style={{ width: `${percent}%` }} />
        </div>
      )}
    </div>
  );
}
