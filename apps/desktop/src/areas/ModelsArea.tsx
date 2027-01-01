import { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  gb,
  type KvCacheType,
  type LoadCheck,
  type LoadParams,
  type ModelInfo,
  type Placement,
  type Preset,
  type ProviderInfo,
  type RuntimeStatus,
  type SupportFile,
} from "../api";

import { EngineSection } from "../components/EngineSection";
import { HubSection } from "../components/HubSection";
import { InfoTip } from "../components/InfoTip";
import { ProvidersSection } from "../components/ProvidersSection";
import { msg, num, t, tc, tn } from "../i18n";

const FallbackSection = lazy(() => import("../components/FallbackSection").then((m) => ({ default: m.FallbackSection })));
const SpendSection = lazy(() => import("../components/SpendSection").then((m) => ({ default: m.SpendSection })));
const VoiceSection = lazy(() => import("../components/VoiceSection").then((m) => ({ default: m.VoiceSection })));
const TranscriptionArea = lazy(() =>
  import("./TranscriptionArea").then((m) => ({ default: m.TranscriptionArea })),
);
const MediaArea = lazy(() => import("./MediaArea").then((m) => ({ default: m.MediaArea })));

export type ModelsTab = "llm" | "audio" | "media";

type Props = {
  status: RuntimeStatus | null;
  onStatusChange: () => void;
  providers: ProviderInfo[];
  onProvidersChange: () => void;
  initialTab?: ModelsTab;
  tabNonce?: number;
};

