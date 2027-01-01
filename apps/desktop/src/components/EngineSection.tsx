import { useCallback, useEffect, useState } from "react";
import {
  api,
  size,
  type EngineStatus,
  type EngineUpdate,
  type EngineVariant,
  type InstallProgress,
  type Preferences,
} from "../api";
import { locale, msg, t, tc, tn } from "../i18n";
import { InfoTip } from "./InfoTip";

type ActiveInstall = {
  kind: EngineVariant | "update" | null;
  progress: InstallProgress | null;
  error: string | null;
  doneRev: number;
};

/**
 * Stato dell'installazione di llama.cpp condiviso a livello di modulo:
 * cambiando pagina mentre il download è in corso e tornando indietro,
 * l'avanzamento resta visibile senza mostrare errori falsi.
 */
let activeInstall: ActiveInstall = { kind: null, progress: null, error: null, doneRev: 0 };
const installListeners = new Set<() => void>();

function setActiveInstall(patch: Partial<ActiveInstall>) {
  activeInstall = { ...activeInstall, ...patch };
  installListeners.forEach((fn) => fn());
}

const VARIANT_LABEL: Record<EngineVariant, string> = {
  cuda: msg("per GPU NVIDIA (CUDA)"),
  vulkan: msg("per GPU AMD e Intel (Vulkan)"),
  cpu: msg("solo processore"),
};

/** Scelte proposte per lo scaricamento automatico, in minuti (0 = mai). */
const IDLE_CHOICES = [0, 5, 15, 30, 60, 120];

/**
 * llama.cpp, il motore che esegue i modelli locali: varianti installate,
 * quella in uso (LO-9), installazione delle altre e scaricamento automatico
 * del modello dopo un periodo di inattività (LO-8).
 */
