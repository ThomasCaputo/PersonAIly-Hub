import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  api,
  size,
  type EditMode,
  type Expand,
  type ImageRequest,
  type MediaLoraChoice,
  type MediaModelInfo,
  type MediaSettings,
  type MediaStatus,
  type ModelUse,
  type UserLora,
  type UserModelKind,
} from "../api";
import { msg, t } from "../i18n";
import { confirmAction } from "../dialogs";

// Immagini → Modifica, LoRA e modelli aggiunti (fase 2 dell'ADR 0040).

export type EditTool = Exclude<EditMode, "create">;

/** Il modulo di "Modifica". */
export type EditForm = {
  source: string | null;
  tool: EditTool;
  prompt: string;
  negativePrompt: string;
  count: number;
  randomSeed: boolean;
  seed: number;
  /** Quanto cambiare la zona; `null` = il valore del modello. */
  strength: number | null;
  expand: Expand;
  scale: 2 | 4;
  loras: MediaLoraChoice[];
  /** La zona di un lavoro rifatto dalla galleria, finché non se ne dipinge una nuova. */
  maskFile: string | null;
};

export const NO_EXPAND: Expand = { left: 0, top: 0, right: 0, bottom: 0 };

export function emptyEditForm(previous?: Partial<EditForm>): EditForm {
  return {
    source: null,
    tool: "instruct",
    prompt: "",
    negativePrompt: "",
    count: 1,
    randomSeed: true,
    seed: 0,
    strength: null,
    expand: NO_EXPAND,
    scale: 2,
    loras: [],
    maskFile: null,
    ...previous,
  };
}

/** Il modulo di "Modifica" con le scelte di un lavoro della galleria (per "Rifai"). */
export function editFormOf(request: Partial<ImageRequest>, seed: number | null): EditForm | null {
  const tool = request.mode;
  if (!tool || tool === "create" || !request.sourceImage) return null;
  return emptyEditForm({
    source: request.sourceImage,
    tool,
    prompt: request.prompt ?? "",
    negativePrompt: request.negativePrompt ?? "",
    randomSeed: seed === null,
    seed: seed ?? 0,
    strength: request.strength ?? null,
    expand: request.expand ?? NO_EXPAND,
    scale: request.scale === 4 ? 4 : 2,
    loras: request.loras ?? [],
    maskFile: request.maskFile ?? null,
  });
}

/** Quale impostazione tiene il modello scelto per un uso. */
const SETTING_OF: Record<ModelUse, keyof MediaSettings> = {
  createImage: "model",
  editImage: "editModel",
  inpaint: "inpaintModel",
  upscale: "upscaleModel",
};

const USE_OF: Record<EditTool, ModelUse> = {
  instruct: "editImage",
  inpaint: "inpaint",
  outpaint: "inpaint",
  upscale: "upscale",
};

/** I modelli che sanno fare un uso: per rifare una zona vanno bene anche quelli per creare. */
export function canDo(model: MediaModelInfo, use: ModelUse): boolean {
  return model.uses.includes(use) || (use === "inpaint" && model.uses.includes("createImage"));
}

/** Il modello usato per un uso: quello scelto, se no il consigliato, se no il primo scaricato. */
export function modelFor(status: MediaStatus, use: ModelUse): MediaModelInfo | null {
  const ready = status.models.filter((m) => m.ready && canDo(m, use));
  const chosen = status.settings[SETTING_OF[use]] as string | null;
  const recommended = use === "createImage" ? status.recommendedModel : status.recommendedByUse[use];
  return ready.find((m) => m.id === chosen) ?? ready.find((m) => m.id === recommended) ?? ready[0] ?? null;
}

/** Il patch delle impostazioni che sceglie `id` per il suo uso principale. */
export function useSetting(model: MediaModelInfo): Partial<MediaSettings> {
  return { [SETTING_OF[model.uses[0] ?? "createImage"]]: model.id };
}