export function ModelsArea({
  status,
  onStatusChange,
  providers,
  onProvidersChange,
  initialTab = "llm",
  tabNonce = 0,
}: Props) {
  const [tab, setTab] = useState<ModelsTab>(initialTab);
  const [llmView, setLlmView] = useState<"local" | "cloud" | "engine">("local");
  const [rightPanel, setRightPanel] = useState<"inspector" | "hub">("inspector");
  const [folders, setFolders] = useState<string[]>([]);
  const [models, setModels] = useState<ModelInfo[] | null>(null);
  // File di supporto che non vanno con nessun modello (ADR 0037).
  const [orphans, setOrphans] = useState<SupportFile[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setTab(initialTab);
  }, [initialTab, tabNonce]);

  const rescan = useCallback(() => {
    setModels(null);
    api.listModels().then(setModels).catch((e) => setError(String(e)));
    api
      .orphanSupportFiles()
      .then((files) => setOrphans(files ?? []))
      .catch(() => setOrphans([]));
  }, []);

  useEffect(() => {
    if (tab !== "llm") return;
    api.modelFolders().then(setFolders).catch((e) => setError(String(e)));
    rescan();
  }, [rescan, tab]);

  const saveFolders = async (next: string[]) => {
    setFolders(next);
    await api.setModelFolders(next);
    rescan();
  };

  const addFolder = async () => {
    const picked = await open({ directory: true, title: t("Scegli una cartella di modelli") });
    if (typeof picked === "string" && !folders.includes(picked)) {
      await saveFolders([...folders, picked]);
    }
  };

  const loadedPaths = (status?.models ?? []).map((m) => m.modelPath);
  const selectedModel = models?.find((m) => m.path === selected) ?? null;

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Modelli e motori")}</h1>
          <InfoTip
            text={t(
              "Centro unico per gestire motori locali (llama.cpp, whisper.cpp, stable-diffusion.cpp), download, voci Piper, provider cloud, modelli di riserva e spesa.",
            )}
          />
        </div>

        <div className="workspace-tabs" role="tablist">
          <button
            role="tab"
            aria-selected={tab === "llm"}
            className={tab === "llm" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("llm")}
          >
            {t("LLM")}
          </button>
          <button
            role="tab"
            aria-selected={tab === "audio"}
            className={tab === "audio" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("audio")}
          >
            {t("Audio e voci")}
          </button>
          <button
            role="tab"
            aria-selected={tab === "media"}
            className={tab === "media" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("media")}
          >
            {t("Immagini e video")}
          </button>
        </div>

        {tab === "llm" && (
          <div className="workspace-tabs" role="tablist">
            <button
              role="tab"
              aria-selected={llmView === "local"}
              className={llmView === "local" ? "workspace-tab active" : "workspace-tab"}
              onClick={() => setLlmView("local")}
            >
              {t("Locali e HF")}
            </button>
            <button
              role="tab"
              aria-selected={llmView === "cloud"}
              className={llmView === "cloud" ? "workspace-tab active" : "workspace-tab"}
              onClick={() => setLlmView("cloud")}
            >
              {t("Cloud, riserva e spesa")}
            </button>
            <button
              role="tab"
              aria-selected={llmView === "engine"}
              className={llmView === "engine" ? "workspace-tab active" : "workspace-tab"}
              onClick={() => setLlmView("engine")}
            >
              {t("Motore")}
            </button>
          </div>
        )}
      </div>

      {tab === "llm" && llmView === "local" && (
        <div className="workspace-body cols-2-wide">
          <section className="pane">
            <div className="pane-head">
              <h2>
                {t("Modelli locali")}
                <InfoTip text={t("Aggiungi una cartella che contiene file .gguf per iniziare.")} />
              </h2>
              <div className="row">
                <button className="btn compact" onClick={rescan}>
                  {t("Aggiorna")}
                </button>
                <button className="btn compact" onClick={addFolder}>
                  {t("Aggiungi cartella")}
                </button>
              </div>
            </div>
            <div className="pane-body">
              {status && status.models.length > 0 && <LoadedModels status={status} onStatusChange={onStatusChange} />}

              {folders.length > 0 && (
                <details className="advanced">
                  <summary>{t("Cartelle ({n})", { n: folders.length })}</summary>
                  {folders.map((folder) => (
                    <div key={folder} className="folder">
                      <span className="mono">{folder}</span>
                      <button className="btn-link" onClick={() => saveFolders(folders.filter((f) => f !== folder))}>
                        {t("Rimuovi")}
                      </button>
                    </div>
                  ))}
                </details>
              )}
              {folders.length === 0 && (
                <p className="dim">{t("Aggiungi una cartella che contiene file .gguf per iniziare.")}</p>
              )}

              {error && <p className="error" role="alert">{tc(error)}</p>}
              {models === null && <p className="dim">{t("Ricerca dei modelli…")}</p>}
              {models?.length === 0 && folders.length > 0 && (
                <p className="dim">{t("Nessun file .gguf trovato nelle cartelle indicate.")}</p>
              )}

              {models?.map((model) => (
                <ModelListRow
                  key={model.path}
                  model={model}
                  open={selected === model.path}
                  isLoaded={loadedPaths.includes(model.path)}
                  onToggle={() => {
                    const next = selected === model.path ? null : model.path;
                    setSelected(next);
                    if (next) setRightPanel("inspector");
                  }}
                />
              ))}

              {orphans.length > 0 && (
                <details className="advanced">
                  <summary>{t("File di supporto senza modello ({n})", { n: orphans.length })}</summary>
                  <p className="dim note">
                    {t(
                      "Questi file aiutano un modello (immagini, previsione di più token, LoRA) ma nella loro cartella non c'è un modello con cui vanno. Non si possono usare da soli: se non ti servono, puoi cancellarli.",
                    )}
                  </p>
                  {orphans.map((file) => (
                    <div key={file.path} className="folder">
                      <span>
                        <span className="mono">{file.path}</span>
                        <span className="dim">
                          {" · "}
                          {t(SUPPORT_LABEL[file.kind])} · {gb(file.sizeBytes)} GB
                        </span>
                      </span>
                    </div>
                  ))}
                </details>
              )}
            </div>
          </section>

          <section className="pane">
            <div className="pane-head">
              <h2>
                {rightPanel === "hub"
                  ? t("Scarica da Hugging Face")
                  : selectedModel
                    ? selectedModel.name
                    : t("Configurazione e download")}
              </h2>
              <div className="workspace-tabs" role="tablist">
                <button
                  role="tab"
                  aria-selected={rightPanel === "inspector"}
                  className={rightPanel === "inspector" ? "workspace-tab active" : "workspace-tab"}
                  onClick={() => setRightPanel("inspector")}
                >
                  {t("Parametri")}
                </button>
                <button
                  role="tab"
                  aria-selected={rightPanel === "hub"}
                  className={rightPanel === "hub" ? "workspace-tab active" : "workspace-tab"}
                  onClick={() => setRightPanel("hub")}
                >
                  {t("Hugging Face")}
                </button>
              </div>
            </div>
            <div className="pane-body">
              {rightPanel === "hub" ? (
                <HubSection folders={folders} status={status} onDownloaded={rescan} />
              ) : selectedModel ? (
                <ModelInspector
                  key={selectedModel.path}
                  model={selectedModel}
                  isLoaded={loadedPaths.includes(selectedModel.path)}
                  othersLoaded={loadedPaths.some((p) => p !== selectedModel.path)}
                  multiModel={status?.multiModel ?? false}
                  busy={status?.loading ?? false}
                  onStatusChange={onStatusChange}
                  allModels={models ?? []}
                />
              ) : (
                <div className="empty">
                  <p className="dim">{t("Seleziona un modello a sinistra per configurarlo e caricarlo, oppure passa a Hugging Face per scaricarne uno nuovo.")}</p>
                  <button className="btn" onClick={() => setRightPanel("hub")}>
                    {t("Cerca su Hugging Face")}
                  </button>
                </div>
              )}
            </div>
          </section>
        </div>
      )}

      {tab === "llm" && llmView === "cloud" && (
        <Suspense fallback={<p className="dim pane-body">{t("Caricamento…")}</p>}>
          <div className="workspace-body cols-3">
            <section className="pane">
              <div className="pane-body">
                <ProvidersSection providers={providers} onChange={onProvidersChange} />
              </div>
            </section>
            <section className="pane">
              <div className="pane-body">
                <FallbackSection />
              </div>
            </section>
            <section className="pane">
              <div className="pane-body">
                <SpendSection />
              </div>
            </section>
          </div>
        </Suspense>
      )}

      {tab === "llm" && llmView === "engine" && (
        <div className="workspace-body cols-2 compact-panes">
          <section className="pane">
            <div className="pane-body">
              <EngineSection />
            </div>
          </section>
          {status && status.models.length > 0 && (
            <section className="pane">
              <div className="pane-body">
                <LoadedModels status={status} onStatusChange={onStatusChange} />
              </div>
            </section>
          )}
        </div>
      )}

      {tab === "audio" && (
        <Suspense fallback={<p className="dim pane-body">{t("Caricamento…")}</p>}>
          <div className="workspace-body cols-2">
            <section className="pane">
              <div className="pane-head">
                <h2>{t("Trascrizione (whisper.cpp)")}</h2>
              </div>
              <div className="pane-body">
                <TranscriptionArea mode="models" />
              </div>
            </section>
            <section className="pane">
              <div className="pane-head">
                <h2>{t("Voce, sintesi e microfono")}</h2>
              </div>
              <div className="pane-body">
                <VoiceSection />
              </div>
            </section>
          </div>
        </Suspense>
      )}

      {tab === "media" && (
        <Suspense fallback={<p className="dim pane-body">{t("Caricamento…")}</p>}>
          <MediaArea mode="models" />
        </Suspense>
      )}
    </div>
  );
}

