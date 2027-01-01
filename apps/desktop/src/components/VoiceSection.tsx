import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  onVoiceEvent,
  size,
  type PiperVoiceInfo,
  type UserVoiceModel,
  type VoiceRef,
  type VoiceSampleInfo,
  type VoiceSettings,
  type VoiceStatus,
} from "../api";
import { num, t, tc } from "../i18n";
import { shortcutFromEvent, shortcutLabel } from "../voice";

const AUDIO_SAMPLE_FILTER = [
  { name: "Audio", extensions: ["wav", "mp3", "m4a", "flac", "ogg", "oga", "aac", "mp4", "m4b"] },
];
const ONNX_FILTER = [{ name: "ONNX", extensions: ["onnx"] }];
const POCKET_NAME = "Pocket TTS (clonazione vocale)";
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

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
  const [sampling, setSampling] = useState(false);
  const [sampleLevel, setSampleLevel] = useState(0);
  const [sampleName, setSampleName] = useState("");
  const [sampleLang, setSampleLang] = useState("multi");
  const [addingModel, setAddingModel] = useState<{
    path: string;
    name: string;
    language: string;
    speakerId: number;
  } | null>(null);
  const [busyAction, setBusyAction] = useState(false);
  const timer = useRef<number | null>(null);

  const refresh = () => api.voiceStatus().then(setStatus).catch((e) => setError(String(e)));

  useEffect(() => {
    refresh();
    let stop: (() => void) | null = null;
    let gone = false;
    onVoiceEvent((event) => {
      if (event.type === "speaking") setSpeaking(event.key);
      if (event.type === "speakError") setError(event.message);
      if (event.type === "level") setSampleLevel(event.level);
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

  const pickCustomDictation = async () => {
    const picked = await open({ directory: true, title: t("Scegli la cartella del modello di dettatura") });
    if (typeof picked !== "string") return;
    setError(null);
    await api.setCustomDictationModel(picked).catch((e) => setError(String(e)));
    refresh();
  };

  const clearCustomDictation = async () => {
    setError(null);
    await api.setCustomDictationModel(null).catch((e) => setError(String(e)));
    refresh();
  };

  const pickCustomCloning = async () => {
    const picked = await open({ directory: true, title: t("Scegli la cartella del modello Pocket TTS") });
    if (typeof picked !== "string") return;
    setError(null);
    await api.setCustomCloningModel(picked).catch((e) => setError(String(e)));
    refresh();
  };

  const clearCustomCloning = async () => {
    setError(null);
    await api.setCustomCloningModel(null).catch((e) => setError(String(e)));
    refresh();
  };

  const removeCloningModel = async () => {
    if (!status.cloningModel) return;
    setError(null);
    await api.removePiperVoice(status.cloningModel.id).catch((e) => setError(String(e)));
    refresh();
  };

  const addSampleFromFile = async () => {
    const picked = await open({ title: t("Scegli il file audio della voce"), filters: AUDIO_SAMPLE_FILTER });
    if (typeof picked !== "string") return;
    setBusyAction(true);
    setError(null);
    try {
      await api.addVoiceSampleFromFile(picked, sampleName, sampleLang);
      setSampleName("");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyAction(false);
      refresh();
    }
  };

  const startSampleRecording = async () => {
    setError(null);
    try {
      await api.startVoiceSample();
      setSampling(true);
      setSampleLevel(0);
    } catch (e) {
      setError(String(e));
    }
  };

  const stopSampleRecording = async () => {
    setBusyAction(true);
    setError(null);
    try {
      await api.stopVoiceSample(sampleName, sampleLang);
      setSampleName("");
    } catch (e) {
      setError(String(e));
    } finally {
      setSampling(false);
      setSampleLevel(0);
      setBusyAction(false);
      refresh();
    }
  };

  const cancelSampleRecording = async () => {
    setSampling(false);
    setSampleLevel(0);
    await api.cancelVoiceSample().catch(() => {});
  };

  const samplingRef = useRef(false);
  samplingRef.current = sampling;
  useEffect(
    () => () => {
      if (samplingRef.current) api.cancelVoiceSample().catch(() => {});
    },
    [],
  );

  const removeSample = async (sample: VoiceSampleInfo) => {
    setError(null);
    await api.removeVoiceSample(sample.id).catch((e) => setError(String(e)));
    refresh();
  };

  const pickCustomVoiceFile = async () => {
    const picked = await open({ title: t("Scegli il modello vocale (.onnx)"), filters: ONNX_FILTER });
    if (typeof picked !== "string") return;
    setAddingModel({
      path: picked,
      name: fileName(picked).replace(/\.onnx$/i, ""),
      language: "auto",
      speakerId: 0,
    });
  };

  const pickCustomVoiceDir = async () => {
    const picked = await open({ directory: true, title: t("Scegli la cartella del modello vocale") });
    if (typeof picked !== "string") return;
    setAddingModel({
      path: picked,
      name: fileName(picked),
      language: "multi",
      speakerId: 0,
    });
  };

  const confirmAddCustomVoice = async () => {
    if (!addingModel) return;
    setBusyAction(true);
    setError(null);
    try {
      await api.addCustomVoiceModel(
        addingModel.path,
        addingModel.name,
        addingModel.language,
        addingModel.speakerId,
      );
      setAddingModel(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyAction(false);
      refresh();
    }
  };

  const removeCustomVoice = async (model: UserVoiceModel) => {
    setError(null);
    await api.removeCustomVoiceModel(model.id).catch((e) => setError(String(e)));
    refresh();
  };

  const previewRef = (voice: VoiceRef, lang: Lang) => {
    if (speaking === "anteprima") {
      api.stopReading().catch(() => {});
      return;
    }
    setError(null);
    api.previewVoice(voice, SAMPLES[lang]).catch((e) => setError(String(e)));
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

  const customVoices = status.customVoices ?? [];
  const voiceSamples = status.voiceSamples ?? [];
  const cloning = status.cloningModel;

  const preview = (lang: Lang) => {
    const chosen = lang === "it" ? settings.voiceIt : settings.voiceEn;
    const voice =
      chosen ??
      (() => {
        const system = status.systemVoices.find((v) => v.language.toLowerCase().startsWith(lang));
        if (system) return { engine: "windows", id: system.id } as VoiceRef;
        const piper = status.piperVoices.find((v) => v.language === lang && v.installed);
        if (piper) return { engine: "piper", id: piper.id } as VoiceRef;
        const custom = customVoices.find((v) => v.language === lang || v.language === "multi");
        if (custom) return { engine: "custom", id: custom.id } as VoiceRef;
        const sample = voiceSamples.find((v) => v.language === lang || v.language === "multi");
        return sample ? ({ engine: "sample", id: sample.id } as VoiceRef) : null;
      })();
    if (!voice) {
      setError(t("Non c'è una voce per questa lingua: scaricane una qui sotto."));
      return;
    }
    previewRef(voice, lang);
  };

  const voiceField = (lang: Lang) => {
    const key = lang === "it" ? "voiceIt" : "voiceEn";
    const system = status.systemVoices.filter((v) => v.language.toLowerCase().startsWith(lang));
    const others = status.systemVoices.filter((v) => !v.language.toLowerCase().startsWith(lang));
    const piper = status.piperVoices.filter((v) => v.language === lang && v.installed);
    const custom = customVoices.filter((v) => v.language === lang || v.language === "multi");
    const samples = voiceSamples.filter((v) => v.language === lang || v.language === "multi");
    const id = `voice-${lang}`;
    return (
      <div className="field">
        <label htmlFor={id}>{lang === "it" ? t("Voce per l'italiano") : t("Voce per l'inglese")}</label>
        <div className="row">
          <select id={id} value={encode(settings[key])} onChange={(e) => save({ [key]: decode(e.target.value) })}>
            <option value="">{t("Automatica (la prima voce disponibile in questa lingua)")}</option>
            {system.length > 0 && (
              <optgroup label={t("Voci di sistema")}>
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
            {custom.length > 0 && (
              <optgroup label={t("Modelli vocali caricati")}>
                {custom.map((v) => (
                  <option key={v.id} value={encode({ engine: "custom", id: v.id })}>
                    {v.name} ({v.kind})
                  </option>
                ))}
              </optgroup>
            )}
            {samples.length > 0 && (
              <optgroup label={t("Voci campionate")}>
                {samples.map((v) => (
                  <option key={v.id} value={encode({ engine: "sample", id: v.id })}>
                    {v.name}
                  </option>
                ))}
              </optgroup>
            )}
            {others.length > 0 && (
              <optgroup label={t("Altre voci di sistema")}>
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
          <option value="">{t("Quello predefinito del sistema")}</option>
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
          <option value="">{t("Quello predefinito del sistema")}</option>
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
              <button className="btn" onClick={pickCustomDictation}>
                {t("Carica cartella locale…")}
              </button>
            </div>
          </li>
        </ul>
      )}
      {dictation.customPath && (
        <p className="dim note">
          {t("Modello dettatura personalizzato:")} <span className="mono">{dictation.customPath}</span>{" "}
          <button className="btn-link" onClick={clearCustomDictation}>
            {t("Usa quello del catalogo")}
          </button>
        </p>
      )}

      <h3>{t("Voci campionate (clonazione vocale)")}</h3>
      <p className="dim note">
        {t(
          "Usa una tua voce o un campione audio di pochi secondi (caricato da file o registrato dal microfono) per chat, sintesi vocale e companion. Funziona sul processore con Pocket TTS (italiano, inglese e altre 4 lingue).",
        )}
      </p>
      {status.sherpaAvailable && cloning && (
        <>
          {(() => {
            const cloningState = downloadOf(cloning.id);
            return (
              <ul className="voice-list">
                <li className="voice-item">
                  <div>
                    <strong>{POCKET_NAME}</strong>{" "}
                    <span className="dim">
                      {size(cloning.sizeBytes)} · {cloning.license}
                      {cloning.installed && ` · ${t("pronto")}`}
                    </span>
                    {cloningState?.running && (
                      <span className="dim block">
                        {t("Scarico: {done} di {total}", {
                          done: size(cloningState.doneBytes),
                          total: size(cloningState.totalBytes),
                        })}
                      </span>
                    )}
                    {cloningState?.error && <span className="error block">{tc(cloningState.error)}</span>}
                  </div>
                  <div className="row">
                    {cloning.installed && !cloning.customPath ? (
                      <button className="btn" onClick={removeCloningModel}>
                        {t("Elimina")}
                      </button>
                    ) : cloningState?.error ? (
                      <button className="btn" onClick={() => api.dismissVoiceDownload(cloning.id).then(refresh)}>
                        {t("Chiudi")}
                      </button>
                    ) : !cloning.installed ? (
                      <button
                        className="btn"
                        disabled={downloading}
                        onClick={() =>
                          setConfirm({
                            id: cloning.id,
                            name: POCKET_NAME,
                            license: cloning.license,
                            licenseUrl: cloning.licenseUrl,
                            sizeBytes: cloning.sizeBytes,
                            commercial: true,
                            model: true,
                          })
                        }
                      >
                        {t("Scarica")}
                      </button>
                    ) : null}
                    <button className="btn" onClick={pickCustomCloning}>
                      {t("Carica cartella locale…")}
                    </button>
                  </div>
                </li>
              </ul>
            );
          })()}
          {cloning.customPath && (
            <p className="dim note">
              {t("Modello Pocket TTS personalizzato:")} <span className="mono">{cloning.customPath}</span>{" "}
              <button className="btn-link" onClick={clearCustomCloning}>
                {t("Usa quello del catalogo")}
              </button>
            </p>
          )}
        </>
      )}
      {voiceSamples.length > 0 && (
        <ul className="voice-list">
          {voiceSamples.map((s) => (
            <li key={s.id} className="voice-item">
              <div>
                <strong>{s.name}</strong>{" "}
                <span className="dim">
                  {s.language === "it"
                    ? t("italiano")
                    : s.language === "en"
                      ? t("inglese")
                      : t("multilingua")}{" "}
                  · {num(s.durationSecs, { maximumFractionDigits: 1 })} s · {size(s.sizeBytes)}
                </span>
              </div>
              <div className="row">
                <button className="btn" onClick={() => api.playVoiceSample(s.id).catch((e) => setError(String(e)))}>
                  {t("Ascolta campione")}
                </button>
                <button
                  className="btn"
                  disabled={!cloning?.installed}
                  onClick={() => previewRef({ engine: "sample", id: s.id }, s.language === "en" ? "en" : "it")}
                >
                  {speaking === "anteprima" ? t("Ferma") : t("Prova")}
                </button>
                <button className="btn-link" onClick={() => removeSample(s)}>
                  {t("Elimina")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      <div className="field">
        <div className="row">
          <input
            aria-label={t("Nome della voce campionata")}
            placeholder={t("Nome della voce (es. Mia voce)")}
            value={sampleName}
            maxLength={60}
            onChange={(e) => setSampleName(e.target.value)}
          />
          <select
            aria-label={t("Lingua della voce")}
            value={sampleLang}
            onChange={(e) => setSampleLang(e.target.value)}
          >
            <option value="multi">{t("Multilingua (IT / EN)")}</option>
            <option value="it">{t("Italiano")}</option>
            <option value="en">{t("Inglese")}</option>
          </select>
        </div>
        <div className="row">
          {!sampling ? (
            <>
              <button className="btn" disabled={busyAction} onClick={addSampleFromFile}>
                {t("Carica file audio…")}
              </button>
              <button className="btn" disabled={busyAction} onClick={startSampleRecording}>
                {t("Campiona dal microfono")}
              </button>
            </>
          ) : (
            <>
              <button className="btn primary" disabled={busyAction} onClick={stopSampleRecording}>
                {t("Ferma e salva campione")}
              </button>
              <button className="btn" disabled={busyAction} onClick={cancelSampleRecording}>
                {t("Annulla")}
              </button>
              <span className="dim">
                {t("Registrazione in corso (3–15 secondi consigliati)…")}{" "}
                {Math.round(Math.min(1, sampleLevel * 3) * 100)}%
              </span>
            </>
          )}
        </div>
      </div>

      <h3>{t("Modelli vocali caricati da te")}</h3>
      <p className="dim note">
        {t(
          "Aggiungi un tuo modello vocale: un file Piper (.onnx con il suo .onnx.json accanto, convertito automaticamente) oppure una cartella di modello TTS per sherpa-onnx (Piper/VITS, Kokoro o Matcha).",
        )}
      </p>
      {customVoices.length > 0 && (
        <ul className="voice-list">
          {customVoices.map((v) => (
            <li key={v.id} className="voice-item">
              <div>
                <strong>{v.name}</strong>{" "}
                <span className="dim">
                  {v.kind} ·{" "}
                  {v.language === "it"
                    ? t("italiano")
                    : v.language === "en"
                      ? t("inglese")
                      : t("multilingua")}{" "}
                  · {size(v.sizeBytes)}
                </span>
              </div>
              <div className="row">
                <button
                  className="btn"
                  disabled={!status.sherpaInstalled}
                  onClick={() => previewRef({ engine: "custom", id: v.id }, v.language === "en" ? "en" : "it")}
                >
                  {speaking === "anteprima" ? t("Ferma") : t("Prova")}
                </button>
                <button className="btn-link" onClick={() => removeCustomVoice(v)}>
                  {v.owned ? t("Elimina") : t("Togli")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {!addingModel ? (
        <div className="row">
          <button className="btn" disabled={busyAction} onClick={pickCustomVoiceFile}>
            {t("Carica modello (.onnx)…")}
          </button>
          <button className="btn" disabled={busyAction} onClick={pickCustomVoiceDir}>
            {t("Carica cartella modello…")}
          </button>
        </div>
      ) : (
        <div className="estimate">
          <span className="mono block">{addingModel.path}</span>
          <div className="field">
            <label htmlFor="custom-voice-name">{t("Nome")}</label>
            <input
              id="custom-voice-name"
              value={addingModel.name}
              onChange={(e) => setAddingModel({ ...addingModel, name: e.target.value })}
            />
          </div>
          <div className="row">
            <div className="field">
              <label htmlFor="custom-voice-lang">{t("Lingua")}</label>
              <select
                id="custom-voice-lang"
                value={addingModel.language}
                onChange={(e) => setAddingModel({ ...addingModel, language: e.target.value })}
              >
                <option value="auto">{t("Automatica (dal modello)")}</option>
                <option value="it">{t("Italiano")}</option>
                <option value="en">{t("Inglese")}</option>
                <option value="multi">{t("Multilingua")}</option>
              </select>
            </div>
            <div className="field">
              <label htmlFor="custom-voice-sid">{t("Voce / Speaker ID")}</label>
              <input
                id="custom-voice-sid"
                type="number"
                min={0}
                value={addingModel.speakerId}
                onChange={(e) =>
                  setAddingModel({ ...addingModel, speakerId: Math.max(0, Number(e.target.value) || 0) })
                }
              />
            </div>
          </div>
          <div className="row">
            <button
              className="btn primary"
              disabled={busyAction || addingModel.name.trim() === ""}
              onClick={confirmAddCustomVoice}
            >
              {busyAction ? t("Aggiunta…") : t("Aggiungi")}
            </button>
            <button className="btn-link" disabled={busyAction} onClick={() => setAddingModel(null)}>
              {t("Annulla")}
            </button>
          </div>
        </div>
      )}

      <h3>{t("Voci Piper")}</h3>
      {status.sherpaAvailable ? (
        <>
          <p className="dim note">
            {t(
              "Voci neurali locali: girano sul processore con sherpa-onnx {version} ({size}), che si scarica insieme alla prima voce. Ogni voce ha la sua licenza.",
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
