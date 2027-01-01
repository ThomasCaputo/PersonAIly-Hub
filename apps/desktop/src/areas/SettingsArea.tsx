import { useEffect, useState } from "react";
import { api, type Preferences, type SecuritySettings, type Theme, type ToolSettings } from "../api";
import { ApiSection } from "../components/ApiSection";
import { DataSection } from "../components/DataSection";
import { InfoTip } from "../components/InfoTip";
import { ToolsBar } from "../components/ToolsBar";
import { UpdateSection } from "../components/UpdateSection";
import { LANGUAGES, msg, t, tc, type Lang } from "../i18n";
import { useLanguage } from "../LanguageProvider";
import { applyTheme } from "../theme";

const THEMES: { id: Theme; label: string }[] = [
  { id: "system", label: msg("Come il sistema") },
  { id: "light", label: msg("Chiaro") },
  { id: "dark", label: msg("Scuro") },
];

/** Impostazioni di sistema: aspetto, finestra, sicurezza, strumenti predefiniti, API locale, dati e aggiornamenti. */
export function SettingsArea({ onOpenKnowledge }: { onOpenKnowledge?: () => void } = {}) {
  const { language, chooseLanguage } = useLanguage();
  const [folders, setFolders] = useState<string[]>([]);
  const [defaults, setDefaults] = useState<ToolSettings | null>(null);
  const [security, setSecurity] = useState<SecuritySettings | null>(null);
  const [preferences, setPreferences] = useState<Preferences | null>(null);
  const [tray, setTray] = useState(false);
  const [autostart, setAutostart] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.grantedFolders().then(setFolders).catch((e) => setError(String(e)));
    api.toolDefaults().then(setDefaults).catch((e) => setError(String(e)));
    api.securitySettings().then(setSecurity).catch((e) => setError(String(e)));
    api.preferences().then(setPreferences).catch((e) => setError(String(e)));
    api.runsInTray().then(setTray).catch(() => {});
    api.autostartEnabled().then(setAutostart).catch(() => setAutostart(false));
  }, []);

  const toggleAutostart = async (enabled: boolean) => {
    setError(null);
    setAutostart(enabled);
    try {
      await api.setAutostart(enabled);
    } catch (e) {
      setAutostart(!enabled);
      setError(String(e));
    }
  };

  const savePreferences = async (change: Partial<Preferences>) => {
    if (!preferences) return;
    const next = { ...preferences, ...change };
    setPreferences(next);
    if (change.theme) applyTheme(change.theme);
    await api.setPreferences(next).catch((e) => setError(String(e)));
  };

  const saveDefaults = async (next: ToolSettings) => {
    setDefaults(next);
    await api.setToolDefaults(next).catch((e) => setError(String(e)));
  };

  const saveSecurity = async (change: Partial<SecuritySettings>) => {
    if (!security) return;
    const next = { ...security, ...change };
    setSecurity(next);
    await api.setSecuritySettings(next).catch((e) => setError(String(e)));
  };

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Impostazioni")}</h1>
          <InfoTip
            text={t(
              "Preferenze generali dell'applicazione. Modelli, voci e motori sono in Modelli & Motori; memoria, documenti, cartelle, MCP, skill e plugin in Conoscenza e estensioni.",
            )}
          />
        </div>
      </div>

      <div className="workspace-body grid-settings">
        <section className="pane">
          <div className="pane-head">
            <h2>{t("Aspetto e lingua")}</h2>
          </div>
          <div className="pane-body">
            {preferences && (
              <div className="field">
                <label>{t("Tema")}</label>
                <div className="segmented">
                  {THEMES.map((theme) => (
                    <button
                      key={theme.id}
                      className={preferences.theme === theme.id ? "active" : ""}
                      aria-pressed={preferences.theme === theme.id}
                      onClick={() => savePreferences({ theme: theme.id })}
                    >
                      {t(theme.label)}
                    </button>
                  ))}
                </div>
              </div>
            )}
            <div className="field">
              <label htmlFor="language">
                {t("Lingua dell'interfaccia")}
                <InfoTip
                  text={t(
                    "I modelli rispondono nella lingua in cui scrivi; quando non si capisce (per esempio un messaggio fatto solo di codice), in quella scelta qui.",
                  )}
                />
              </label>
              <select id="language" value={language} onChange={(e) => chooseLanguage(e.target.value as Lang)}>
                {LANGUAGES.map((l) => (
                  <option key={l.id} value={l.id}>
                    {l.label}
                  </option>
                ))}
              </select>
            </div>
            {preferences && tray && (
              <label className="switch-row">
                <span className="switch-label">
                  {t("Resta attiva nell'area di notifica")}
                  <InfoTip
                    text={t(
                      "Chiudendo la finestra l'interfaccia si chiude e libera la sua memoria, ma il modello caricato, gli agenti al lavoro e l'estensione VS Code continuano. Riapri l'app con un clic sull'icona vicino all'orologio; per chiudere tutto scegli Esci dal suo menu.",
                    )}
                  />
                </span>
                <input
                  type="checkbox"
                  checked={preferences.keepRunning}
                  onChange={(e) => savePreferences({ keepRunning: e.target.checked })}
                />
              </label>
            )}
            {autostart !== null && (
              <label className="switch-row">
                <span className="switch-label">
                  {t("Avvia con il sistema (in area di notifica)")}
                  <InfoTip
                    text={t(
                      "All'avvio del PC l'app parte chiusa nell'area di notifica e mostra subito il companion sul desktop se è attivo.",
                    )}
                  />
                </span>
                <input type="checkbox" checked={autostart} onChange={(e) => toggleAutostart(e.target.checked)} />
              </label>
            )}
          </div>
        </section>

        <section className="pane">
          <div className="pane-head">
            <h2>
              {t("Sicurezza")}
              <InfoTip
                text={t(
                  "Protezioni accese di base. Chiedono qualche conferma in più: spegnile solo se sai a cosa rinunci.",
                )}
              />
            </h2>
          </div>
          <div className="pane-body">
            {security && (
              <>
                <label className="switch-row">
                  <span className="switch-label">
                    {t("Protezione dalla fuga di dati")}
                    <InfoTip
                      text={t(
                        "Quando un modello vede i tuoi file e può usare il web, aprire una pagina con un indirizzo che non viene da te né da una ricerca chiede conferma. Impedisce che un testo malevolo (una pagina, un documento) faccia spedire il contenuto dei tuoi file a un sito altrui.",
                      )}
                    />
                  </span>
                  <input
                    type="checkbox"
                    checked={security.exfiltrationGuard}
                    onChange={(e) => saveSecurity({ exfiltrationGuard: e.target.checked })}
                  />
                </label>
                <label className="switch-row">
                  <span className="switch-label">
                    {t("Conferma prima di aprire i collegamenti")}
                    <InfoTip
                      text={t(
                        "Un collegamento in una risposta mostra l'indirizzo vero prima di aprirsi nel browser: il testo del collegamento può dire tutt'altro.",
                      )}
                    />
                  </span>
                  <input
                    type="checkbox"
                    checked={security.confirmLinks}
                    onChange={(e) => saveSecurity({ confirmLinks: e.target.checked })}
                  />
                </label>
              </>
            )}
          </div>
        </section>

        <section className="pane">
          <div className="pane-head">
            <h2>
              {t("Strumenti delle nuove conversazioni")}
              <InfoTip text={t("Ogni conversazione può poi cambiarli dal pannello destro della chat.")} />
            </h2>
          </div>
          <div className="pane-body">
            {defaults && (
              <ToolsBar
                settings={defaults}
                folderCount={folders.length}
                disabled={false}
                onChange={saveDefaults}
                onOpenSettings={() => onOpenKnowledge?.()}
                layout="stacked"
              />
            )}
          </div>
        </section>

        <section className="pane">
          <div className="pane-body">
            <ApiSection />
          </div>
        </section>

        <section className="pane">
          <div className="pane-body">
            {preferences && <UpdateSection preferences={preferences} onPreferences={savePreferences} />}
          </div>
        </section>

        <section className="pane">
          <div className="pane-body">
            <DataSection />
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