const SUPPORT_LABEL: Record<SupportFile["kind"], string> = {
  vision: msg("componente visivo"),
  mtp: msg("previsione di più token (MTP)"),
  lora: msg("adattatore LoRA"),
};

/** Il nome di un file, senza cartella. */
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

function modelDetails(model: ModelInfo): string {
  return [
    model.sizeLabel,
    model.quantization,
    `${gb(model.sizeBytes)} GB`,
    model.architecture,
    model.parts > 1 && t("diviso in {n} file", { n: model.parts }),
    model.mmproj && t("legge le immagini"),
    model.mtp && t("MTP"),
    (model.loras?.length ?? 0) > 0 && t("{n} LoRA", { n: model.loras?.length ?? 0 }),
  ]
    .filter(Boolean)
    .join(" · ");
}

function ModelListRow({
  model,
  open,
  isLoaded,
  onToggle,
}: {
  model: ModelInfo;
  open: boolean;
  isLoaded: boolean;
  onToggle: () => void;
}) {
  const details = modelDetails(model);
  return (
    <div className={isLoaded || open ? "card loaded" : "card"}>
      <button className="card-head" aria-expanded={open} onClick={onToggle}>
        <div className="card-lead">
          <span className="card-icon" aria-hidden="true">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor">
              <path d="M15 9H9v6h6V9zm-2 4h-2v-2h2v2zm8-2V9h-2V7c0-1.1-.9-2-2-2h-2V3h-2v2h-2V3H9v2H7c-1.1 0-2 .9-2 2v2H3v2h2v2H3v2h2v2c0 1.1.9 2 2 2h2v2h2v-2h2v2h2v-2h2c1.1 0 2-.9 2-2v-2h2v-2h-2v-2h2zm-4 6H7V7h10v10z" />
            </svg>
          </span>
          <div>
            <div className="card-title">
              {model.name}
              {isLoaded && <span className="badge">{t("Caricato")}</span>}
            </div>
            <div className="dim">{model.error ? t("Non leggibile: {error}", { error: tc(model.error) }) : details}</div>
          </div>
        </div>
        <span className="dim" aria-hidden="true">
          {open ? "▾" : "▸"}
        </span>
      </button>
    </div>
  );
}