export function EngineSection() {
  const [status, setStatus] = useState<EngineStatus | null>(null);
  const [choice, setChoice] = useState<EngineVariant | null>(null);
  const [installState, setInstallState] = useState<ActiveInstall>(activeInstall);
  const [preferences, setPreferences] = useState<Preferences | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Build più recente su GitHub (ADR 0038).
  const [update, setUpdate] = useState<EngineUpdate | null>(null);
  const [checking, setChecking] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);

  const installing = installState.kind;
  const progress = installState.progress;

  const refresh = useCallback(() => {
    api
      .engineStatus()
      .then((s) => {
        setStatus(s);
        setChoice((current) => current ?? s.selected ?? s.recommended);
      })
      .catch((e) => setError(String(e)));
  }, []);

  useEffect(() => {
    const sync = () => setInstallState({ ...activeInstall });
    installListeners.add(sync);
    sync();
    return () => {
      installListeners.delete(sync);
    };
  }, []);

  useEffect(() => {
    if (installState.doneRev > 0) refresh();
  }, [installState.doneRev, refresh]);

  const checkUpdate = useCallback(async (force: boolean) => {
    setChecking(true);
    setUpdateError(null);
    try {
      setUpdate(await api.checkEngineUpdate(force));
    } catch (e) {
      setUpdateError(String(e));
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    refresh();
    api
      .preferences()
      .then((p) => {
        setPreferences(p);
        // Da sola, la richiesta a GitHub parte solo se l'utente non ha spento
        // il controllo degli aggiornamenti (ADR 0020, 0038).
        if (p.checkUpdates) void checkUpdate(false);
      })
      .catch(() => {});
  }, [refresh, checkUpdate]);

  if (!status) return null;

  const installedVariants = new Set(status.engines.map((e) => e.variant));
  const active = status.engines.find((e) => e.dirName === status.installed) ?? null;
  const picked = choice ?? status.recommended;
  const pickedSize = status.variants.find((v) => v.variant === picked)?.downloadBytes ?? status.downloadBytes;

  const install = async (variant: EngineVariant) => {
    if (activeInstall.kind !== null) return;
    setError(null);
    setActiveInstall({
      kind: variant,
      progress: { phase: "download", doneBytes: 0, totalBytes: pickedSize },
      error: null,
    });
    try {
      await api.installEngine(variant, (p) => setActiveInstall({ progress: p }));
    } catch (e) {
      setActiveInstall({ error: String(e) });
    } finally {
      setActiveInstall({ kind: null, progress: null, doneRev: activeInstall.doneRev + 1 });
    }
  };

  const installUpdate = async () => {
    if (!update || activeInstall.kind !== null) return;
    setError(null);
    setActiveInstall({
      kind: "update",
      progress: { phase: "download", doneBytes: 0, totalBytes: update.downloadBytes },
      error: null,
    });
    try {
      await api.installEngineUpdate((p) => setActiveInstall({ progress: p }));
      await checkUpdate(false);
    } catch (e) {
      setActiveInstall({ error: String(e) });
    } finally {
      setActiveInstall({ kind: null, progress: null, doneRev: activeInstall.doneRev + 1 });
    }
  };

  const use = async (variant: EngineVariant) => {
    setError(null);
    await api.setEngineVariant(variant).catch((e) => setError(String(e)));
    refresh();
  };

  const remove = async (dirName: string) => {
    setError(null);
    await api.removeEngine(dirName).catch((e) => setError(String(e)));
    refresh();
  };

  const saveIdle = async (minutes: number) => {
    if (!preferences) return;
    const next = { ...preferences, idleUnloadMinutes: minutes };
    setPreferences(next);
    await api.setPreferences(next).catch((e) => setError(String(e)));
  };

  const saveMulti = async (patch: Partial<Preferences>) => {
    if (!preferences) return;
    const next = { ...preferences, ...patch };
    setPreferences(next);
    await api.setPreferences(next).catch((e) => setError(String(e)));
  };

  const percent = progress ? Math.round((progress.doneBytes / Math.max(1, progress.totalBytes)) * 100) : 0;

  return (
    <section className="section">
      <h2>{t("Motore")}</h2>

      {status.engines.length === 0 && !progress && (
        <div className="estimate bad">
          {tn("Per eseguire i modelli locali serve {engine}, che non è ancora installato.", {
            engine: <strong>llama.cpp</strong>,
          })}
        </div>
      )}

      {status.engines.length > 0 && (
        <div className="engine-list">
          {status.engines.map((engine) => {
            const inUse = engine.dirName === active?.dirName;
            return (
              <div key={engine.dirName} className="folder">
                <span>
                  <span className="mono">{engine.dirName}</span>
                  {engine.variant && <span className="dim"> · {t(VARIANT_LABEL[engine.variant])}</span>}
                  {inUse && <span className="badge">{t("In uso")}</span>}
                </span>
                <span className="row">
                  {!inUse && engine.variant && (
                    <button className="btn-link" onClick={() => use(engine.variant!)}>
                      {t("Usa questa")}
                    </button>
                  )}
                  <button className="btn-link" disabled={installing !== null} onClick={() => remove(engine.dirName)}>
                    {t("Elimina")}
                  </button>
                </span>
              </div>
            );
          })}
          <p className="dim note">{t("La variante scelta vale dal prossimo caricamento di un modello.")}</p>
        </div>
      )}

      {status.engines.length > 0 && !progress && (
        <div className="field">
          {update?.available && update.variant && (
            <div className="estimate">
              <div>
                {tn("È disponibile llama.cpp {latest} (in uso: {current}), pubblicata il {date}.", {
                  latest: <strong>{`${update.version} (${update.latest})`}</strong>,
                  current: update.current ?? "—",
                  date: update.publishedAt ? new Date(update.publishedAt).toLocaleDateString(locale()) : "—",
                })}
              </div>
              <div className="dim note">
                {t(
                  "È una versione più recente di quella provata con l'app: si installa accanto a quella di adesso, che resta. Se un modello non si carica più, elimina la build nuova per tornare indietro.",
                )}
              </div>
              <div className="row">
                <button className="btn primary" disabled={installing !== null} onClick={installUpdate}>
                  {t("Aggiorna ({size})", { size: size(update.downloadBytes) })}
                </button>
              </div>
            </div>
          )}
          <div className="row">
            <button className="btn" disabled={checking || installing !== null} onClick={() => checkUpdate(true)}>
              {checking ? t("Controllo in corso…") : t("Controlla aggiornamenti")}
            </button>
            {update && !update.available && !checking && (
              <span className="dim note">
                {t("llama.cpp è aggiornato (ultima versione stabile: {latest}).", {
                  latest: `${update.version} (${update.latest})`,
                })}
              </span>
            )}
          </div>
          {updateError && (
            <span className="dim note" role="status">
              {t("Controllo degli aggiornamenti di llama.cpp non riuscito: {error}", { error: tc(updateError) })}
            </span>
          )}
        </div>
      )}

      {!progress && (
        <div className="field">
          <label htmlFor="engine-variant">
            {status.engines.length === 0 ? t("Variante da installare") : t("Installa un'altra variante")}
          </label>
          <div className="row">
            <select id="engine-variant" value={picked} onChange={(e) => setChoice(e.target.value as EngineVariant)}>
              {status.variants.map((v) => (
                <option key={v.variant} value={v.variant}>
                  {t(VARIANT_LABEL[v.variant])}
                  {v.variant === status.recommended ? ` — ${t("consigliata per questo PC")}` : ""}
                  {installedVariants.has(v.variant) ? ` — ${t("installata")}` : ""}
                </option>
              ))}
            </select>
            <button
              className={status.engines.length === 0 ? "btn primary" : "btn"}
              disabled={installing !== null}
              onClick={() => install(picked)}
            >
              {installedVariants.has(picked) ? t("Reinstalla") : t("Scarica e installa")}
            </button>
          </div>
          <span className="dim note">
            {t("Versione {build} {variant} — download di {size} da github.com/ggml-org/llama.cpp", {
              build: status.build,
              variant: t(VARIANT_LABEL[picked]),
              size: size(pickedSize),
            })}
          </span>
        </div>
      )}

      {progress && (
        <div className="estimate">
          <div>
            {progress.phase === "download"
              ? t("Download di llama.cpp: {percent}% ({done} di {total})", {
                  percent,
                  done: size(progress.doneBytes),
                  total: size(progress.totalBytes),
                })
              : t("Estrazione dei file…")}
          </div>
          <div className="meter-track engine-progress">
            <div className="meter-fill" style={{ width: `${percent}%` }} />
          </div>
        </div>
      )}

      {preferences && (
        <div className="field-inline">
          <label htmlFor="idle-unload">
            {t("Scarica il modello dalla memoria")}
            <InfoTip
              text={t(
                "Libera VRAM e RAM quando il modello non serve, anche con la finestra chiusa. Lo ricarichi dalla scheda del modello.",
              )}
            />
          </label>
          <select
            id="idle-unload"
            value={preferences.idleUnloadMinutes}
            onChange={(e) => saveIdle(Number(e.target.value))}
          >
            {(IDLE_CHOICES.includes(preferences.idleUnloadMinutes)
              ? IDLE_CHOICES
              : [...IDLE_CHOICES, preferences.idleUnloadMinutes].sort((a, b) => a - b)
            ).map((minutes) => (
              <option key={minutes} value={minutes}>
                {minutes === 0 ? t("Mai da solo") : t("Dopo {n} minuti senza richieste", { n: minutes })}
              </option>
            ))}
          </select>
        </div>
      )}

      {preferences && (
        <div className="field">
          <label className="switch-row">
            <span className="switch-label">
              {t("Più modelli locali insieme")}
              <InfoTip
                text={t(
                  "«Carica» aggiunge il modello accanto a quelli già caricati, finché entra nella memoria di questo PC, tenendo un margine per il sistema. Spento, caricare un modello sostituisce quello di prima.",
                )}
              />
            </span>
            <input
              type="checkbox"
              checked={preferences.multiModel}
              onChange={(e) => saveMulti({ multiModel: e.target.checked })}
            />
          </label>
          {preferences.multiModel && (
            <div className="field-inline">
              <label htmlFor="max-local-models">
                {t("Al massimo")}
                <InfoTip text={t("Vuoto: decide la memoria. Utile per tenere libera la VRAM per altro.")} />
              </label>
              <input
                id="max-local-models"
                type="number"
                min={0}
                max={16}
                placeholder={t("nessun tetto")}
                value={preferences.maxLocalModels || ""}
                onChange={(e) => saveMulti({ maxLocalModels: Math.max(0, Math.min(16, Math.round(Number(e.target.value)) || 0)) })}
              />
            </div>
          )}
        </div>
      )}

      {(error ?? installState.error) && <p className="error pre" role="alert">{tc(error ?? installState.error ?? "")}</p>}
    </section>
  );
}
