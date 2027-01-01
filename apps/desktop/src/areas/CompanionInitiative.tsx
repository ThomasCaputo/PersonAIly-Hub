import { useCallback, useEffect, useState } from "react";
import {
  companionApi,
  quietNow,
  type CompanionSettings,
  type Frequency,
  type InitiativeSettings,
  type Reminder,
} from "../companion/api";
import { InfoTip } from "../components/InfoTip";
import { msg, t, tc } from "../i18n";

const FREQUENCIES: { value: Frequency; label: string }[] = [
  { value: "never", label: msg("Mai") },
  { value: "rarely", label: msg("Raramente") },
  { value: "normal", label: msg("Normale") },
  { value: "often", label: msg("Spesso") },
];

const SCREEN_EVERY: { value: number; label: string }[] = [
  { value: 0, label: msg("Mai") },
  { value: 10, label: msg("Ogni 10 minuti") },
  { value: 20, label: msg("Ogni 20 minuti") },
  { value: 30, label: msg("Ogni 30 minuti") },
  { value: 60, label: msg("Ogni ora") },
];

const BREAKS: { value: number; label: string }[] = [
  { value: 0, label: msg("Mai") },
  { value: 60, label: msg("Dopo un'ora di uso continuo") },
  { value: 90, label: msg("Dopo un'ora e mezza di uso continuo") },
  { value: 120, label: msg("Dopo due ore di uso continuo") },
];