type InspectorProps = {
  model: ModelInfo;
  isLoaded: boolean;
  /** Ci sono altri modelli caricati (con "Più modelli insieme" acceso, restano). */
  othersLoaded: boolean;
  multiModel: boolean;
  busy: boolean;
  onStatusChange: () => void;
  /** Tutti i modelli, per dare un nome ai modelli bozza. */
  allModels: ModelInfo[];
};

function ModelInspector({
  model,
  isLoaded,
  othersLoaded,
  multiModel,
  busy,
  onStatusChange,
  allModels,
}: InspectorProps) {
  const [preset, setPreset] = useState<Preset | null>(null);
  const [check, setCheck] = useState<LoadCheck | null>(null);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let current = true;
    api
      .getPreset(model.path)
      .then((p) => current && setPreset(p))
      .catch((e) => current && setError(String(e)));
    return () => {
      current = false;
    };
  }, [model.path]);

  // Ricalcola la stima a ogni modifica dei parametri di caricamento.
  const load = preset?.load;
  useEffect(() => {
    if (!load) return;
    let current = true;
    api.checkLoad(model.path, load).then((c) => current && setCheck(c)).catch(() => {});
    return () => {
      current = false;
    };
  }, [load, model.path, isLoaded]);

  const setLoad = (patch: Partial<LoadParams>) => {
    if (preset) setPreset({ ...preset, load: { ...preset.load, ...patch } });
  };

  const doLoad = async (force: boolean, replace = false) => {
    if (!preset) return;
    setWorking(true);
    setError(null);
    try {
      await api.savePreset(model.path, preset);
      onStatusChange();
      await api.loadModel(model.path, preset.load, force, replace);
    } catch (e) {
      setError(String(e));
    } finally {
      setWorking(false);
      onStatusChange();
    }
  };

  const doUnload = async () => {
    setWorking(true);
    await api.unloadModel(model.path).catch((e) => setError(String(e)));
    setWorking(false);
    onStatusChange();
  };

  // Con YaRN acceso il contesto arriva al doppio del nativo (ADR 0030).
  const native = model.contextLength;
  const canExtend = model.contextExtension === "available" && native != null && model.extendedContextLength != null;
  const extended = canExtend && preset?.load.extendContext === true;
  const maxContext = extended ? (model.extendedContextLength ?? native) : (native ?? 131072);
  const yarnFactor = extended && preset && native ? preset.load.contextLength / native : null;
  const layers = model.blockCount && model.blockCount > 1 ? model.blockCount : null;

  if (!preset) {
    return error ? <p className="error pre" role="alert">{tc(error)}</p> : <p className="dim">{t("Caricamento…")}</p>;
  }

  return (
    <div className="model-inspector">
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 8 }}>
        <span className="dim">{modelDetails(model)}</span>
        <InfoTip text={t("Parametri di caricamento: per cambiarli il modello va ricaricato.")} />
      </div>

      <div className="field">
        <label>{t("Collocazione")}</label>
        <div className="segmented">
          {(["vram", "ram", "hybrid"] as const).map((p) => (
            <button
              key={p}
              className={preset.load.placement === p ? "active" : ""}
              disabled={p === "hybrid" && !layers}
              title={p === "hybrid" && !layers ? t("Il file non dice quanti layer ha il modello.") : undefined}
              onClick={() =>
                setLoad(
                      p === "hybrid"
                        ? { placement: p, gpuLayers: preset.load.gpuLayers ?? Math.max(1, Math.floor((layers ?? 2) / 2)) }
                        : { placement: p },
                    )
                  }
                >
                  {p === "vram" ? t("Solo VRAM") : p === "ram" ? t("Solo RAM") : t("Ibrida (avanzata)")}
                </button>
              ))}
            </div>
          </div>

          {preset.load.placement === "hybrid" && layers && (
            <div className="field">
              <label htmlFor={`layers-${model.path}`}>
                {t("Layer sulla GPU: {n} di {total}", { n: preset.load.gpuLayers ?? 0, total: layers })}
              </label>
              <input
                id={`layers-${model.path}`}
                type="range"
                min={1}
                max={layers - 1}
                value={preset.load.gpuLayers ?? 1}
                onChange={(e) => setLoad({ gpuLayers: clamp(Number(e.target.value), 1, layers - 1) })}
              />
              <p className="dim note">
                {t(
                  "Per i modelli che non entrano nella VRAM: una parte dei layer sulla GPU, il resto in RAM. È molto più lento della sola VRAM, perché a ogni token lavora anche il processore. Più layer sulla GPU, più è veloce.",
                )}
              </p>
            </div>
          )}

          <div className="field">
            <label htmlFor={`ctx-${model.path}`}>{t("Contesto (token)")}</label>
            <div className="row">
              <input
                id={`ctx-${model.path}`}
                type="number"
                min={512}
                max={maxContext}
                step={1024}
                value={preset.load.contextLength}
                onChange={(e) => setLoad({ contextLength: clamp(Number(e.target.value), 512, maxContext) })}
              />
              {model.contextLength && (
                <span className="dim">
                  {extended
                    ? t("nativo: {n}, con YaRN fino a {max}", { n: model.contextLength, max: maxContext })
                    : t("massimo del modello: {n}", { n: model.contextLength })}
                </span>
              )}
            </div>
            {model.contextExtension === "builtIn" && (
              <p className="dim note">
                {t(
                  "Il file ha già un'estensione del contesto (RoPE scalato da chi ha preparato il modello): il massimo indicato la comprende.",
                )}
              </p>
            )}
          </div>

          {canExtend && native != null && (
            <label className="check">
              <input
                type="checkbox"
                checked={extended}
                onChange={(e) =>
                  setLoad(
                    e.target.checked
                      ? { extendContext: true }
                      : { extendContext: false, contextLength: Math.min(preset.load.contextLength, native) },
                  )
                }
              />
              <span>
                <strong>{t("Estendi il contesto con YaRN")}</strong>
                <span className="dim note block">
                  {t(
                    "Permette un contesto oltre i {n} token con cui il modello è stato addestrato, fino a {max}. YaRN allunga le posizioni lontane senza toccare quelle vicine: fino a circa il doppio il modello regge bene, ma ricorda meno bene i dettagli lontani. Più contesto vuol dire anche più memoria per la cache KV.",
                    { n: native, max: model.extendedContextLength ?? native * 2 },
                  )}
                </span>
                {yarnFactor !== null && yarnFactor > 1 && (
                  <span className="dim note block">
                    {t("Con {n} token: YaRN ×{factor}.", {
                      n: preset.load.contextLength,
                      factor: num(yarnFactor, { maximumFractionDigits: 2 }),
                    })}
                  </span>
                )}
              </span>
            </label>
          )}

          <div className="field">
            <label htmlFor={`kv-${model.path}`}>{t("Cache KV")}</label>
            <select
              id={`kv-${model.path}`}
              value={preset.load.kvCacheType}
              onChange={(e) => setLoad({ kvCacheType: e.target.value as KvCacheType })}
            >
              <option value="q8_0">{t("q8_0 — consigliata")}</option>
              <option value="f16">{t("f16 — massima fedeltà, il doppio della memoria")}</option>
              <option value="q4_0">{t("q4_0 — minima memoria, qualità inferiore")}</option>
            </select>
          </div>

          {model.mmproj && (
            <label className="check">
              <input
                type="checkbox"
                checked={preset.load.vision}
                onChange={(e) => setLoad({ vision: e.target.checked })}
              />
              <span>
                <strong>{t("Lettura delle immagini")}</strong>
                <span className="dim note block">
                  {tn("Carica anche il componente visivo {file} ({size} GB in più).", {
                    file: <span className="mono">{model.mmproj.split(/[\\/]/).pop()}</span>,
                    size: gb(model.mmprojBytes ?? 0),
                  })}
                </span>
              </span>
            </label>
          )}

          {(model.mtp || (model.draftCandidates?.length ?? 0) > 0 || (model.loras?.length ?? 0) > 0) && (
            <Additions model={model} load={preset.load} setLoad={setLoad} allModels={allModels} />
          )}

          {model.thinking !== "none" && (
            <label className="check">
              <input
                type="checkbox"
                checked={preset.load.thinking}
                onChange={(e) => setLoad({ thinking: e.target.checked })}
              />
              <span>
                <strong>{t("Ragionamento (thinking)")}</strong>
                <span className="dim note block">
                  {model.thinking === "effort"
                    ? t("Il modello ragiona prima di rispondere e non sa farne a meno: spento, ragiona il meno possibile.")
                    : t("Il modello ragiona prima di rispondere: risposte più accurate, ma più lente. Spento, risponde subito.")}
                </span>
              </span>
            </label>
          )}

          <details className="advanced">
            <summary>{t("Avanzate")}</summary>
            <div className="field">
              <label htmlFor={`threads-${model.path}`}>{t("Thread del processore")}</label>
              <input
                id={`threads-${model.path}`}
                type="number"
                min={1}
                max={256}
                placeholder={t("Automatico")}
                value={preset.load.threads ?? ""}
                onChange={(e) => setLoad({ threads: optionalInt(e.target.value, 1, 256) })}
              />
            </div>
            <div className="field">
              <label htmlFor={`batch-${model.path}`}>{t("Dimensione del batch (token)")}</label>
              <input
                id={`batch-${model.path}`}
                type="number"
                min={32}
                max={8192}
                placeholder={t("Predefinita (2048)")}
                value={preset.load.batchSize ?? ""}
                onChange={(e) => setLoad({ batchSize: optionalInt(e.target.value, 32, 8192) })}
              />
              <span className="dim note">
                {t(
                  "Quanti token del messaggio vengono letti per volta. Più alto = lettura più rapida, un po' più di memoria.",
                )}
              </span>
            </div>
          </details>

          {check && <Estimate check={check} placement={preset.load.placement} />}
          {error && <p className="error pre" role="alert">{tc(error)}</p>}

          <div className="row">
            {isLoaded ? (
              <>
                <button className="btn" disabled={working} onClick={doUnload}>
                  {t("Scarica dalla memoria")}
                </button>
                <button className="btn" disabled={working || busy} onClick={() => doLoad(false)}>
                  {t("Ricarica con questi parametri")}
                </button>
              </>
            ) : (
              <button className="btn primary" disabled={working || busy} onClick={() => doLoad(false)}>
                {working ? t("Caricamento…") : t("Carica")}
              </button>
            )}
            {check && !check.fits && !working && (
              <button className="btn-link" onClick={() => doLoad(true)}>
                {t("Carica comunque")}
              </button>
            )}
            {multiModel && othersLoaded && !working && (check?.fits === false || error !== null) && (
              <button className="btn" onClick={() => doLoad(false, true)}>
                {t("Scarica gli altri e carica")}
              </button>
            )}
          </div>
    </div>
  );
}

