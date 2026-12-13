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
  type ScreenSettings,
  type VrmInfo,
  PAUSE_FOREVER,
  screenPaused,
} from "../companion/api";
import { msg, t, tc } from "../i18n";
import { confirmAction } from "../dialogs";
import { api, type ModelRef, type ProviderInfo, type RuntimeStatus } from "../api";
import { MemorySection } from "../components/MemorySection";
import { InitiativeSection } from "./CompanionInitiative";
import { ProfileEditor } from "./CompanionProfile";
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
  { id: "wave", label: msg("Saluta") },
  { id: "sitWatch", label: msg("Seduto di lato, ti guarda") },
  { id: "sitCross", label: msg("Seduto a gambe incrociate") },
  { id: "sitSide", label: msg("Seduto su un fianco") },
  { id: "sitHug", label: msg("Abbraccia le ginocchia") },
  { id: "point", label: msg("Indica") },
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
const VRM_FILTER = [{ name: "VRM", extensions: ["vrm"] }];

/** Le emozioni di sempre di un personaggio VRM, con il loro nome. */
const VRM_BASE_EMOTIONS: { id: string; label: string }[] = [
  { id: "happy", label: msg("Felice") },
  { id: "sad", label: msg("Triste") },
  { id: "surprised", label: msg("Sorpreso") },
];

/** Le condizioni d'uso scritte in un VRM (0.x e 1.0), con il loro nome. */
const VRM_TERMS: Record<string, string> = {
  licenseUrl: msg("Licenza"),
  licenseName: msg("Licenza"),
  avatarPermission: msg("Chi può usare l'avatar"),
  allowedUserName: msg("Chi può usare l'avatar"),
  commercialUsage: msg("Uso commerciale"),
  commercialUssageName: msg("Uso commerciale"),
  allowExcessivelyViolentUsage: msg("Usi violenti"),
  violentUssageName: msg("Usi violenti"),
  allowExcessivelySexualUsage: msg("Usi sessuali"),
  sexualUssageName: msg("Usi sessuali"),
  allowPoliticalOrReligiousUsage: msg("Usi politici o religiosi"),
  allowAntisocialOrHateUsage: msg("Usi antisociali o d'odio"),
  creditNotation: msg("Citare l'autore"),
  allowRedistribution: msg("Ridistribuirlo"),
  modification: msg("Modificarlo"),
  otherLicenseUrl: msg("Altre condizioni"),
  otherPermissionUrl: msg("Altri permessi"),
  copyrightInformation: msg("Copyright"),
  thirdPartyLicenses: msg("Licenze di terzi"),
};

/** I valori delle condizioni d'uso di un VRM, con il loro significato. */
const VRM_VALUES: Record<string, string> = {
  true: msg("permesso"),
  Allow: msg("permesso"),
  false: msg("non permesso"),
  Disallow: msg("non permesso"),
  onlyAuthor: msg("solo l'autore"),
  OnlyAuthor: msg("solo l'autore"),
  onlySeparatelyLicensedPerson: msg("solo chi ha un permesso dell'autore"),
  ExplicitlyLicensedPerson: msg("solo chi ha un permesso dell'autore"),
  everyone: msg("tutti"),
  Everyone: msg("tutti"),
  personalNonProfit: msg("solo personale, senza guadagno"),
  personalProfit: msg("personale, anche con guadagno"),
  corporation: msg("anche per le aziende"),
  required: msg("obbligatorio"),
  unnecessary: msg("non serve"),
  prohibited: msg("non permesso"),
  allowModification: msg("permesso"),
  allowModificationRedistribution: msg("permesso, anche ridistribuire la versione modificata"),
  Redistribution_Prohibited: msg("ridistribuzione non permessa"),
  Other: msg("altra (vedi sotto)"),
};

