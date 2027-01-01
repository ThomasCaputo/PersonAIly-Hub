import { lazy, Suspense, useState } from "react";
import { InfoTip } from "../components/InfoTip";
import { t } from "../i18n";

const TranscriptionArea = lazy(() =>
  import("./TranscriptionArea").then((m) => ({ default: m.TranscriptionArea })),
);
const SpeechArea = lazy(() => import("./SpeechArea").then((m) => ({ default: m.SpeechArea })));

type AudioTab = "transcribe" | "speech";

/** Studio Audio & Voce: trascrizione locale e sintesi vocale in due viste parallele senza scroll di pagina. */
export function AudioArea({
  initialTab = "transcribe",
  onOpenAudioModels,
}: {
  initialTab?: AudioTab;
  onOpenAudioModels: () => void;
}) {
  const [tab, setTab] = useState<AudioTab>(initialTab);

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Audio & Voce")}</h1>
          <InfoTip
            text={t(
              "Trascrivi registrazioni con whisper.cpp o trasforma testi in audio MP3/WAV in locale. Motori, modelli Whisper/Parakeet, voci Piper e microfono si configurano in Modelli & Motori → Audio.",
            )}
          />
        </div>

        <div className="workspace-tabs" role="tablist">
          <button
            role="tab"
            aria-selected={tab === "transcribe"}
            className={tab === "transcribe" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("transcribe")}
          >
            {t("Trascrizione")}
          </button>
          <button
            role="tab"
            aria-selected={tab === "speech"}
            className={tab === "speech" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("speech")}
          >
            {t("Sintesi vocale")}
          </button>
        </div>

        <div className="workspace-actions">
          <button className="btn compact" onClick={onOpenAudioModels}>
            {t("Modelli e voci")} ↗
          </button>
        </div>
      </div>

      <Suspense fallback={<p className="dim pane-body">{t("Caricamento…")}</p>}>
        {tab === "transcribe" ? (
          <TranscriptionArea mode="studio" onOpenModels={onOpenAudioModels} />
        ) : (
          <SpeechArea embedded onOpenModels={onOpenAudioModels} />
        )}
      </Suspense>
    </div>
  );
}