const TOOLS: { id: EditTool; label: string }[] = [
  { id: "instruct", label: msg("A parole") },
  { id: "inpaint", label: msg("Su una zona") },
  { id: "outpaint", label: msg("Allarga") },
  { id: "upscale", label: msg("Ingrandisci") },
];

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function EditSection({
  sectionRef,
  status,
  form,
  setForm,
  onSettings,
  onError,
  onChange,
}: {
  sectionRef: React.RefObject<HTMLElement | null>;
  status: MediaStatus;
  form: EditForm;
  setForm: (form: EditForm) => void;
  onSettings: (patch: Partial<MediaSettings>) => void;
  onError: (error: string | null) => void;
  onChange: () => void;
}) {
  const [url, setUrl] = useState<string | null>(null);
  const [natural, setNatural] = useState<[number, number] | null>(null);
  const [painted, setPainted] = useState(false);
  const [busy, setBusy] = useState(false);
  const maskRef = useRef<HTMLCanvasElement>(null);
  const update = (patch: Partial<EditForm>) => setForm({ ...form, ...patch });

  // L'immagine da modificare, letta dal nucleo (solo PNG e JPEG).
  useEffect(() => {
    setNatural(null);
    setPainted(false);
    if (!form.source) {
      setUrl(null);
      return;
    }
    let created: string | null = null;
    let cancelled = false;
    api
      .mediaSourceImage(form.source)
      .then((next) => {
        if (cancelled) {
          if (next) URL.revokeObjectURL(next);
          return;
        }
        created = next;
        setUrl(next);
      })
      .catch((e) => !cancelled && onError(String(e)));
    return () => {
      cancelled = true;
      if (created) URL.revokeObjectURL(created);
    };
  }, [form.source, onError]);

  const use = USE_OF[form.tool];
  const models = status.models.filter((m) => m.ready && canDo(m, use));
  const model = modelFor(status, use);

  if (status.active === null) {
    return (
      <section className="section" ref={sectionRef}>
        <h2>{t("Modifica")}</h2>
        <div className="estimate bad">{t("Per modificare immagini installa stable-diffusion.cpp (in fondo alla pagina) e scarica un modello.")}</div>
      </section>
    );
  }

  const pickSource = async () => {
    const picked = await open({
      title: t("Scegli l'immagine da modificare"),
      filters: [{ name: t("Immagini"), extensions: ["png", "jpg", "jpeg"] }],
    });
    if (typeof picked === "string") update({ source: picked, maskFile: null });
  };

  const [w, h] = natural ?? [0, 0];
  const e = form.expand;
  const expanded = natural ? [w + e.left + e.right, h + e.top + e.bottom] : null;
  const zoneReady = painted || form.maskFile !== null;
  const needsPrompt = form.tool === "instruct" || form.tool === "inpaint";
  const ready =
    model !== null &&
    form.source !== null &&
    natural !== null &&
    (!needsPrompt || form.prompt.trim() !== "") &&
    (form.tool !== "inpaint" || zoneReady) &&
    (form.tool !== "outpaint" || e.left + e.right + e.top + e.bottom > 0);

  const start = async () => {
    if (!model || !form.source) return;
    onError(null);
    setBusy(true);
    try {
      const maskPng = form.tool === "inpaint" && painted ? (maskRef.current?.toDataURL("image/png") ?? null) : null;
      const upscale = form.tool === "upscale";
      const request: ImageRequest = {
        model: model.id,
        prompt: upscale ? "" : form.prompt,
        negativePrompt: model.negative && !upscale ? form.negativePrompt : "",
        width: 0,
        height: 0,
        count: upscale ? 1 : form.count,
        seed: form.randomSeed || upscale ? null : form.seed,
        steps: null,
        cfg: null,
        initImage: null,
        strength: form.tool === "inpaint" ? form.strength : null,
        memory: "auto",
        mode: form.tool,
        sourceImage: form.source,
        maskPng,
        maskFile: maskPng ? null : form.tool === "inpaint" ? form.maskFile : null,
        expand: form.tool === "outpaint" ? form.expand : NO_EXPAND,
        scale: form.scale,
        loras: upscale ? [] : form.loras,
      };
      await api.startImageJob(request);
    } catch (err) {
      onError(String(err));
    }
    setBusy(false);
    onChange();
  };

  const useLabel: Record<ModelUse, string> = {
    createImage: t("per creare"),
    editImage: t("per modificare a parole"),
    inpaint: t("per rifare una zona"),
    upscale: t("per ingrandire"),
  };

  return (
    <section className="section" ref={sectionRef}>
      <h2>{t("Modifica")}</h2>
      <div className="field">
        <span className="row">
          <span>{t("Immagine da modificare")}</span>
          {form.source && <span className="mono">{fileName(form.source)}</span>}
          <button className="btn-link" onClick={pickSource}>
            {form.source ? t("Cambia…") : t("Scegli…")}
          </button>
          {natural && (
            <span className="dim">
              {w} × {h}
            </span>
          )}
        </span>
        {!form.source && <span className="dim note">{t("Oppure scegli un'immagine della galleria e premi Modifica.")}</span>}
      </div>

      <div className="field">
        <div className="segmented" role="tablist">
          {TOOLS.map((tool) => (
            <button key={tool.id} role="tab" aria-selected={form.tool === tool.id} className={form.tool === tool.id ? "active" : ""} onClick={() => update({ tool: tool.id })}>
              {t(tool.label)}
            </button>
          ))}
        </div>
      </div>

      {model === null ? (
        <div className="estimate bad">{t("Scarica un modello {use} (qui sotto, in Modelli).", { use: useLabel[use] })}</div>
      ) : (
        models.length > 1 && (
          <div className="field">
            <label htmlFor="edit-model">{t("Modello")}</label>
            <select
              id="edit-model"
              value={model.id}
              onChange={(ev) => onSettings({ [SETTING_OF[use]]: ev.target.value })}
            >
              {models.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.displayName}
                </option>
              ))}
            </select>
          </div>
        )
      )}

      {url && form.tool === "inpaint" && (
        <MaskPainter
          url={url}
          canvasRef={maskRef}
          onSize={(size) => setNatural(size)}
          onPainted={(any) => {
            setPainted(any);
            if (any && form.maskFile) update({ maskFile: null });
          }}
          previousZone={form.maskFile !== null}
        />
      )}
      {url && form.tool === "outpaint" && (
        <OutpaintPreview url={url} expand={form.expand} onSize={(size) => setNatural(size)} />
      )}
      {url && (form.tool === "instruct" || form.tool === "upscale") && (
        <img
          className="media-source"
          src={url}
          alt={t("Immagine da modificare")}
          onLoad={(ev) => setNatural([ev.currentTarget.naturalWidth, ev.currentTarget.naturalHeight])}
        />
      )}

      {form.tool === "outpaint" && natural && (
        <div className="field">
          <div className="row media-numbers">
            {(["left", "top", "right", "bottom"] as const).map((side) => (
              <div className="field" key={side}>
                <label htmlFor={`expand-${side}`}>
                  {side === "left" ? t("A sinistra") : side === "top" ? t("Sopra") : side === "right" ? t("A destra") : t("Sotto")}
                </label>
                <input
                  id={`expand-${side}`}
                  type="number"
                  min={0}
                  max={(side === "left" || side === "right" ? w : h) * 4}
                  step={16}
                  value={form.expand[side]}
                  onChange={(ev) => update({ expand: { ...form.expand, [side]: Math.max(0, Math.floor(Number(ev.target.value) || 0)) } })}
                />
              </div>
            ))}
          </div>
          <span className="row">
            <button className="btn-link" onClick={() => {
              const dx = Math.round(w / 4);
              const dy = Math.round(h / 4);
              update({ expand: { left: dx, top: dy, right: dx, bottom: dy } });
            }}>
              {t("Un quarto per lato")}
            </button>
            <button className="btn-link" onClick={() => {
              // Quadrata: si allarga il lato corto, metà per parte.
              const side = Math.max(w, h);
              const dx = Math.floor((side - w) / 2);
              const dy = Math.floor((side - h) / 2);
              update({ expand: { left: dx, top: dy, right: side - w - dx, bottom: side - h - dy } });
            }}>
              {t("Rendila quadrata")}
            </button>
            <button className="btn-link" onClick={() => update({ expand: NO_EXPAND })}>
              {t("Azzera")}
            </button>
            {expanded && <span className="dim">{t("Diventa {w} × {h} pixel.", { w: expanded[0], h: expanded[1] })}</span>}
          </span>
        </div>
      )}

      {form.tool === "upscale" && (
        <div className="field">
          <div className="segmented">
            {([2, 4] as const).map((scale) => (
              <button key={scale} className={form.scale === scale ? "active" : ""} onClick={() => update({ scale })}>
                ×{scale}
              </button>
            ))}
          </div>
          {natural && (
            <span className="dim note">
              {t("Diventa {w} × {h} pixel.", { w: w * form.scale, h: h * form.scale })}
              {form.scale === 2 && ` ${t("(il modello ingrandisce ×4, poi l'app la riduce a metà)")}`}
            </span>
          )}
        </div>
      )}

      {form.tool !== "upscale" && (
        <div className="field">
          <label htmlFor="edit-prompt">
            {form.tool === "instruct"
              ? t("Che cosa cambiare")
              : form.tool === "inpaint"
                ? t("Che cosa mettere nella zona dipinta")
                : t("Che cosa c'è nella parte nuova (facoltativo)")}
          </label>
          <textarea
            id="edit-prompt"
            rows={2}
            value={form.prompt}
            placeholder={
              form.tool === "instruct"
                ? t("Per esempio: rendila notturna, togli la persona a destra, in stile acquerello")
                : form.tool === "inpaint"
                  ? t("Per esempio: un vaso di fiori rossi")
                  : t("Per esempio: il resto della spiaggia al tramonto")
            }
            onChange={(ev) => update({ prompt: ev.target.value })}
          />
        </div>
      )}
      {model?.negative && form.tool !== "upscale" && (
        <div className="field">
          <label htmlFor="edit-negative">{t("Cosa evitare")}</label>
          <input id="edit-negative" value={form.negativePrompt} onChange={(ev) => update({ negativePrompt: ev.target.value })} />
        </div>
      )}
      {form.tool === "inpaint" && model && (
        <div className="field">
          <span className="row">
            <label htmlFor="edit-strength">{t("Quanto cambiare la zona")}</label>
            <input
              id="edit-strength"
              type="range"
              min={0.05}
              max={1}
              step={0.05}
              value={form.strength ?? model.maskStrength ?? 1}
              onChange={(ev) => update({ strength: Number(ev.target.value) })}
            />
            <span className="dim">{Math.round((form.strength ?? model.maskStrength ?? 1) * 100)}%</span>
          </span>
          <span className="dim note">{t("Al 100% la zona si rifà da capo; più in basso tiene forme e colori di prima.")}</span>
        </div>
      )}
      {form.tool !== "upscale" && (
        <>
          <div className="row media-numbers">
            <div className="field">
              <label htmlFor="edit-count">{t("Quante immagini")}</label>
              <input
                id="edit-count"
                type="number"
                min={1}
                max={100}
                value={form.count}
                onChange={(ev) => update({ count: Math.max(1, Number(ev.target.value) || 1) })}
              />
            </div>
          </div>
          <SeedField randomSeed={form.randomSeed} seed={form.seed} onChange={(patch) => update(patch)} />
          <LoraPicker loras={status.settings.loras} value={form.loras} onChange={(loras) => update({ loras })} />
        </>
      )}
      {form.tool === "instruct" && model && !model.reference && (
        <span className="dim note block">{t("Questo modello non riceve l'immagine come riferimento: il risultato può allontanarsi molto.")}</span>
      )}
      <div className="row">
        <button className="btn primary" disabled={!ready || busy} onClick={start}>
          {form.tool === "instruct"
            ? t("Modifica")
            : form.tool === "inpaint"
              ? t("Rifai la zona")
              : form.tool === "outpaint"
                ? t("Allarga")
                : t("Ingrandisci")}
        </button>
        {form.tool === "inpaint" && !zoneReady && natural && <span className="dim">{t("Dipingi sull'immagine la zona da rifare.")}</span>}
        {(form.tool === "inpaint" || form.tool === "outpaint") && (
          <span className="dim">{t("Il resto dell'immagine resta com'era, alla sua misura.")}</span>
        )}
      </div>
    </section>
  );
}