/** "23:00" ↔ minuti dalla mezzanotte. */
const toClock = (minutes: number) =>
  `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
const fromClock = (text: string) => {
  const [h, m] = text.split(":").map(Number);
  return Number.isFinite(h) && Number.isFinite(m) ? h * 60 + m : null;
};

/**
 * L'iniziativa del companion (ADR 0033, fase 4): quanto spesso parla da solo,
 * quando tace, di che cosa parla, e i promemoria che gli hai chiesto.
 */
export function InitiativeSection({
  settings,
  onChange,
}: {
  settings: CompanionSettings;
  onChange: (patch: Partial<CompanionSettings>) => void;
}) {
  const initiative = settings.initiative;
  const [reminders, setReminders] = useState<Reminder[]>([]);
  const [error, setError] = useState<string | null>(null);
  const change = (patch: Partial<InitiativeSettings>) => onChange({ initiative: { ...initiative, ...patch } });

  const reload = useCallback(() => {
    companionApi
      .reminders()
      .then(setReminders)
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    reload();
    const timer = window.setInterval(reload, 30_000);
    return () => window.clearInterval(timer);
  }, [reload]);

  const quiet = quietNow(settings);
  const muted = settings.mutedUntil != null && settings.mutedUntil > Date.now() / 1000;
  const clock = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString([], { dateStyle: "short", timeStyle: "short" });

  return (
    <>
      <div className="field-inline">
        <label htmlFor="initiative-frequency">
          {t("Quanto spesso parla da solo")}
          <InfoTip
            text={t(
              "Il companion può parlare da solo: un saluto quando torni, i promemoria che gli chiedi, due parole ogni tanto. Non carica mai un modello da solo (se il suo modello locale non è caricato, aspetta), tace nelle ore di silenzio e con un programma a schermo intero; con un modello cloud ogni intervento conta nel limite di spesa. Sotto ogni intervento spontaneo trovi «Meno spesso» e «Non ora».",
            )}
          />
        </label>
        <select
          id="initiative-frequency"
          value={initiative.frequency}
          onChange={(e) => change({ frequency: e.target.value as Frequency })}
        >
          {FREQUENCIES.map((f) => (
            <option key={f.value} value={f.value}>
              {t(f.label)}
            </option>
          ))}
        </select>
      </div>
      {muted && (
        <p className="dim note">
          {t("Zitto fino alle {time} («Non ora»).", { time: clock(settings.mutedUntil ?? 0) })}
        </p>
      )}

      <div className="field-inline">
        <label htmlFor="initiative-limit">{t("Al massimo al giorno")}</label>
        <input
          id="initiative-limit"
          type="number"
          min={1}
          max={200}
          value={initiative.dailyLimit}
          onChange={(e) => {
            const n = Number(e.target.value);
            if (n >= 1 && n <= 200) change({ dailyLimit: n });
          }}
        />
      </div>

      <label className="switch-row">
        <span className="switch-label">{t("Ore di silenzio")}</span>
        <input
          type="checkbox"
          checked={initiative.quietHours}
          onChange={(e) => change({ quietHours: e.target.checked })}
        />
      </label>
      {initiative.quietHours && (
        <div className="row">
          <label htmlFor="quiet-start">{t("dalle")}</label>
          <input
            id="quiet-start"
            type="time"
            value={toClock(initiative.quietStart)}
            onChange={(e) => {
              const m = fromClock(e.target.value);
              if (m !== null) change({ quietStart: m });
            }}
          />
          <label htmlFor="quiet-end">{t("alle")}</label>
          <input
            id="quiet-end"
            type="time"
            value={toClock(initiative.quietEnd)}
            onChange={(e) => {
              const m = fromClock(e.target.value);
              if (m !== null) change({ quietEnd: m });
            }}
          />
        </div>
      )}

      <label className="switch-row">
        <span className="switch-label">
          {t("Non disturbare con un programma a schermo intero")}
          <InfoTip
            text={t(
              "Giochi, video, presentazioni e videochiamate, quando il sistema li segnala: tace, non guarda e non legge ad alta voce.",
            )}
          />
        </span>
        <input
          type="checkbox"
          checked={initiative.fullscreenSilence}
          onChange={(e) => change({ fullscreenSilence: e.target.checked })}
        />
      </label>

      <div className="row">
        {quiet ? (
          <>
            <span>
              {t("Non disturbare acceso fino alle {time}.", {
                time: new Date((settings.quietUntil ?? 0) * 1000).toLocaleTimeString([], {
                  hour: "2-digit",
                  minute: "2-digit",
                }),
              })}
            </span>
            <button className="btn compact" onClick={() => companionApi.setQuiet(null).catch((e) => setError(String(e)))}>
              {t("Spegni")}
            </button>
          </>
        ) : (
          <>
            <span className="dim">{t("Non disturbare adesso:")}</span>
            {[30, 60, 120].map((m) => (
              <button
                key={m}
                className="btn compact"
                onClick={() => companionApi.setQuiet(m).catch((e) => setError(String(e)))}
              >
                {m === 30 ? t("30 minuti") : m === 60 ? t("1 ora") : t("2 ore")}
              </button>
            ))}
          </>
        )}
      </div>

      <div className="inspector-block-title" style={{ marginTop: 6 }}>
        <span>{t("Di che cosa parla")}</span>
      </div>

      <label className="switch-row">
        <span className="switch-label">{t("Ti saluta quando torni al PC dopo una pausa lunga")}</span>
        <input type="checkbox" checked={initiative.greeting} onChange={(e) => change({ greeting: e.target.checked })} />
      </label>
      <label className="switch-row">
        <span className="switch-label">{t("Ti avvisa prima delle pianificazioni e ti dice quando un agente pianificato ha finito")}</span>
        <input type="checkbox" checked={initiative.schedules} onChange={(e) => change({ schedules: e.target.checked })} />
      </label>
      <label className="switch-row">
        <span className="switch-label">
          {t("Sa quale programma hai in primo piano")}
          <InfoTip
            text={t(
              "Solo il nome del programma (per esempio Code o firefox), non il titolo né lo schermo; mai quelli esclusi dalla vista.",
            )}
          />
        </span>
        <input type="checkbox" checked={initiative.appContext} onChange={(e) => change({ appContext: e.target.checked })} />
      </label>

      <div className="field-inline">
        <label htmlFor="initiative-breaks">{t("Ti propone una pausa")}</label>
        <select
          id="initiative-breaks"
          value={initiative.breakMinutes}
          onChange={(e) => change({ breakMinutes: Number(e.target.value) })}
        >
          {BREAKS.map((b) => (
            <option key={b.value} value={b.value}>
              {t(b.label)}
            </option>
          ))}
        </select>
      </div>

      <div className="field-inline">
        <label htmlFor="initiative-screen">
          {t("Commenta lo schermo")}
          <InfoTip
            text={t(
              "Spento di base. Guarda con le regole della vista dello schermo (pausa, programmi esclusi, solo modelli locali salvo permesso) e, se non ha niente da dire, non compare nulla.",
            )}
          />
        </label>
        <select
          id="initiative-screen"
          value={initiative.screenMinutes}
          disabled={!settings.screen.enabled}
          onChange={(e) => change({ screenMinutes: Number(e.target.value) })}
        >
          {SCREEN_EVERY.map((s) => (
            <option key={s.value} value={s.value}>
              {t(s.label)}
            </option>
          ))}
        </select>
      </div>

      <label className="switch-row">
        <span className="switch-label">
          {t("Si accorge quando sullo schermo cambia qualcosa e lo commenta, se è interessante")}
          <InfoTip
            text={t(
              "Ogni minuto dà un colpo d'occhio: una miniatura in grigi che resta nel PC e serve solo a capire se lo schermo è cambiato. Se è cambiato parecchio guarda davvero (con le stesse regole) e commenta solo se c'è qualcosa di interessante; tra un commento e l'altro passano almeno 12 minuti. Usa il modello che guarda lo schermo, quindi la scheda video lavora un po' di più.",
            )}
          />
        </span>
        <input
          type="checkbox"
          checked={initiative.screenNotice}
          disabled={!settings.screen.enabled}
          onChange={(e) => change({ screenNotice: e.target.checked })}
        />
      </label>

      <div className="inspector-block-title" style={{ marginTop: 6 }}>
        <span>{t("Promemoria")}</span>
      </div>

      <label className="switch-row">
        <span className="switch-label">
          {t("Prende promemoria («ricordami tra 20 minuti di…»)")}
          <InfoTip
            text={t(
              "All'ora giusta te lo dice lui; con il companion nascosto o in «non disturbare», arriva una notifica di sistema.",
            )}
          />
        </span>
        <input type="checkbox" checked={initiative.reminders} onChange={(e) => change({ reminders: e.target.checked })} />
      </label>
      {reminders.length === 0 ? (
        <p className="dim note" style={{ margin: 0 }}>{t("Nessun promemoria in attesa.")}</p>
      ) : (
        <ul className="memory-list">
          {reminders.map((r) => (
            <li key={r.id}>
              <span className="memory-text">
                <strong>{clock(r.dueAt)}</strong> {r.text}
              </span>
              <button
                className="btn-link"
                onClick={() =>
                  companionApi
                    .deleteReminder(r.id)
                    .then(reload)
                    .catch((e) => setError(String(e)))
                }
              >
                {t("Cancella")}
              </button>
            </li>
          ))}
        </ul>
      )}
      {error && (
        <p className="error pre" role="alert">
          {tc(error)}
        </p>
      )}
    </>
  );
}
