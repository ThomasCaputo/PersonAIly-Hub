import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  companionApi,
  type AvatarImages,
  type CompanionInfo,
  type CompanionManifest,
  type CompanionSettings,
  type CompanionText,
} from "../companion/api";
import { msg, t, tc } from "../i18n";
import { confirmAction } from "../dialogs";
import type { ModelRef, ProviderInfo, RuntimeStatus } from "../api";
import { ModelPicker } from "./ChatArea";
import { shortcutFromEvent, shortcutLabel } from "../voice";

/** Gli stati di un avatar a immagini, nell'ordine del nucleo, con il loro nome. */
const STATES: { id: string; label: string }[] = [
  { id: "idle", label: msg("Fermo (obbligatorio)") },
  { id: "walk", label: msg("Cammina") },
  { id: "sit", label: msg("Seduto") },
  { id: "bored", label: msg("Annoiato") },
  { id: "sleep", label: msg("Dorme") },
  { id: "drag", label: msg("Trascinato") },
  { id: "listen", label: msg("Ascolta") },
  { id: "think", label: msg("Pensa") },
  { id: "talk", label: msg("Parla") },
  { id: "mouthOpen", label: msg("Bocca aperta") },
  { id: "mouthClosed", label: msg("Bocca chiusa") },
  { id: "happy", label: msg("Felice") },
  { id: "sad", label: msg("Triste") },
  { id: "surprised", label: msg("Sorpreso") },
  { id: "noLook", label: msg("Non guardo") },
];

const SIZES: { value: number; label: string }[] = [
  { value: 0.75, label: msg("Piccolo") },
  { value: 1, label: msg("Normale") },
  { value: 1.25, label: msg("Grande") },
  { value: 1.5, label: msg("Molto grande") },
];

const SLEEP: { value: number; label: string }[] = [
  { value: 0, label: msg("Mai") },
  { value: 2, label: msg("Dopo 2 minuti di PC inattivo") },
  { value: 5, label: msg("Dopo 5 minuti di PC inattivo") },
  { value: 10, label: msg("Dopo 10 minuti di PC inattivo") },
  { value: 30, label: msg("Dopo 30 minuti di PC inattivo") },
];

/** La descrizione di Pino, che nel pacchetto è in italiano. */
const BUILTIN_DESCRIPTION = msg("Un piccolo pino ghiacciato che vive sul desktop.");

const IMAGE_FILTER = [{ name: "PNG, GIF, WebP, SVG, JPEG", extensions: ["png", "apng", "gif", "webp", "svg", "jpg", "jpeg"] }];

