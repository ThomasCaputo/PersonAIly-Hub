import { useEffect, useRef, useState } from "react";
import {
  api,
  onVoiceEvent,
  size,
  type PiperVoiceInfo,
  type VoiceRef,
  type VoiceSettings,
  type VoiceStatus,
} from "../api";
import { num, t, tc } from "../i18n";
import { shortcutFromEvent, shortcutLabel } from "../voice";

/** Ogni quanto si rilegge lo stato mentre si scarica qualcosa. */
const POLL_MS = 1000;

const SAMPLES = {
  it: "Ciao! Questa è la voce che leggerà le risposte in italiano.",
  en: "Hello! This is the voice that will read replies in English.",
} as const;

type Lang = keyof typeof SAMPLES;

/** Ciò che si scarica dopo averne mostrato la licenza: una voce Piper o il modello della dettatura. */
type Licensed = {
  id: string;
  name: string;
  license: string;
  licenseUrl: string;
  sizeBytes: number;
  commercial: boolean;
  /** Il modello della dettatura invece di una voce. */
  model?: boolean;
};

const DICTATION_NAME = "Parakeet TDT 0.6B v3";

const encode = (voice: VoiceRef | null) => (voice ? `${voice.engine}:${voice.id}` : "");
const decode = (value: string): VoiceRef | null => {
  if (!value) return null;
  const at = value.indexOf(":");
  return { engine: value.slice(0, at) as VoiceRef["engine"], id: value.slice(at + 1) };
};

/**
 * Impostazioni → Voce (ADR 0032): la voce per lingua (di Windows o Piper),
 * le voci Piper da scaricare con la loro licenza, velocità, microfono e
 * altoparlante, invio e lettura automatici, scorciatoia.
 */