/** Seme casuale o fisso, come in "Crea". */
export function SeedField({
  randomSeed,
  seed,
  onChange,
}: {
  randomSeed: boolean;
  seed: number;
  onChange: (patch: { randomSeed?: boolean; seed?: number }) => void;
}) {
  return (
    <div className="field">
      <span className="row">
        <label className="check">
          <input type="radio" checked={randomSeed} onChange={() => onChange({ randomSeed: true })} />
          <span>{t("Seme casuale")}</span>
        </label>
        <label className="check">
          <input type="radio" checked={!randomSeed} onChange={() => onChange({ randomSeed: false })} />
          <span>{t("Seme fisso")}</span>
        </label>
        {!randomSeed && (
          <input
            type="number"
            aria-label={t("Seme")}
            min={0}
            max={4294967295}
            value={seed}
            onChange={(e) => onChange({ seed: Math.max(0, Math.floor(Number(e.target.value) || 0)) })}
          />
        )}
      </span>
      <span className="dim note">{t("Con lo stesso seme e le stesse impostazioni esce la stessa immagine.")}</span>
    </div>
  );
}

/** I LoRA aggiunti, ciascuno con il suo peso. */
export function LoraPicker({
  loras,
  value,
  onChange,
}: {
  loras: UserLora[];
  value: MediaLoraChoice[];
  onChange: (value: MediaLoraChoice[]) => void;
}) {
  if (loras.length === 0) return null;
  return (
    <div className="field">
      <span>{t("LoRA")}</span>
      {loras.map((lora) => {
        const chosen = value.find((v) => v.id === lora.id);
        return (
          <span className="row" key={lora.id}>
            <label className="check">
              <input
                type="checkbox"
                checked={chosen !== undefined}
                onChange={(e) => onChange(e.target.checked ? [...value, { id: lora.id, weight: 1 }] : value.filter((v) => v.id !== lora.id))}
              />
              <span>{lora.name}</span>
            </label>
            {chosen && (
              <input
                type="number"
                aria-label={t("Peso di {name}", { name: lora.name })}
                min={-4}
                max={4}
                step={0.05}
                value={chosen.weight}
                onChange={(e) => onChange(value.map((v) => (v.id === lora.id ? { ...v, weight: Number(e.target.value) || 0 } : v)))}
              />
            )}
          </span>
        );
      })}
      <span className="dim note">{t("Un LoRA funziona solo con la famiglia di modelli per cui è fatto (per esempio SDXL). Peso 1 = pieno effetto.")}</span>
    </div>
  );
}