/** Il companion sul desktop (ADR 0033): mostrarlo, sceglierlo, farselo su misura. */
export function CompanionArea({ status, providers }: { status: RuntimeStatus | null; providers: ProviderInfo[] }) {
  const [settings, setSettings] = useState<CompanionSettings | null>(null);
  const [companions, setCompanions] = useState<CompanionInfo[]>([]);
  /** L'immagine "fermo" di ogni personaggio, per le schede. */
  const [previews, setPreviews] = useState<Record<string, string>>({});
  /** Tutte le immagini del personaggio in modifica. */
  const [images, setImages] = useState<AvatarImages | undefined>(undefined);
  const [editing, setEditing] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      const [s, list] = await Promise.all([companionApi.settings(), companionApi.list()]);
      setSettings(s);
      setCompanions(list);
      const loaded: Record<string, string> = {};
      await Promise.all(
        list
          .filter((c) => c.manifest)
          .map(async (c) => {
            try {
              loaded[c.id] = await companionApi.preview(c.id);
            } catch {
              // Un personaggio senza anteprima resta nell'elenco.
            }
          }),
      );
      setPreviews(loaded);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  // Le immagini di tutti gli stati servono solo al personaggio in modifica.
  const [version, setVersion] = useState(0);
  useEffect(() => {
    setImages(undefined);
    if (!editing) return;
    companionApi.avatar(editing).then(setImages).catch(() => {});
  }, [editing, version]);

  useEffect(() => {
    refresh();
    // Il menu del personaggio (e quello dell'area di notifica) cambiano le scelte anche da fuori.
    const off = listen<CompanionSettings>("companion-changed", ({ payload }) => setSettings(payload));
    return () => {
      off.then((f) => f());
    };
  }, [refresh]);

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    setNotice(null);
    try {
      await action();
    } catch (e) {
      setError(String(e));
    }
    await refresh();
    setVersion((v) => v + 1);
  };

  const change = (patch: Partial<CompanionSettings>) =>
    settings && run(async () => setSettings(await companionApi.setSettings({ ...settings, ...patch })));

  /** Usare un personaggio: il carattere scritto da altri si legge prima. */
  const use = async (c: CompanionInfo) => {
    if (!c.manifest || !settings) return;
    if (!c.personalityReviewed) {
      const text = c.manifest.personality.length > 1500 ? c.manifest.personality.slice(0, 1500) + "…" : c.manifest.personality;
      const question = t(
        "Il carattere di «{name}» è un prompt scritto da chi ha fatto il personaggio: il modello lo seguirà come se l'avessi scritto tu. Leggilo prima di usarlo:\n\n{text}",
        { name: c.manifest.name, text },
      );
      if (!(await confirmAction(question, false))) return;
      await companionApi.review(c.id).catch(() => {});
    }
    change({ character: c.id });
  };

  const importFrom = (directory: boolean) =>
    run(async () => {
      const picked = await open(
        directory
          ? { directory: true, title: t("Cartella del personaggio (con companion.json)") }
          : { title: t("Personaggio in un file .zip"), filters: [{ name: "Zip", extensions: ["zip"] }] },
      );
      if (typeof picked !== "string") return;
      let outcome = await companionApi.import(picked, false);
      if (outcome.existing) {
        const name = companions.find((c) => c.id === outcome.existing)?.manifest?.name ?? outcome.existing;
        if (!(await confirmAction(t("Esiste già il personaggio «{name}»: sostituirlo con quello scelto?", { name })))) return;
        outcome = await companionApi.import(picked, true);
      }
      if (outcome.installed?.manifest) {
        setNotice(t("Personaggio «{name}» importato.", { name: outcome.installed.manifest.name }));
      }
    });

  const exportTo = (c: CompanionInfo) =>
    run(async () => {
      const path = await save({
        title: t("Esporta il personaggio"),
        defaultPath: `${c.id}.zip`,
        filters: [{ name: "Zip", extensions: ["zip"] }],
      });
      if (!path) return;
      await companionApi.export(c.id, path);
      setNotice(t("Personaggio esportato."));
    });

  const duplicate = (c: CompanionInfo) =>
    run(async () => {
      const id = await companionApi.duplicate(c.id, t("(copia)"));
      setEditing(id);
    });

  const remove = async (c: CompanionInfo) => {
    const name = c.manifest?.name ?? c.id;
    if (!(await confirmAction(t("Eliminare il personaggio «{name}» con tutti i suoi file?", { name })))) return;
    if (editing === c.id) setEditing(null);
    run(() => companionApi.remove(c.id));
  };

  if (!settings) {
    return (
      <div className="page">
        <h1>{t("Companion")}</h1>
        {error ? <p className="error pre">{tc(error)}</p> : <p className="dim">{t("Caricamento…")}</p>}
      </div>
    );
  }

  const edited = companions.find((c) => c.id === editing && !c.builtin && c.manifest);

  return (
    <div className="page">
      <h1>{t("Companion")}</h1>
      <p className="dim">
        {t(
          "Un personaggio che vive sul desktop: cammina lungo il bordo dello schermo, si trascina dove vuoi e resta lì. Trascinalo vicino al bordo basso per farlo tornare a camminare; tasto destro per il suo menu, doppio clic per aprire l'app.",
        )}
      </p>

      <section className="section">
        <h2>{t("Sul desktop")}</h2>
        <label className="check">
          <input type="checkbox" checked={settings.enabled} onChange={(e) => change({ enabled: e.target.checked })} />
          <span>{t("Mostra il companion sul desktop (anche all'avvio dell'app)")}</span>
        </label>
        <label className="check">
          <input type="checkbox" checked={settings.walk} onChange={(e) => change({ walk: e.target.checked })} />
          <span>{t("Passeggia da solo lungo il bordo basso dello schermo")}</span>
        </label>
        <div className="field">
          <label htmlFor="companion-size">{t("Grandezza")}</label>
          <select id="companion-size" value={settings.scale} onChange={(e) => change({ scale: Number(e.target.value) })}>
            {SIZES.map((s) => (
              <option key={s.value} value={s.value}>
                {t(s.label)}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor="companion-sleep">{t("Si addormenta")}</label>
          <select
            id="companion-sleep"
            value={settings.sleepAfterMinutes}
            onChange={(e) => change({ sleepAfterMinutes: Number(e.target.value) })}
          >
            {SLEEP.map((s) => (
              <option key={s.value} value={s.value}>
                {t(s.label)}
              </option>
            ))}
          </select>
        </div>
      </section>

      <BrainSection settings={settings} status={status} providers={providers} onChange={change} />

      <section className="section">
        <div className="section-head">
          <h2>{t("Personaggi")}</h2>
          <span className="row">
            <button className="btn" onClick={() => importFrom(true)}>
              {t("Importa una cartella")}
            </button>
            <button className="btn" onClick={() => importFrom(false)}>
              {t("Importa un .zip")}
            </button>
          </span>
        </div>
        <p className="dim note">
          {t(
            "Ogni personaggio è un pacchetto con companion.json: nome, carattere, un'immagine (anche animata) per ogni stato e, se vuoi, una voce. Duplica Pino per partire da lui, oppure importa un personaggio fatto da altri: dell'autore si mostrano le condizioni d'uso.",
          )}
        </p>
        {companions.map((c) => (
          <CompanionCard
            key={c.id}
            info={c}
            preview={previews[c.id]}
            active={settings.character === c.id}
            onUse={() => use(c)}
            onEdit={() => setEditing(editing === c.id ? null : c.id)}
            onDuplicate={() => duplicate(c)}
            onExport={() => exportTo(c)}
            onDelete={() => remove(c)}
          />
        ))}
      </section>

      {edited?.manifest && (
        <CompanionEditor
          key={edited.id}
          id={edited.id}
          manifest={edited.manifest}
          images={images}
          run={run}
          onClose={() => setEditing(null)}
        />
      )}

      {notice && (
        <p className="notice" role="status">
          {notice}
        </p>
      )}
      {error && (
        <p className="error pre" role="alert">
          {tc(error)}
        </p>
      )}
    </div>
  );
}

/** Il modello, la voce e la scorciatoia per parlargli. */
function BrainSection({
  settings,
  status,
  providers,
  onChange,
}: {
  settings: CompanionSettings;
  status: RuntimeStatus | null;
  providers: ProviderInfo[];
  onChange: (patch: Partial<CompanionSettings>) => void;
}) {
  const [capturing, setCapturing] = useState(false);
  const model: ModelRef = (settings.model as ModelRef | null) ?? { kind: "local" };
  return (
    <section className="section">
      <h2>{t("Conversazione e voce")}</h2>
      <p className="dim note">
        {t(
          "Clicca il personaggio per scrivergli, oppure tieni premuta la scorciatoia e parla. Ha una conversazione sola, che continua nel tempo e si vede anche nella Chat («Companion · nome»): lì scegli i suoi strumenti, con le conferme di sempre. Quando la conversazione diventa troppo lunga, la riassume.",
        )}
      </p>
      <ModelPicker
        id="companion-model"
        providers={providers}
        loadedName={status?.loaded?.modelName ?? null}
        localModels={status?.models}
        value={model}
        disabled={false}
        onChange={(m) => onChange({ model: m })}
      />
      <label className="check">
        <input type="checkbox" checked={settings.speak} onChange={(e) => onChange({ speak: e.target.checked })} />
        <span>
          {t("Legge le risposte ad alta voce")}
          <span className="dim block">
            {t("Con la voce del personaggio, se ne ha una; altrimenti con quella scelta in Impostazioni → Voce.")}
          </span>
        </span>
      </label>
      <div className="field">
        <label htmlFor="companion-shortcut-mode">{t("Scorciatoia da tenere premuta per parlargli")}</label>
        <select
          id="companion-shortcut-mode"
          value={settings.shortcutShared ? "shared" : "own"}
          onChange={(e) => onChange({ shortcutShared: e.target.value === "shared" })}
        >
          <option value="own">{t("Una sua, che funziona in tutto il sistema")}</option>
          <option value="shared">{t("La stessa della chat, quando PersonAIly Hub non è in primo piano")}</option>
        </select>
      </div>
      {!settings.shortcutShared && (
        <div className="field">
          <label htmlFor="companion-shortcut">{t("La sua scorciatoia")}</label>
          <div className="row">
            <input
              id="companion-shortcut"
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
                onChange({ shortcut });
              }}
            />
            <button className="btn" disabled={!settings.shortcut} onClick={() => onChange({ shortcut: "" })}>
              {t("Nessuna")}
            </button>
          </div>
          <p className="dim note">
            {t("Funziona anche con un'altra app in primo piano, finché il companion è sul desktop: scegline una che non usi altrove.")}
          </p>
        </div>
      )}
    </section>
  );
}