export function VoiceSection() {
  const [status, setStatus] = useState<VoiceStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // La voce di cui si sta mostrando la licenza prima di scaricarla.
  const [confirm, setConfirm] = useState<Licensed | null>(null);
  const [capturing, setCapturing] = useState(false);
  const [speaking, setSpeaking] = useState<string | null>(null);
  const timer = useRef<number | null>(null);

  const refresh = () => api.voiceStatus().then(setStatus).catch((e) => setError(String(e)));

  useEffect(() => {
    refresh();
    let stop: (() => void) | null = null;
    let gone = false;
    onVoiceEvent((event) => {
      if (event.type === "speaking") setSpeaking(event.key);
      if (event.type === "speakError") setError(event.message);
    }).then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, []);

  // Mentre si scarica, lo stato si rilegge da solo.
  const downloading = status?.downloads.some((d) => d.running) ?? false;
  useEffect(() => {
    if (!downloading) return;
    timer.current = window.setTimeout(refresh, POLL_MS);
    return () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
    };
  }, [status, downloading]);

  if (!status) {
    return (
      <section className="section">
        <h2>{t("Voce")}</h2>
        {error ? <p className="error">{tc(error)}</p> : <p className="dim">{t("Caricamento…")}</p>}
      </section>
    );
  }

  const settings = status.settings;
  const save = async (change: Partial<VoiceSettings>) => {
    const next = { ...settings, ...change };
    setStatus({ ...status, settings: next });
    setError(null);
    await api.setVoiceSettings(next).catch((e) => {
      setError(String(e));
      refresh();
    });
  };

  const download = async (voice: Licensed) => {
    setConfirm(null);
    setError(null);
    await api.startVoiceDownload(voice.id).catch((e) => setError(String(e)));
    // Il download parte nel nucleo: lo stato lo mostra subito.
    window.setTimeout(refresh, 200);
  };

  const removeDictationModel = async () => {
    setError(null);
    await api.removePiperVoice(status.dictationModel.id).catch((e) => setError(String(e)));
    refresh();
  };

  const remove = async (voice: PiperVoiceInfo) => {
    setError(null);
    try {
      await api.removePiperVoice(voice.id);
      // Una voce tolta non resta scelta.
      const key = voice.language === "it" ? "voiceIt" : "voiceEn";
      if (settings[key]?.engine === "piper" && settings[key]?.id === voice.id) await save({ [key]: null });
    } catch (e) {
      setError(String(e));
    }
    refresh();
  };

  const preview = (lang: Lang) => {
    const chosen = lang === "it" ? settings.voiceIt : settings.voiceEn;
    const voice =
      chosen ??
      (() => {
        const system = status.systemVoices.find((v) => v.language.toLowerCase().startsWith(lang));
        return system ? ({ engine: "windows", id: system.id } as VoiceRef) : null;
      })();
    if (!voice) {
      setError(t("Non c'è una voce per questa lingua: scaricane una qui sotto."));
      return;
    }
    if (speaking === "anteprima") {
      api.stopReading().catch(() => {});
      return;
    }
    setError(null);
    api.previewVoice(voice, SAMPLES[lang]).catch((e) => setError(String(e)));
  };

  const voiceField = (lang: Lang) => {
    const key = lang === "it" ? "voiceIt" : "voiceEn";
    const system = status.systemVoices.filter((v) => v.language.toLowerCase().startsWith(lang));
    const others = status.systemVoices.filter((v) => !v.language.toLowerCase().startsWith(lang));
    const piper = status.piperVoices.filter((v) => v.language === lang && v.installed);
    const id = `voice-${lang}`;
    return (
      <div className="field">
        <label htmlFor={id}>{lang === "it" ? t("Voce per l'italiano") : t("Voce per l'inglese")}</label>
        <div className="row">
          <select id={id} value={encode(settings[key])} onChange={(e) => save({ [key]: decode(e.target.value) })}>
            <option value="">{t("Automatica (la prima voce di Windows in questa lingua)")}</option>
            {system.length > 0 && (
              <optgroup label={t("Voci di Windows")}>
                {system.map((v) => (
                  <option key={v.id} value={encode({ engine: "windows", id: v.id })}>
                    {v.name}
                  </option>
                ))}
              </optgroup>
            )}
            {piper.length > 0 && (
              <optgroup label={t("Voci Piper scaricate")}>
                {piper.map((v) => (
                  <option key={v.id} value={encode({ engine: "piper", id: v.id })}>
                    {v.name}
                  </option>
                ))}
              </optgroup>
            )}
            {others.length > 0 && (
              <optgroup label={t("Altre voci di Windows")}>
                {others.map((v) => (
                  <option key={v.id} value={encode({ engine: "windows", id: v.id })}>
                    {v.name} ({v.language})
                  </option>
                ))}
              </optgroup>
            )}
          </select>
          <button className="btn" onClick={() => preview(lang)}>
            {speaking === "anteprima" ? t("Ferma") : t("Prova")}
          </button>
        </div>
      </div>
    );
  };

  const downloadOf = (id: string) => status.downloads.find((d) => d.id === id);
  const engine = downloadOf("sherpa-onnx");
  const dictation = status.dictationModel;
  const dictationState = downloadOf(dictation.id);

  return (
    <section className="section">
      <h2>{t("Voce")}</h2>
      <p className="dim note">
        {t(
          "Tieni premuto il microfono in chat (o la scorciatoia) e parla: il PC trascrive quello che dici e il testo arriva nella casella. L'audio non si conserva.",
        )}
      </p>

      {voiceField("it")}
      {voiceField("en")}

      <div className="field">
        <label htmlFor="voice-rate">{t("Velocità della lettura")}</label>
        <div className="row">
          <input
            id="voice-rate"
            type="range"
            min={0.5}
            max={2}
            step={0.1}
            value={settings.rate}
            onChange={(e) => setStatus({ ...status, settings: { ...settings, rate: Number(e.target.value) } })}
            onPointerUp={(e) => save({ rate: Number((e.target as HTMLInputElement).value) })}
            onKeyUp={(e) => save({ rate: Number((e.target as HTMLInputElement).value) })}
          />
          <span className="dim">{num(settings.rate, { minimumFractionDigits: 1, maximumFractionDigits: 1 })}×</span>
        </div>
      </div>

      <div className="field">
        <label htmlFor="voice-input">{t("Microfono")}</label>
        <select
          id="voice-input"
          value={settings.inputDevice ?? ""}
          onChange={(e) => save({ inputDevice: e.target.value || null })}
        >
          <option value="">{t("Quello predefinito di Windows")}</option>
          {status.inputs.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      </div>

      <div className="field">
        <label htmlFor="voice-output">{t("Altoparlante")}</label>
        <select
          id="voice-output"
          value={settings.outputDevice ?? ""}
          onChange={(e) => save({ outputDevice: e.target.value || null })}
        >
          <option value="">{t("Quello predefinito di Windows")}</option>
          {status.outputs.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      </div>

      <div className="field">
        <label htmlFor="voice-shortcut">{t("Scorciatoia da tenere premuta per parlare")}</label>
        <div className="row">
          <input
            id="voice-shortcut"
            readOnly
            value={
              capturing
                ? t("Premi il tasto o la combinazione…")
                : settings.shortcut
                  ? shortcutLabel(settings.shortcut, t("Spazio"))
                  : t("Nessuna")
            }
            onFocus={() => setCapturing(true)}
            onBlur={() => setCapturing(false)}
            onKeyDown={(e) => {
              if (!capturing) return;
              if (e.key === "Tab") return;
              e.preventDefault();
              if (e.key === "Escape") {
                setCapturing(false);
                e.currentTarget.blur();
                return;
              }
              const shortcut = shortcutFromEvent(e);
              if (!shortcut) return;
              setCapturing(false);
              e.currentTarget.blur();
              save({ shortcut });
            }}
          />
          <button className="btn" disabled={!settings.shortcut} onClick={() => save({ shortcut: "" })}>
            {t("Nessuna")}
          </button>
        </div>
      </div>

      <label className="check">
        <input type="checkbox" checked={settings.autoSend} onChange={(e) => save({ autoSend: e.target.checked })} />
        {t("Invia subito dopo aver parlato")}
      </label>
      <label className="check">
        <input type="checkbox" checked={settings.autoRead} onChange={(e) => save({ autoRead: e.target.checked })} />
        {t("Leggi da sola le risposte ai messaggi detti a voce")}
      </label>

      <h3>{t("Dettatura")}</h3>
      <p className="dim note">
        {t(
          "Parakeet in memoria trascrive quello che dici sul processore, senza aspettare i file che si stanno trascrivendo e senza passare dal disco. Riconosce da solo 25 lingue europee, italiano e inglese compresi.",
        )}
      </p>
      <div className="field">
        <label htmlFor="voice-dictation">{t("Modello della dettatura")}</label>
        <select
          id="voice-dictation"
          value={settings.dictation}
          onChange={(e) => save({ dictation: e.target.value as VoiceSettings["dictation"] })}
        >
          <option value="fast">{t("Parakeet in memoria (consigliato)")}</option>
          <option value="transcription">{t("Lo stesso degli audio allegati in chat (pagina Trascrizione)")}</option>
        </select>
        {settings.dictation === "fast" && !dictation.installed && (
          <span className="dim note">
            {t("Finché non lo scarichi, la dettatura usa il modello degli audio allegati in chat.")}
          </span>
        )}
      </div>
      {status.sherpaAvailable && (
        <ul className="voice-list">
          <li className="voice-item">
            <div>
              <strong>{DICTATION_NAME}</strong>{" "}
              <span className="dim">
                {size(dictation.sizeBytes)} · {dictation.license}
                {dictation.loaded && ` · ${t("in memoria")}`}
              </span>
              {dictationState?.running && (
                <span className="dim block">
                  {t("Scarico: {done} di {total}", {
                    done: size(dictationState.doneBytes),
                    total: size(dictationState.totalBytes),
                  })}
                </span>
              )}
              {dictationState?.error && <span className="error block">{tc(dictationState.error)}</span>}
            </div>
            <div className="row">
              {dictation.installed ? (
                <button className="btn" onClick={removeDictationModel}>
                  {t("Elimina")}
                </button>
              ) : dictationState?.error ? (
                <button className="btn" onClick={() => api.dismissVoiceDownload(dictation.id).then(refresh)}>
                  {t("Chiudi")}
                </button>
              ) : (
                <button
                  className="btn"
                  disabled={downloading}
                  onClick={() =>
                    setConfirm({
                      id: dictation.id,
                      name: DICTATION_NAME,
                      license: dictation.license,
                      licenseUrl: dictation.licenseUrl,
                      sizeBytes: dictation.sizeBytes,
                      commercial: true,
                      model: true,
                    })
                  }
                >
                  {t("Scarica")}
                </button>
              )}
            </div>
          </li>
        </ul>
      )}

      <h3>{t("Voci Piper")}</h3>
      {status.sherpaAvailable ? (
        <>
          <p className="dim note">
            {t(
              "Più naturali delle voci di Windows. Girano sul processore con sherpa-onnx {version} ({size}), che si scarica insieme alla prima voce. Ogni voce ha la sua licenza.",
              { version: status.sherpaVersion, size: size(status.sherpaBytes) },
            )}
            {status.sherpaInstalled && ` ${t("sherpa-onnx è installato.")}`}
          </p>
          {engine && (
            <p className={engine.error ? "error" : "dim"}>
              {engine.error
                ? tc(engine.error)
                : t("Scarico sherpa-onnx: {done} di {total}", {
                    done: size(engine.doneBytes),
                    total: size(engine.totalBytes),
                  })}
            </p>
          )}
          <ul className="voice-list">
            {status.piperVoices.map((v) => {
              const state = downloadOf(v.id);
              return (
                <li key={v.id} className="voice-item">
                  <div>
                    <strong>{v.name}</strong>{" "}
                    <span className="dim">
                      {v.language === "it" ? t("italiano") : t("inglese")} ·{" "}
                      {v.female ? t("femminile") : t("maschile")} · {size(v.sizeBytes)} · {v.license}
                      {!v.commercial && ` · ${t("solo uso non commerciale")}`}
                    </span>
                    {state?.running && (
                      <span className="dim block">
                        {t("Scarico: {done} di {total}", { done: size(state.doneBytes), total: size(state.totalBytes) })}
                      </span>
                    )}
                    {state?.error && <span className="error block">{tc(state.error)}</span>}
                  </div>
                  <div className="row">
                    {v.installed ? (
                      <button className="btn" onClick={() => remove(v)}>
                        {t("Elimina")}
                      </button>
                    ) : state?.error ? (
                      <button className="btn" onClick={() => api.dismissVoiceDownload(v.id).then(refresh)}>
                        {t("Chiudi")}
                      </button>
                    ) : (
                      <button className="btn" disabled={downloading} onClick={() => setConfirm(v)}>
                        {t("Scarica")}
                      </button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
          {confirm && (
            <div className="notice" role="dialog" aria-label={t("Licenza della voce {name}", { name: confirm.name })}>
              <p>
                {confirm.model
                  ? t("Il modello {name} è distribuito con la licenza {license}.", {
                      name: confirm.name,
                      license: confirm.license,
                    })
                  : t("La voce {name} è distribuita con la licenza {license}.", {
                      name: confirm.name,
                      license: confirm.license,
                    })}{" "}
                {!confirm.commercial && t("Non si può usare per scopi commerciali.")}
              </p>
              <div className="row">
                <button className="btn-link" onClick={() => api.openExternal(confirm.licenseUrl).catch(() => {})}>
                  {t("Leggi la licenza")}
                </button>
                <button className="btn" onClick={() => setConfirm(null)}>
                  {t("Annulla")}
                </button>
                <button className="btn primary" onClick={() => download(confirm)}>
                  {t("Accetta e scarica ({size})", { size: size(confirm.sizeBytes) })}
                </button>
              </div>
            </div>
          )}
        </>
      ) : (
        <p className="dim note">{t("Le voci Piper non sono ancora disponibili su questo sistema.")}</p>
      )}
      {error && <p className="error pre">{tc(error)}</p>}
    </section>
  );
}