/** L'immagine con sopra la zona da rifare, dipinta alla misura vera dell'immagine. */
function MaskPainter({
  url,
  canvasRef,
  onSize,
  onPainted,
  previousZone,
}: {
  url: string;
  canvasRef: React.RefObject<HTMLCanvasElement | null>;
  onSize: (size: [number, number]) => void;
  onPainted: (any: boolean) => void;
  previousZone: boolean;
}) {
  const [size, setSize] = useState<[number, number] | null>(null);
  const [brush, setBrush] = useState(6);
  const [erase, setErase] = useState(false);
  const last = useRef<[number, number] | null>(null);

  const point = (e: React.PointerEvent<HTMLCanvasElement>): [number, number] => {
    const canvas = e.currentTarget;
    const rect = canvas.getBoundingClientRect();
    return [((e.clientX - rect.left) * canvas.width) / rect.width, ((e.clientY - rect.top) * canvas.height) / rect.height];
  };

  const stroke = (canvas: HTMLCanvasElement, from: [number, number], to: [number, number]) => {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    // Il pennello si misura sul lato lungo: uguale su foto grandi e piccole.
    ctx.lineWidth = (Math.max(canvas.width, canvas.height) * brush) / 100;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.globalCompositeOperation = erase ? "destination-out" : "source-over";
    // Un colore pieno: il nucleo legge la zona dal canale più alto e dalla trasparenza.
    ctx.strokeStyle = "rgb(255, 0, 128)";
    ctx.beginPath();
    ctx.moveTo(from[0], from[1]);
    ctx.lineTo(to[0], to[1]);
    ctx.stroke();
  };

  const clear = () => {
    const canvas = canvasRef.current;
    canvas?.getContext("2d")?.clearRect(0, 0, canvas.width, canvas.height);
    onPainted(false);
  };

  return (
    <div className="field">
      <div className={size ? "media-canvas ready" : "media-canvas"} style={size ? fitted(size[0], size[1], `${size[0]}px`) : undefined}>
        <img
          src={url}
          alt={t("Immagine da modificare")}
          onLoad={(e) => {
            const next: [number, number] = [e.currentTarget.naturalWidth, e.currentTarget.naturalHeight];
            setSize(next);
            onSize(next);
          }}
        />
        {size && (
          <canvas
            ref={canvasRef}
            width={size[0]}
            height={size[1]}
            aria-label={t("Zona da rifare: dipingi con il mouse")}
            onPointerDown={(e) => {
              e.currentTarget.setPointerCapture(e.pointerId);
              const p = point(e);
              last.current = p;
              stroke(e.currentTarget, p, p);
            }}
            onPointerMove={(e) => {
              if (!last.current) return;
              const p = point(e);
              stroke(e.currentTarget, last.current, p);
              last.current = p;
            }}
            onPointerUp={() => {
              if (!last.current) return;
              last.current = null;
              onPainted(!erase || hasPaint(canvasRef.current));
            }}
            onPointerCancel={() => {
              last.current = null;
            }}
          />
        )}
      </div>
      <span className="row">
        <label htmlFor="mask-brush">{t("Pennello")}</label>
        <input id="mask-brush" type="range" min={1} max={25} value={brush} onChange={(e) => setBrush(Number(e.target.value))} />
        <label className="check">
          <input type="checkbox" checked={erase} onChange={(e) => setErase(e.target.checked)} />
          <span>{t("Gomma")}</span>
        </label>
        <button className="btn-link" onClick={clear}>
          {t("Cancella la zona")}
        </button>
      </span>
      {previousZone && <span className="dim note">{t("Si usa la zona del lavoro di prima; dipingine una nuova per cambiarla.")}</span>}
    </div>
  );
}