function CompanionCard({
  info,
  preview,
  active,
  onUse,
  onEdit,
  onDuplicate,
  onExport,
  onDelete,
}: {
  info: CompanionInfo;
  preview: string | undefined;
  active: boolean;
  onUse: () => void;
  onEdit: () => void;
  onDuplicate: () => void;
  onExport: () => void;
  onDelete: () => void;
}) {
  const m = info.manifest;
  const name = m?.name ?? info.id;
  return (
    <div className={active ? "card loaded companion-card" : "card companion-card"}>
      <div className="companion-card-body">
        <div className="companion-preview">{preview && <img src={preview} alt="" />}</div>
        <div className="companion-card-text">
          <div>
            <strong>{name}</strong>
            {active && <span className="badge">{t("In uso")}</span>}
            {info.builtin && <span className="badge">{t("Di base")}</span>}
          </div>
          {info.error ? (
            <p className="error">{tc(info.error)}</p>
          ) : (
            <>
              {m?.description && (
                <p className="dim">{info.builtin && m.description === BUILTIN_DESCRIPTION ? t(BUILTIN_DESCRIPTION) : m.description}</p>
              )}
              {m?.author && <p className="dim">{t("Di {author}", { author: m.author })}</p>}
              {m?.license && (
                <details>
                  <summary>{t("Condizioni d'uso dell'autore")}</summary>
                  <p className="pre dim">{m.license}</p>
                </details>
              )}
              {!info.personalityReviewed && <p className="dim">{t("Carattere da leggere prima di usarlo.")}</p>}
            </>
          )}
          <span className="row">
            {m && !active && (
              <button className="btn primary" onClick={onUse}>
                {t("Usa")}
              </button>
            )}
            {m && !info.builtin && (
              <button className="btn-link" onClick={onEdit} aria-label={t("Modifica {name}", { name })}>
                {t("Modifica")}
              </button>
            )}
            {m && (
              <button className="btn-link" onClick={onDuplicate} aria-label={t("Duplica {name}", { name })}>
                {t("Duplica")}
              </button>
            )}
            {m && (
              <button className="btn-link" onClick={onExport} aria-label={t("Esporta {name}", { name })}>
                {t("Esporta")}
              </button>
            )}
            {!info.builtin && (
              <button className="btn-link" onClick={onDelete} aria-label={t("Elimina {name}", { name })}>
                {t("Elimina")}
              </button>
            )}
          </span>
        </div>
      </div>
    </div>
  );
}