/** Le condizioni d'uso scritte nel modello, tradotte quando si conoscono. */
function VrmTerms({ info }: { info: VrmInfo }) {
  if (info.terms.length === 0) return <p className="dim">{t("Il modello non scrive condizioni d'uso.")}</p>;
  return (
    <dl className="companion-terms">
      {info.terms.map((term) => (
        <div key={term.key}>
          <dt>{VRM_TERMS[term.key] ? t(VRM_TERMS[term.key]) : term.key}</dt>
          <dd>{VRM_VALUES[term.value] ? t(VRM_VALUES[term.value]) : term.value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Il companion sul desktop (ADR 0033): mostrarlo, sceglierlo, farselo su misura. */
export function CompanionArea({ status, providers }: { status: RuntimeStatus | null; providers: ProviderInfo[] }) {
  const [settings, setSettings] = useState<CompanionSettings | null>(null);
  const [companions, setCompanions] = useState<CompanionInfo[]>([]);
  /** L'immagine "fermo" di ogni personaggio, per le schede. */
  const [previews, setPreviews] = useState<Record<string, string>>({});
  /** Quello che è scritto nel modello di ogni personaggio VRM. */
  const [vrmInfos, setVrmInfos] = useState<Record<string, VrmInfo>>({});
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
      const infos: Record<string, VrmInfo> = {};
      await Promise.all(
        list
          .filter((c) => c.manifest)
          .map(async (c) => {
            if (c.manifest?.avatar.type === "vrm") {
              try {
                infos[c.id] = await companionApi.vrmInfo(c.id);
              } catch {
                // Il modello si mostra comunque; l'errore esce usandolo.
              }
            }
            try {
              loaded[c.id] = await companionApi.preview(c.id);
            } catch {
              // Un personaggio senza anteprima resta nell'elenco.
            }
          }),
      );
      setPreviews(loaded);
      setVrmInfos(infos);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  // Le immagini di tutti gli stati servono solo al personaggio in modifica.
  const [version, setVersion] = useState(0);
  useEffect(() => {
    setImages(undefined);
    if (!editing) return;
    companionApi
      .avatar(editing)
      .then((a) => setImages(a.type === "images" ? a : undefined))
      .catch(() => {});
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

  const importFrom = (kind: "folder" | "zip" | "vrm") =>
    run(async () => {
      const picked = await open(
        kind === "folder"
          ? { directory: true, title: t("Cartella del personaggio (con companion.json)") }
          : kind === "zip"
            ? { title: t("Personaggio in un file .zip"), filters: [{ name: "Zip", extensions: ["zip"] }] }
            : { title: t("Modello 3D VRM"), filters: VRM_FILTER },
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
      // La memoria è dell'utente, non del personaggio: si include solo se lo sceglie (ADR 0036).
      const memories = await api.listMemories(`companion:${c.id}`).catch(() => []);
      const withMemory =
        memories.length > 0 &&
        (await confirmAction(
          t(
            "Includere anche la memoria del personaggio ({n} ricordi)? Chi riceve il file leggerà ciò che il personaggio ricorda di te. Scegli «No» per esportarlo senza.",
            { n: memories.length },
          ),
          false,
        ));
      await companionApi.export(c.id, path, withMemory);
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
        <SizeField scale={settings.scale} onChange={(scale) => change({ scale })} />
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

      <InitiativeSection settings={settings} onChange={change} />

      <ScreenSection settings={settings} status={status} providers={providers} onChange={change} run={run} />

      <section className="section">
        <div className="section-head">
          <h2>{t("Personaggi")}</h2>
          <span className="row">
            <button className="btn" onClick={() => importFrom("vrm")}>
              {t("Importa un modello VRM")}
            </button>
            <button className="btn" onClick={() => importFrom("folder")}>
              {t("Importa una cartella")}
            </button>
            <button className="btn" onClick={() => importFrom("zip")}>
              {t("Importa un .zip")}
            </button>
          </span>
        </div>
        <p className="dim note">
          {t(
            "Ogni personaggio è un pacchetto con companion.json: nome, carattere, un'immagine (anche animata) per ogni stato oppure un modello 3D VRM e, se vuoi, una voce. Duplica Pino per partire da lui, oppure importa un personaggio fatto da altri: dell'autore si mostrano le condizioni d'uso.",
          )}
        </p>
        <p className="dim note">
          {t(
            "Un modello VRM (per esempio fatto gratis con VRoid Studio) diventa un personaggio 3D: respira, sbatte le palpebre, segue il mouse con lo sguardo, muove la bocca con la voce e cambia espressione con le emozioni. Le condizioni d'uso scritte nel modello si mostrano qui: rispettarle tocca a te.",
          )}
        </p>
        {companions.map((c) => (
          <CompanionCard
            key={c.id}
            info={c}
            preview={previews[c.id]}
            vrm={vrmInfos[c.id]}
            active={settings.character === c.id}
            onUse={() => use(c)}
            onEdit={() => setEditing(editing === c.id ? null : c.id)}
            onDuplicate={() => duplicate(c)}
            onExport={() => exportTo(c)}
            onDelete={() => remove(c)}
          />
        ))}
      </section>

      <section className="section">
        <h2>
          {t("Memoria di «{name}»", {
            name: companions.find((c) => c.id === settings.character)?.manifest?.name ?? settings.character,
          })}
        </h2>
        <p className="dim note">
          {t(
            "Ciò che il personaggio in uso ricorda del rapporto con te. Ogni personaggio ha la sua; in più legge la memoria generale (Impostazioni → Memoria). Esportando un personaggio la memoria resta qui, salvo che tu scelga di includerla.",
          )}
        </p>
        <MemorySection scope={`companion:${settings.character}`} />
      </section>

      {edited?.manifest && (
        <CompanionEditor
          key={edited.id}
          id={edited.id}
          manifest={edited.manifest}
          images={images}
          vrm={vrmInfos[edited.id]}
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

/** La grandezza del personaggio, da 0,5 a 2: si salva quando lasci il cursore. */
function SizeField({ scale, onChange }: { scale: number; onChange: (scale: number) => void }) {
  const [value, setValue] = useState(scale);
  useEffect(() => setValue(scale), [scale]);
  const commit = () => {
    if (value !== scale) onChange(value);
  };
  return (
    <div className="field">
      <label htmlFor="companion-size">
        {t("Grandezza")} <span className="dim">×{value.toFixed(2)}</span>
      </label>
      <input
        id="companion-size"
        type="range"
        min={0.5}
        max={2}
        step={0.05}
        value={value}
        onChange={(e) => setValue(Number(e.target.value))}
        onMouseUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
    </div>
  );
}

/** Un campo che registra una scorciatoia premendola. */
function ShortcutField({
  id,
  label,
  value,
  onChange,
  note,
}: {
  id: string;
  label: string;
  value: string;
  onChange: (shortcut: string) => void;
  note: string;
}) {
  const [capturing, setCapturing] = useState(false);
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <div className="row">
        <input
          id={id}
          readOnly
          value={capturing ? t("Premi il tasto o la combinazione…") : value ? shortcutLabel(value, t("Spazio")) : t("Nessuna")}
          onFocus={() => setCapturing(true)}
          onBlur={() => setCapturing(false)}
          onKeyDown={(e) => {
            if (!capturing || e.key === "Tab") return;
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
            onChange(shortcut);
          }}
        />
        <button className="btn" disabled={!value} onClick={() => onChange("")}>
          {t("Nessuna")}
        </button>
      </div>
      <p className="dim note">{note}</p>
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
      <ShortcutField
        id="companion-ghost"
        label={t("Scorciatoia della modalità fantasma")}
        value={settings.ghostShortcut}
        onChange={(ghostShortcut) => onChange({ ghostShortcut })}
        note={t(
          "Rende il personaggio trasparente ai clic e quasi invisibile, per lavorare sotto di lui; la stessa scorciatoia lo riporta. C'è anche nel menu dell'area di notifica.",
        )}
      />
    </section>
  );
}

const KEEP: number[] = [1, 2, 3, 4, 5];

/** Un elenco da una riga per voce. */
const lines = (text: string) =>
  text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean);

const clock = (seconds: number) =>
  new Date(seconds * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/** La vista dello schermo: su richiesta, con pausa ed esclusioni (ADR 0033, fase 3). */
function ScreenSection({
  settings,
  status,
  providers,
  onChange,
  run,
}: {
  settings: CompanionSettings;
  status: RuntimeStatus | null;
  providers: ProviderInfo[];
  onChange: (patch: Partial<CompanionSettings>) => void;
  run: (action: () => Promise<unknown>) => Promise<void>;
}) {
  const screen = settings.screen;
  const [apps, setApps] = useState(screen.exclusions.apps.join("\n"));
  const [titles, setTitles] = useState(screen.exclusions.titles.join("\n"));
  // Solo quando le esclusioni cambiano davvero: un'altra scelta salvata
  // mentre scrivi non deve cancellare quello che stai scrivendo.
  const saved = JSON.stringify(screen.exclusions);
  useEffect(() => {
    const { apps, titles } = JSON.parse(saved) as ScreenSettings["exclusions"];
    setApps(apps.join("\n"));
    setTitles(titles.join("\n"));
  }, [saved]);
  const set = (patch: Partial<ScreenSettings>) => onChange({ screen: { ...screen, ...patch } });
  const saveExclusions = () => {
    const next = { apps: lines(apps), titles: lines(titles) };
    if (JSON.stringify(next) !== JSON.stringify(screen.exclusions)) set({ exclusions: next });
  };
  const allowCloud = async (allow: boolean) => {
    if (
      allow &&
      !(await confirmAction(
        t(
          "Con un modello cloud la schermata esce dal PC e la legge il servizio scelto, con tutto ciò che c'è sullo schermo in quel momento. Permetterlo?",
        ),
      ))
    )
      return;
    set({ cloud: allow });
  };
  const paused = screenPaused(settings);
  const until = settings.screenPausedUntil ?? 0;

  return (
    <section className="section">
      <h2>{t("Vista dello schermo")}</h2>
      <p className="dim note">
        {t(
          "Guarda lo schermo solo quando glielo chiedi. Con «Guarda» nel fumetto o dal suo menu scegli tu la zona da fargli vedere (trascina un rettangolo; un clic o Invio: tutto lo schermo); se glielo chiedi a parole («guarda qui») guarda tutto lo schermo dove sta lui. La cattura resta in memoria, mai su disco; nel contesto restano solo le ultime, le altre diventano una riga di testo. La finestra del companion non compare nelle catture.",
        )}
      </p>
      <label className="check">
        <input type="checkbox" checked={screen.enabled} onChange={(e) => set({ enabled: e.target.checked })} />
        <span>{t("Può guardare lo schermo quando glielo chiedi")}</span>
      </label>
      {screen.enabled && (
        <>
          <div className="field">
            <span className="label">{t("Pausa")}</span>
            {paused ? (
              <div className="row">
                <span>
                  {until === PAUSE_FOREVER
                    ? t("Non guarda finché non lo riprendi.")
                    : t("Non guarda fino alle {time}.", { time: clock(until) })}
                </span>
                <button className="btn" onClick={() => run(() => companionApi.resumeScreen())}>
                  {t("Riprendi")}
                </button>
              </div>
            ) : (
              <div className="row">
                <button className="btn" onClick={() => run(() => companionApi.pauseScreen(15))}>
                  {t("Non guardare per 15 minuti")}
                </button>
                <button className="btn" onClick={() => run(() => companionApi.pauseScreen(60))}>
                  {t("Per un'ora")}
                </button>
                <button className="btn" onClick={() => run(() => companionApi.pauseScreen(null))}>
                  {t("Finché non lo dico")}
                </button>
              </div>
            )}
            <p className="dim note">
              {t(
                "La pausa la fa rispettare l'app: finché dura non si cattura niente. Lui può metterla da solo se glielo chiedi, ma per riprendere serve sempre il tuo sì.",
              )}
            </p>
          </div>
          <div className="field">
            <label htmlFor="companion-screen-keep">{t("Catture che restano nel contesto")}</label>
            <select id="companion-screen-keep" value={screen.keep} onChange={(e) => set({ keep: Number(e.target.value) })}>
              {KEEP.map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </div>
          <label className="check">
            <input
              type="checkbox"
              checked={screen.eyesModel !== null}
              onChange={(e) => set({ eyesModel: e.target.checked ? { kind: "local" } : null })}
            />
            <span>
              {t("Usa un modello «occhi» se il suo modello non vede le immagini")}
              <span className="dim block">
                {t(
                  "Descrive lo schermo a parole al modello del companion. Va caricato prima, con il suo componente visivo: il companion non carica modelli da solo.",
                )}
              </span>
            </span>
          </label>
          {screen.eyesModel && (
            <ModelPicker
              id="companion-eyes-model"
              providers={providers}
              loadedName={status?.loaded?.modelName ?? null}
              localModels={status?.models}
              value={screen.eyesModel as ModelRef}
              disabled={false}
              onChange={(m) => set({ eyesModel: m })}
            />
          )}
          <label className="check">
            <input type="checkbox" checked={screen.cloud} onChange={(e) => allowCloud(e.target.checked)} />
            <span>
              {t("Permetti di mandare lo schermo a un modello cloud")}
              <span className="dim block">{t("Spento, lo schermo lo vedono solo i modelli locali e non esce dal PC.")}</span>
            </span>
          </label>
          <div className="field">
            <label htmlFor="companion-screen-apps">{t("Programmi in cui non guarda mai (uno per riga)")}</label>
            <textarea
              id="companion-screen-apps"
              rows={3}
              value={apps}
              placeholder="KeePassXC"
              onChange={(e) => setApps(e.target.value)}
              onBlur={saveExclusions}
            />
          </div>
          <div className="field">
            <label htmlFor="companion-screen-titles">{t("Parole nel titolo delle finestre in cui non guarda mai (una per riga)")}</label>
            <textarea
              id="companion-screen-titles"
              rows={3}
              value={titles}
              placeholder={t("il nome della tua banca")}
              onChange={(e) => setTitles(e.target.value)}
              onBlur={saveExclusions}
            />
            <p className="dim note">
              {t(
                "Se una di queste finestre è visibile nella zona da catturare, la cattura non si fa. Riduce il rischio ma non lo annulla: la pausa resta la difesa principale.",
              )}
            </p>
          </div>
        </>
      )}
    </section>
  );
}

function CompanionCard({
  info,
  preview,
  vrm,
  active,
  onUse,
  onEdit,
  onDuplicate,
  onExport,
  onDelete,
}: {
  info: CompanionInfo;
  preview: string | undefined;
  vrm: VrmInfo | undefined;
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
            {m?.avatar.type === "vrm" && <span className="badge">{t("3D VRM")}</span>}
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
              {vrm && (
                <details>
                  <summary>
                    {t("Condizioni d'uso scritte nel modello (VRM {version})", { version: vrm.version })}
                  </summary>
                  {(vrm.title || vrm.authors.length > 0) && (
                    <p className="dim">
                      {[vrm.title, vrm.authors.join(", ")].filter(Boolean).join(" · ")}
                    </p>
                  )}
                  <VrmTerms info={vrm} />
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
  vrm,
  run,
  onClose,
}: {
  id: string;
  manifest: CompanionManifest;
  images: AvatarImages | undefined;
  vrm: VrmInfo | undefined;
  run: (action: () => Promise<unknown>) => Promise<void>;
  onClose: () => void;
}) {
  const [text, setText] = useState<CompanionText>({
    name: manifest.name,
    description: manifest.description,
    author: manifest.author,
    license: manifest.license,
    personality: manifest.personality,
    profile: manifest.profile ?? null,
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
      <ProfileEditor id={id} text={text} onChange={(profile) => set({ profile })}>
        <div className="field">
          <label htmlFor="companion-personality">{t("Altro sul carattere (testo libero)")}</label>
          <textarea
            id="companion-personality"
            rows={6}
            value={text.personality}
            maxLength={8000}
            placeholder={t("quello che non sta nella scheda, o tutto il carattere scritto a modo tuo")}
            onChange={(e) => set({ personality: e.target.value })}
          />
          <p className="dim note">
            {t(
              "Va all'inizio del prompt di sistema, prima della scheda: non ripetere qui quello che hai già scritto nei campi sopra.",
            )}
          </p>
        </div>
      </ProfileEditor>
      <button className="btn primary" onClick={() => run(() => companionApi.saveText(id, text))}>
        {t("Salva")}
      </button>

      {manifest.avatar.type === "vrm" ? (
        <VrmEditor id={id} emotions={manifest.avatar.emotions ?? {}} info={vrm} run={run} />
      ) : (
        <>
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
        </>
      )}
    </section>
  );
}

/** Il modello 3D di un personaggio VRM e le espressioni delle sue emozioni. */
function VrmEditor({
  id,
  emotions,
  info,
  run,
}: {
  id: string;
  emotions: Record<string, string>;
  info: VrmInfo | undefined;
  run: (action: () => Promise<unknown>) => Promise<void>;
}) {
  const [name, setName] = useState("");
  const [expression, setExpression] = useState("");
  const expressions = info?.expressions ?? [];
  const extra = Object.keys(emotions).filter((e) => !VRM_BASE_EMOTIONS.some((b) => b.id === e));

  const replace = () =>
    run(async () => {
      const picked = await open({ title: t("Modello 3D VRM"), filters: VRM_FILTER });
      if (typeof picked !== "string") return;
      await companionApi.setVrm(id, picked);
    });

  const bind = (emotion: string, value: string | null) => run(() => companionApi.setVrmEmotion(id, emotion, value));

  /** Le espressioni del modello, più quella scelta se il modello non l'ha più. */
  const options = (current: string | undefined) =>
    current && !expressions.includes(current) ? [...expressions, current] : expressions;

  return (
    <>
      <h3>{t("Modello 3D")}</h3>
      {info ? (
        <p className="dim note">
          {t("VRM {version}", { version: info.version })}
          {info.title && ` · ${info.title}`}
          {info.authors.length > 0 && ` · ${info.authors.join(", ")}`}
        </p>
      ) : (
        <p className="dim note">{t("Non riesco a leggere il modello.")}</p>
      )}
      <button className="btn" onClick={replace}>
        {t("Cambia il modello…")}
      </button>
      {info && (
        <details>
          <summary>{t("Condizioni d'uso scritte nel modello")}</summary>
          <VrmTerms info={info} />
        </details>
      )}

      <h3>{t("Espressioni delle emozioni")}</h3>
      <p className="dim note">
        {t(
          "Felice, triste e sorpreso usano da sole le espressioni del modello con lo stesso nome, se ci sono: qui puoi sceglierne altre. Le emozioni in più il modello potrà usarle con il loro nome, per esempio [arrabbiato].",
        )}
      </p>
      <div className="companion-states">
        {VRM_BASE_EMOTIONS.map((e) => (
          <ExpressionRow
            key={e.id}
            label={t(e.label)}
            value={emotions[e.id]}
            options={options(emotions[e.id])}
            emptyLabel={t("quella del modello")}
            onChange={(value) => bind(e.id, value)}
          />
        ))}
        {extra.map((e) => (
          <ExpressionRow
            key={e}
            label={e}
            value={emotions[e]}
            options={options(emotions[e])}
            emptyLabel={t("togli l'emozione")}
            onChange={(value) => bind(e, value)}
          />
        ))}
      </div>
      <div className="row">
        <input
          aria-label={t("Nome della nuova emozione")}
          placeholder={t("nome, per esempio arrabbiato")}
          value={name}
          maxLength={24}
          onChange={(e) => setName(e.target.value.trim())}
        />
        <select
          aria-label={t("Espressione del modello")}
          value={expression}
          onChange={(e) => setExpression(e.target.value)}
        >
          <option value="">{t("Scegli l'espressione…")}</option>
          {expressions.map((x) => (
            <option key={x} value={x}>
              {x}
            </option>
          ))}
        </select>
        <button
          className="btn"
          disabled={!name || !expression}
          onClick={() =>
            bind(name, expression).then(() => {
              setName("");
              setExpression("");
            })
          }
        >
          {t("Aggiungi")}
        </button>
      </div>
    </>
  );
}

function ExpressionRow({
  label,
  value,
  options,
  emptyLabel,
  onChange,
}: {
  label: string;
  value: string | undefined;
  options: string[];
  emptyLabel: string;
  onChange: (value: string | null) => void;
}) {
  return (
    <div className="companion-state">
      <span>{label}</span>
      <select
        aria-label={t("Espressione per {emotion}", { emotion: label })}
        value={value ?? ""}
        onChange={(e) => onChange(e.target.value || null)}
      >
        <option value="">{emptyLabel}</option>
        {options.map((x) => (
          <option key={x} value={x}>
            {x}
          </option>
        ))}
      </select>
    </div>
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