/**
 * La misura a schermo di un'immagine `w`×`h`: tutta la larghezza disponibile
 * (al massimo `maxWidth`) senza superare il 60% dell'altezza della finestra, e
 * sempre con le sue proporzioni, così la tela sopra coincide pixel per pixel.
 */
function fitted(w: number, h: number, maxWidth: string): React.CSSProperties {
  return { width: `min(100%, ${maxWidth}, calc(60vh * ${w / h}))`, aspectRatio: `${w} / ${h}` };
}

/** Se c'è ancora qualcosa di dipinto (dopo la gomma), guardando una copia piccola. */
function hasPaint(canvas: HTMLCanvasElement | null): boolean {
  if (!canvas) return false;
  const small = document.createElement("canvas");
  const scale = Math.min(1, 256 / Math.max(canvas.width, canvas.height));
  small.width = Math.max(1, Math.round(canvas.width * scale));
  small.height = Math.max(1, Math.round(canvas.height * scale));
  const ctx = small.getContext("2d");
  if (!ctx) return true;
  ctx.drawImage(canvas, 0, 0, small.width, small.height);
  const data = ctx.getImageData(0, 0, small.width, small.height).data;
  for (let i = 3; i < data.length; i += 4) if (data[i] > 0) return true;
  return false;
}

