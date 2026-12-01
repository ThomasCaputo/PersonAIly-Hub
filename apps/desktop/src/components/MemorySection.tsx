import { useCallback, useEffect, useState } from "react";
import { api, type Memory } from "../api";
import { confirmAction } from "../dialogs";
import { msg, t, tc } from "../i18n";

const SOURCES: Record<string, string> = {
  user: msg("scritto da te"),
  model: msg("salvato da un modello"),
  summary: msg("dal riassunto di una conversazione"),
  import: msg("arrivato con il personaggio"),
};

/** Quanti ricordi mostrare prima di «Mostra tutti». */
const FIRST = 30;

/**
 * I ricordi di una memoria (ADR 0036): `general` in Impostazioni → Memoria,
 * `companion:<id>` nella scheda di un personaggio. Si cercano, si scrivono,
 * si correggono e si cancellano.
 */
export function MemorySection({ scope }: { scope: string }) {
  const [memories, setMemories] = useState<Memory[] | null>(null);
  const [query, setQuery] = useState("");
  const [draft, setDraft] = useState("");
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const [all, setAll] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(() => {
    api
      .listMemories(scope)
      .then(setMemories)
      .catch((e) => setError(String(e)));
  }, [scope]);

  useEffect(() => {
    setMemories(null);
    setEditing(null);
    reload();
  }, [reload]);

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
      reload();
    } catch (e) {
      setError(String(e));
    }
  };

  const add = () =>
    run(async () => {
      await api.addMemory(scope, draft);
      setDraft("");
    });

  const saveEdit = () =>
    editing &&
    run(async () => {
      await api.updateMemory(editing.id, editing.text);
      setEditing(null);
    });

  const clear = async () => {
    if (!memories?.length) return;
    const ok = await confirmAction(
      t("Cancellare tutti i {n} ricordi di questa memoria? Non si possono recuperare.", { n: memories.length }),
    );
    if (ok) await run(() => api.clearMemories(scope));
  };

  if (!memories) return null;
  const needle = query.trim().toLowerCase();
  const filtered = needle ? memories.filter((m) => m.text.toLowerCase().includes(needle)) : memories;
  const shown = all || needle ? filtered : filtered.slice(0, FIRST);

  return (
    <div className="memory">
      <div className="row">
        <input
          type="text"
          className="grow"
          value={draft}
          maxLength={300}
          placeholder={t("Scrivi un ricordo, per esempio «Preferisco risposte brevi»")}
          aria-label={t("Nuovo ricordo")}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && draft.trim() && add()}
        />
        <button className="btn" disabled={!draft.trim()} onClick={add}>
          {t("Ricorda")}
        </button>
      </div>
      {memories.length === 0 ? (
        <p className="dim">{t("Ancora nessun ricordo.")}</p>
      ) : (
        <>
          <div className="row">
            <input
              type="search"
              className="grow"
              value={query}
              placeholder={t("Cerca nei ricordi")}
              aria-label={t("Cerca nei ricordi")}
              onChange={(e) => setQuery(e.target.value)}
            />
            <span className="dim">{t("{n} ricordi", { n: memories.length })}</span>
            <button className="btn" onClick={clear}>
              {t("Cancella tutto")}
            </button>
          </div>
          <ul className="memory-list">
            {shown.map((m) => (
              <li key={m.id}>
                {editing?.id === m.id ? (
                  <div className="row">
                    <input
                      type="text"
                      className="grow"
                      value={editing.text}
                      maxLength={300}
                      autoFocus
                      aria-label={t("Testo del ricordo")}
                      onChange={(e) => setEditing({ id: m.id, text: e.target.value })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") saveEdit();
                        if (e.key === "Escape") setEditing(null);
                      }}
                    />
                    <button className="btn primary" onClick={saveEdit}>
                      {t("Salva")}
                    </button>
                    <button className="btn" onClick={() => setEditing(null)}>
                      {t("Annulla")}
                    </button>
                  </div>
                ) : (
                  <>
                    <span className="memory-text">
                      <span className="dim mono">#{m.id}</span> {m.text}
                      <span className="dim note block">
                        {SOURCES[m.source] ? t(SOURCES[m.source]) : m.source} · {m.createdAt.slice(0, 10)}
                      </span>
                    </span>
                    <button className="btn-link" onClick={() => setEditing({ id: m.id, text: m.text })}>
                      {t("Modifica")}
                    </button>
                    <button className="btn-link" onClick={() => run(() => api.deleteMemory(m.id))}>
                      {t("Dimentica")}
                    </button>
                  </>
                )}
              </li>
            ))}
          </ul>
          {!all && !needle && filtered.length > FIRST && (
            <button className="btn-link" onClick={() => setAll(true)}>
              {t("Mostra tutti ({n})", { n: filtered.length })}
            </button>
          )}
        </>
      )}
      {error && (
        <p className="error" role="alert">
          {tc(error)}
        </p>
      )}
    </div>
  );
}