/**
 * Accelerazione e aggiunte (ADR 0037): la testa MTP, accesa di base; un
 * modello bozza, solo se non c'è la testa MTP; gli adattatori LoRA.
 */
function Additions({
  model,
  load,
  setLoad,
  allModels,
}: {
  model: ModelInfo;
  load: LoadParams;
  setLoad: (patch: Partial<LoadParams>) => void;
  allModels: ModelInfo[];
}) {
  const loras = load.loras ?? [];
  const chosenLora = (path: string) => loras.find((l) => l.path === path);
  const setLora = (path: string, scale: number | null) =>
    setLoad({
      loras:
        scale === null
          ? loras.filter((l) => l.path !== path)
          : [...loras.filter((l) => l.path !== path), { path, scale }],
    });
  const candidates = model.draftCandidates ?? [];
  const nameOf = (path: string) => allModels.find((m) => m.path === path)?.name ?? fileName(path);

  return (
    <fieldset className="field additions">
      <legend>{t("Accelerazione e aggiunte")}</legend>

      {model.mtp && (
        <label className="check">
          <input type="checkbox" checked={load.mtp ?? true} onChange={(e) => setLoad({ mtp: e.target.checked })} />
          <span>
            <strong>{t("Previsione di più token (MTP)")}</strong>
            <span className="dim note block">
              {tn(
                "Una piccola testa propone i token successivi e il modello li controlla tutti insieme: risponde molto più in fretta (con Gemma 4 12B quasi il doppio), con le stesse risposte. Carica anche {file} ({size} GB in più).",
                {
                  file: <span className="mono">{fileName(model.mtp)}</span>,
                  size: gb(model.mtpBytes ?? 0),
                },
              )}
            </span>
          </span>
        </label>
      )}

      {!model.mtp && candidates.length > 0 && (
        <div className="field">
          <label htmlFor={`draft-${model.path}`}>{t("Modello bozza")}</label>
          <select
            id={`draft-${model.path}`}
            value={load.draftModel ?? ""}
            onChange={(e) => setLoad({ draftModel: e.target.value || null })}
          >
            <option value="">{t("Nessuno")}</option>
            {candidates.map((path) => (
              <option key={path} value={path}>
                {nameOf(path)}
              </option>
            ))}
          </select>
          <span className="dim note">
            {t(
              "Un modello più piccolo con lo stesso vocabolario scrive una bozza che questo controlla: può rispondere più in fretta, ma tiene in memoria anche il secondo modello.",
            )}
          </span>
        </div>
      )}

      {(model.loras ?? []).map((lora) => {
        const chosen = chosenLora(lora.path);
        return (
          <div key={lora.path} className="row lora">
            <label className="check">
              <input
                type="checkbox"
                checked={chosen !== undefined}
                onChange={(e) => setLora(lora.path, e.target.checked ? 1 : null)}
              />
              <span>
                <strong>{t("LoRA {name}", { name: fileName(lora.path) })}</strong>
                <span className="dim note block">{t("{size} GB", { size: gb(lora.sizeBytes) })}</span>
              </span>
            </label>
            {chosen && (
              <label className="row">
                {t("Forza")}
                <input
                  type="number"
                  min={0}
                  max={2}
                  step={0.1}
                  value={chosen.scale}
                  onChange={(e) => setLora(lora.path, clamp(Number(e.target.value), 0, 2))}
                />
              </label>
            )}
          </div>
        );
      })}
    </fieldset>
  );
}