/** L'immagine dentro la tela allargata: la parte tratteggiata è quella nuova. */
function OutpaintPreview({
  url,
  expand,
  onSize,
}: {
  url: string;
  expand: Expand;
  onSize: (size: [number, number]) => void;
}) {
  const [size, setSize] = useState<[number, number] | null>(null);
  const [w, h] = size ?? [1, 1];
  const total = [w + expand.left + expand.right, h + expand.top + expand.bottom];
  return (
    <div className="field">
      <div className="media-outpaint" style={fitted(total[0], total[1], "480px")}>
        <img
          src={url}
          alt={t("Immagine da modificare")}
          style={{
            left: `${(expand.left / total[0]) * 100}%`,
            top: `${(expand.top / total[1]) * 100}%`,
            width: `${(w / total[0]) * 100}%`,
            height: `${(h / total[1]) * 100}%`,
          }}
          onLoad={(e) => {
            const next: [number, number] = [e.currentTarget.naturalWidth, e.currentTarget.naturalHeight];
            setSize(next);
            onSize(next);
          }}
        />
      </div>
    </div>
  );
}

// ── Modelli e LoRA aggiunti ──────────────────────────────────────────────

const KIND_LABEL: Record<UserModelKind, string> = {
  sd1: msg("Stable Diffusion 1.x (un file)"),
  sdxl: msg("SDXL o derivato (un file)"),
  variant: msg("Variante di un modello del catalogo"),
};