function CompanionEditor({
  id,
  manifest,
  images,
  run,
  onClose,
}: {
  id: string;
  manifest: CompanionManifest;
  images: AvatarImages | undefined;
  run: (action: () => Promise<unknown>) => Promise<void>;
  onClose: () => void;
}) {
  const [text, setText] = useState<CompanionText>({
    name: manifest.name,
    description: manifest.description,
    author: manifest.author,
    license: manifest.license,
    personality: manifest.personality,
  });
  const [emotion, setEmotion] = useState("");
  const emotions = manifest.avatar.type === "images" ? Object.keys(manifest.avatar.emotions ?? {}) : [];

  const set = (patch: Partial<CompanionText>) => setText((current) => ({ ...current, ...patch }));

  const pickImage = (slot: { kind: "state" | "emotion"; name: string }) =>
    run(async () => {
      const picked = await open({ title: t("Scegli l'immagine"), filters: IMAGE_FILTER });
      if (typeof picked !== "string") return;
      await companionApi.setImage(id, slot, picked);
      if (slot.kind === "emotion") setEmotion("");
    });

  const clearImage = (slot: { kind: "state" | "emotion"; name: string }) =>
    run(() => companionApi.setImage(id, slot, null));

  return (
    <section className="section" aria-labelledby="companion-edit-title">
      <div className="section-head">
        <h2 id="companion-edit-title">{t("Modifica «{name}»", { name: manifest.name })}</h2>
        <button className="btn" onClick={onClose}>
          {t("Chiudi")}
        </button>
      </div>
      <div className="field">
        <label htmlFor="companion-name">{t("Nome")}</label>
        <input id="companion-name" value={text.name} maxLength={40} onChange={(e) => set({ name: e.target.value })} />
      </div>
      <div className="field">
        <label htmlFor="companion-description">{t("Descrizione")}</label>
        <input
          id="companion-description"
          value={text.description}
          maxLength={300}
          onChange={(e) => set({ description: e.target.value })}
        />
      </div>
      <div className="field">
        <label htmlFor="companion-author">{t("Autore")}</label>
        <input id="companion-author" value={text.author} maxLength={100} onChange={(e) => set({ author: e.target.value })} />
      </div>
      <div className="field">
        <label htmlFor="companion-license">{t("Condizioni d'uso")}</label>
        <textarea
          id="companion-license"
          rows={2}
          value={text.license}
          maxLength={2000}
          onChange={(e) => set({ license: e.target.value })}
        />
      </div>
      <div className="field">
        <label htmlFor="companion-personality">{t("Carattere (il prompt di sistema del companion)")}</label>
        <textarea
          id="companion-personality"
          rows={6}
          value={text.personality}
          maxLength={8000}
          onChange={(e) => set({ personality: e.target.value })}
        />
      </div>
      <button className="btn primary" onClick={() => run(() => companionApi.saveText(id, text))}>
        {t("Salva")}
      </button>

      <h3>{t("Immagini")}</h3>
      <p className="dim note">
        {t(
          "PNG, GIF, WebP, SVG o JPEG, anche animate, fino a 20 MB l'una. Gli stati senza immagine usano quella di uno stato vicino (di solito «Fermo»). Con «Bocca aperta» e «Bocca chiusa» la bocca seguirà la voce.",
        )}
      </p>
      <div className="companion-states">
        {STATES.map((s) => (
          <ImageRow
            key={s.id}
            label={t(s.label)}
            image={images?.states[s.id]}
            canClear={s.id !== "idle"}
            onPick={() => pickImage({ kind: "state", name: s.id })}
            onClear={() => clearImage({ kind: "state", name: s.id })}
          />
        ))}
      </div>

      <h3>{t("Emozioni in più")}</h3>
      <p className="dim note">
        {t("Oltre a felice, triste e sorpreso: il modello potrà usarle con il loro nome, per esempio [arrabbiato].")}
      </p>
      <div className="companion-states">
        {emotions.map((name) => (
          <ImageRow
            key={name}
            label={name}
            image={images?.emotions[name]}
            canClear
            onPick={() => pickImage({ kind: "emotion", name })}
            onClear={() => clearImage({ kind: "emotion", name })}
          />
        ))}
      </div>
      <div className="row">
        <input
          aria-label={t("Nome della nuova emozione")}
          placeholder={t("nome, per esempio arrabbiato")}
          value={emotion}
          maxLength={24}
          onChange={(e) => setEmotion(e.target.value.trim())}
        />
        <button className="btn" disabled={!emotion} onClick={() => pickImage({ kind: "emotion", name: emotion })}>
          {t("Aggiungi con un'immagine…")}
        </button>
      </div>
    </section>
  );
}

function ImageRow({
  label,
  image,
  canClear,
  onPick,
  onClear,
}: {
  label: string;
  image: string | undefined;
  canClear: boolean;
  onPick: () => void;
  onClear: () => void;
}) {
  return (
    <div className="companion-state">
      <div className="companion-thumb">{image ? <img src={image} alt="" /> : <span className="dim">—</span>}</div>
      <span>{label}</span>
      <span className="row">
        <button className="btn-link" onClick={onPick} aria-label={t("Cambia l'immagine: {state}", { state: label })}>
          {t("Cambia…")}
        </button>
        {canClear && image && (
          <button className="btn-link" onClick={onClear} aria-label={t("Togli l'immagine: {state}", { state: label })}>
            {t("Togli")}
          </button>
        )}
      </span>
    </div>
  );
}