/** I modelli caricati, uno per riga: memoria, principale, scarica (ADR 0029). */
function LoadedModels({ status, onStatusChange }: { status: RuntimeStatus; onStatusChange: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const act = (action: () => Promise<unknown>) => {
    setError(null);
    action()
      .catch((e) => setError(String(e)))
      .finally(onStatusChange);
  };
  const several = status.models.length > 1;
  return (
    <section className="section">
      <h2>{t("Modelli caricati")}</h2>
      {status.models.map((m) => (
        <div key={m.modelPath} className="folder loaded-model">
          <span>
            <strong>{m.modelName}</strong>
            {several && m.primary && <span className="badge">{t("Principale")}</span>}
            <span className="dim">
              {" · "}
              {m.params.placement === "vram" ? t("Solo VRAM") : m.params.placement === "ram" ? t("Solo RAM") : t("Ibrida")}
              {m.processGpu != null && m.processGpu.dedicatedBytes > 0 && ` · ${t("VRAM {gb} GB", { gb: gb(m.processGpu.dedicatedBytes) })}`}
              {m.processRamBytes != null && ` · ${t("RAM {gb} GB", { gb: gb(m.processRamBytes) })}`}
            </span>
            {m.vramSpillBytes != null && (
              <span className="error"> {t("sconfina in RAM per {gb} GB", { gb: gb(m.vramSpillBytes) })}</span>
            )}
          </span>
          <span className="row">
            {several && !m.primary && (
              <button className="btn-link" onClick={() => act(() => api.setPrimaryModel(m.modelPath))}>
                {t("Rendi principale")}
              </button>
            )}
            <button className="btn-link" onClick={() => act(() => api.unloadModel(m.modelPath))}>
              {t("Scarica")}
            </button>
          </span>
        </div>
      ))}
      {status.multiModel && (status.roomVramBytes != null || status.roomRamBytes != null) && (
        <p className="dim note">
          {t("Posto per un altro modello, tenendo un margine per il sistema: {vram}RAM {ram} GB.", {
            vram: status.roomVramBytes != null ? `VRAM ${gb(status.roomVramBytes)} GB, ` : "",
            ram: gb(status.roomRamBytes ?? 0),
          })}
        </p>
      )}
      {several && (
        <p className="dim note">
          {t("Il principale è quello usato dove non se ne sceglie uno: chat con «Il principale», agenti già creati, «local» nell'API, VS Code.")}
        </p>
      )}
      {error && <p className="error pre" role="alert">{tc(error)}</p>}
    </section>
  );
}

function Estimate({ check, placement }: { check: LoadCheck; placement: Placement }) {
  const { estimate, availableBytes, ramAvailableBytes, fits } = check;
  if (placement === "hybrid") {
    return (
      <div className={fits ? "estimate" : "estimate bad"}>
        <div>
          {t("VRAM: circa {need} GB, libera {free} GB", {
            need: gb(estimate.vramBytes),
            free: availableBytes != null ? gb(availableBytes) : "?",
          })}
        </div>
        <div>
          {t("RAM: circa {need} GB, disponibile {free} GB", {
            need: gb(estimate.ramBytes),
            free: ramAvailableBytes != null ? gb(ramAvailableBytes) : "?",
          })}
        </div>
        {!fits && <div>{t("Non entra: sposta qualche layer o riduci il contesto.")}</div>}
      </div>
    );
  }
  const place = placement === "vram" ? "VRAM" : "RAM";
  const need = placement === "vram" ? estimate.vramBytes : estimate.totalBytes;
  const host = placement === "vram" ? estimate.hostWeightsBytes : 0;
  return (
    <div className={fits ? "estimate" : "estimate bad"}>
      <div>
        {tn("Memoria necessaria: {amount}", {
          amount: <strong>{t("circa {gb} GB", { gb: gb(need) })}</strong>,
        })}
        {availableBytes != null && ` — ${t("{place} libera: {gb} GB", { place, gb: gb(availableBytes) })}`}
      </div>
      <div className="dim">
        {t("pesi {gb} GB", { gb: gb(estimate.weightsBytes) })}
        {estimate.kvCacheKnown
          ? ` + ${t("cache KV {gb} GB", { gb: gb(estimate.kvCacheBytes) })}`
          : ` + ${t("cache KV non calcolabile")}`}
        {` + ${t("margine {gb} GB", { gb: gb(estimate.overheadBytes) })}`}
      </div>
      {host > 0 && (
        <div className="dim">
          {t("In più {gb} GB di embedding restano in RAM: llama.cpp li tiene sempre lì, non è uno sconfinamento.", {
            gb: gb(host),
          })}
          {ramAvailableBytes != null && ` ${t("RAM disponibile: {gb} GB", { gb: gb(ramAvailableBytes) })}`}
        </div>
      )}
      {!fits && <div>{t("Il modello non entra nella {place} libera: riduci il contesto o libera memoria.", { place })}</div>}
      {availableBytes == null && <div className="dim">{t("Memoria libera non misurabile su questa GPU.")}</div>}

    </div>
  );
}

/** Numero intero facoltativo: campo vuoto o valore fuori dai limiti = automatico. */
function optionalInt(text: string, min: number, max: number): number | null {
  if (text.trim() === "") return null;
  const n = Math.round(Number(text));
  return Number.isFinite(n) && n >= min && n <= max ? n : null;
}

function clamp(value: number, min: number, max: number) {
  if (!Number.isFinite(value)) return min;
  return Math.max(min, Math.min(max, Math.round(value)));
}