/** "Aggiungi un modello…" e i LoRA. */
export function UserFilesSection({
  status,
  act,
}: {
  status: MediaStatus;
  act: (action: () => Promise<unknown>) => Promise<void>;
}) {
  const [adding, setAdding] = useState<{ path: string; kind: UserModelKind; base: string; name: string } | null>(null);
  const [working, setWorking] = useState(false);
  const bases = status.models.filter((m) => !m.user && m.uses.some((u) => u === "createImage" || u === "editImage"));

  const pickModel = async () => {
    const picked = await open({
      title: t("Scegli il file del modello"),
      filters: [{ name: t("Modelli"), extensions: ["safetensors", "gguf", "ckpt", "sft"] }],
    });
    if (typeof picked !== "string") return;
    const name = fileName(picked).replace(/\.[^.]+$/, "");
    setAdding({ path: picked, kind: "sdxl", base: bases[0]?.id ?? "", name });
  };

  const addModel = async () => {
    if (!adding) return;
    setWorking(true);
    await act(() => api.addMediaModel(adding.path, adding.kind, adding.kind === "variant" ? adding.base : null, adding.name));
    setWorking(false);
    setAdding(null);
  };

  const pickLora = async () => {
    const picked = await open({
      title: t("Scegli il file del LoRA"),
      filters: [{ name: t("LoRA"), extensions: ["safetensors", "gguf", "ckpt", "pt"] }],
    });
    if (typeof picked !== "string") return;
    setWorking(true);
    await act(() => api.addMediaLora(picked, fileName(picked).replace(/\.[^.]+$/, "")));
    setWorking(false);
  };

  const removeLora = async (lora: UserLora) => {
    if (await confirmAction(t("Togliere il LoRA {name}? La sua copia nella cartella dei modelli viene cancellata; il file che avevi scelto resta.", { name: lora.name }))) {
      act(() => api.removeMediaLora(lora.id));
    }
  };

  return (
    <>
      <div className="field">
        {!adding ? (
          <span className="row">
            <button className="btn" disabled={working} onClick={pickModel}>
              {t("Aggiungi un modello…")}
            </button>
            <span className="dim note">{t("Un file .safetensors o .gguf scaricato da te (per esempio da Civitai o Hugging Face).")}</span>
          </span>
        ) : (
          <div className="estimate">
            <span className="mono block">{adding.path}</span>
            <div className="field">
              <label htmlFor="user-model-name">{t("Nome")}</label>
              <input id="user-model-name" value={adding.name} onChange={(e) => setAdding({ ...adding, name: e.target.value })} />
            </div>
            <div className="field">
              <label htmlFor="user-model-kind">{t("Che modello è")}</label>
              <select id="user-model-kind" value={adding.kind} onChange={(e) => setAdding({ ...adding, kind: e.target.value as UserModelKind })}>
                {(Object.keys(KIND_LABEL) as UserModelKind[]).map((kind) => (
                  <option key={kind} value={kind}>
                    {t(KIND_LABEL[kind])}
                  </option>
                ))}
              </select>
            </div>
            {adding.kind === "variant" && (
              <div className="field">
                <label htmlFor="user-model-base">{t("Di quale modello è una variante")}</label>
                <select id="user-model-base" value={adding.base} onChange={(e) => setAdding({ ...adding, base: e.target.value })}>
                  {bases.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.displayName}
                      {m.ready ? "" : ` — ${t("da scaricare")}`}
                    </option>
                  ))}
                </select>
                <span className="dim note">{t("Il file sostituisce il modello di diffusione; encoder e VAE vengono da quello scelto, che va scaricato.")}</span>
              </div>
            )}
            <span className="row">
              <button className="btn primary" disabled={working || adding.name.trim() === "" || (adding.kind === "variant" && !adding.base)} onClick={addModel}>
                {working ? t("Aggiunta…") : t("Aggiungi")}
              </button>
              <button className="btn-link" disabled={working} onClick={() => setAdding(null)}>
                {t("Annulla")}
              </button>
            </span>
            <span className="dim note block">
              {t("Il file entra nella cartella dei modelli con un collegamento, senza occupare altro spazio; se sta su un altro disco si copia. La licenza è quella di chi l'ha pubblicato.")}
            </span>
          </div>
        )}
      </div>

      <h3>{t("LoRA")}</h3>
      {status.settings.loras.length === 0 && <p className="dim note">{t("Un LoRA aggiunge uno stile o un soggetto a un modello: aggiungine uno e sceglilo in Crea o in Modifica.")}</p>}
      <div className="engine-list">
        {status.settings.loras.map((lora) => (
          <div className="folder" key={lora.id}>
            <span>
              <strong>{lora.name}</strong>
              <span className="dim"> · {size(lora.size)}</span>
              <span className="dim mono block">{lora.file}</span>
            </span>
            <button className="btn-link" onClick={() => removeLora(lora)}>
              {t("Togli")}
            </button>
          </div>
        ))}
      </div>
      <span className="row">
        <button className="btn" disabled={working} onClick={pickLora}>
          {t("Aggiungi un LoRA…")}
        </button>
      </span>
    </>
  );
}
