import { lazy, Suspense, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { companionApi, type CompanionInfo } from "../companion/api";
import { DocumentsSection } from "../components/DocumentsSection";
import { InfoTip } from "../components/InfoTip";
import { MemorySection } from "../components/MemorySection";
import { t, tc } from "../i18n";

const McpSection = lazy(() => import("../components/McpSection").then((m) => ({ default: m.McpSection })));
const SkillsSection = lazy(() => import("../components/SkillsSection").then((m) => ({ default: m.SkillsSection })));
const PluginsSection = lazy(() => import("../components/PluginsSection").then((m) => ({ default: m.PluginsSection })));

export type KnowledgeTab = "data" | "extensions";

/**
 * Conoscenza ed estensioni: memoria (generale e dei companion), documenti RAG,
 * cartelle concesse, server MCP, skill e plugin in colonne parallele.
 */
export function KnowledgeArea({
  initialTab = "data",
  initialMemoryScope = "general",
  tabNonce = 0,
}: {
  initialTab?: KnowledgeTab;
  initialMemoryScope?: string;
  tabNonce?: number;
} = {}) {
  const [tab, setTab] = useState<KnowledgeTab>(initialTab);
  const [memoryScope, setMemoryScope] = useState(initialMemoryScope);
  const [companions, setCompanions] = useState<CompanionInfo[]>([]);
  const [folders, setFolders] = useState<string[]>([]);
  const [pluginsRev, setPluginsRev] = useState(0);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setTab(initialTab);
    if (initialMemoryScope) setMemoryScope(initialMemoryScope);
  }, [initialTab, initialMemoryScope, tabNonce]);

  useEffect(() => {
    if (tab !== "data") return;
    api.grantedFolders().then(setFolders).catch((e) => setError(String(e)));
    companionApi.list().then(setCompanions).catch(() => {});
  }, [tab]);

  const saveFolders = async (next: string[]) => {
    setFolders(next);
    await api.setGrantedFolders(next).catch((e) => setError(String(e)));
  };

  const addFolder = async () => {
    const picked = await open({ directory: true, title: t("Scegli una cartella da concedere ai modelli") });
    if (typeof picked === "string" && !folders.includes(picked)) await saveFolders([...folders, picked]);
  };

  return (
    <div className="workspace">
      <div className="workspace-bar">
        <div className="workspace-title">
          <h1>{t("Conoscenza e estensioni")}</h1>
          <InfoTip
            text={t(
              "Tutto ciò che i modelli possono leggere o usare: memoria persistente, documenti indicizzati (RAG), cartelle concesse, server MCP, skill e plugin.",
            )}
          />
        </div>

        <div className="workspace-tabs" role="tablist">
          <button
            role="tab"
            aria-selected={tab === "data"}
            className={tab === "data" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("data")}
          >
            {t("Conoscenza")}
          </button>
          <button
            role="tab"
            aria-selected={tab === "extensions"}
            className={tab === "extensions" ? "workspace-tab active" : "workspace-tab"}
            onClick={() => setTab("extensions")}
          >
            {t("Estensioni")}
          </button>
        </div>
      </div>

      {tab === "data" && (
        <div className="workspace-body cols-3">
          <section className="pane">
            <div className="pane-head">
              <h2>
                {t("Memoria")}
                <InfoTip
                  text={t(
                    "Ciò che i modelli ricordano da una conversazione all'altra: fatti su di te, preferenze e progetti. Resta sempre sul PC. Puoi vedere sia la memoria generale sia quella di ogni personaggio Companion.",
                  )}
                />
              </h2>
              <select
                aria-label={t("Ambito della memoria")}
                value={memoryScope}
                onChange={(e) => setMemoryScope(e.target.value)}
                style={{ padding: "4px 8px", fontSize: 12.5 }}
              >
                <option value="general">{t("Generale")}</option>
                {companions.map((c) => (
                  <option key={c.id} value={`companion:${c.id}`}>
                    {t("Companion · {name}", { name: c.manifest?.name ?? c.id })}
                  </option>
                ))}
              </select>
            </div>
            <div className="pane-body">
              <MemorySection key={memoryScope} scope={memoryScope} />
            </div>
          </section>

          <section className="pane">
            <div className="pane-head">
              <h2>
                {t("Documenti")}
                <InfoTip text={t("Indicizzazione locale dei documenti nelle cartelle concesse per la ricerca semantica.")} />
              </h2>
            </div>
            <div className="pane-body">
              <DocumentsSection grantedFolders={folders} />
            </div>
          </section>

          <section className="pane">
            <div className="pane-head">
              <h2>
                {t("Cartelle concesse")}
                <InfoTip
                  text={t(
                    "I modelli possono leggere, creare e modificare file solo qui dentro, sottocartelle comprese. Ogni modifica chiede la tua conferma, salvo che tu scelga altrimenti.",
                  )}
                />
              </h2>
              <button className="btn compact" onClick={addFolder}>
                {t("Aggiungi cartella")}
              </button>
            </div>
            <div className="pane-body">
              {folders.length === 0 && (
                <p className="dim">{t("Nessuna cartella concessa: i modelli non vedono i tuoi file.")}</p>
              )}
              {folders.map((folder) => (
                <div key={folder} className="folder">
                  <span className="mono">{folder}</span>
                  <button className="btn-link" onClick={() => saveFolders(folders.filter((f) => f !== folder))}>
                    {t("Revoca")}
                  </button>
                </div>
              ))}
            </div>
          </section>
        </div>
      )}

      {tab === "extensions" && (
        <Suspense fallback={<p className="dim pane-body">{t("Caricamento…")}</p>}>
          <div className="workspace-body cols-3">
            <section className="pane">
              <div className="pane-body">
                <McpSection key={`mcp-${pluginsRev}`} />
              </div>
            </section>
            <section className="pane">
              <div className="pane-body">
                <SkillsSection key={`skills-${pluginsRev}`} />
              </div>
            </section>
            <section className="pane">
              <div className="pane-body">
                <PluginsSection onChanged={() => setPluginsRev((n) => n + 1)} />
              </div>
            </section>
          </div>
        </Suspense>
      )}

      {error && (
        <p className="error pre workspace-error" role="alert">
          {tc(error)}
        </p>
      )}
    </div>
  );
}
