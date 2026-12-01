// Il comportamento del companion senza finestra: quale stato mostrare,
// quando camminare, sedersi, annoiarsi e dormire, dove sta il "pavimento".
// Tutto qui è calcolo puro, per poterlo provare.

import type { AvatarImages, Facing, Ground } from "./api";

/** Lo stato da usare quando il personaggio non ha un'immagine per `state` (come nel nucleo). */
export function fallback(state: string): string | null {
  if (state === "idle") return null;
  if (state === "bored") return "sit";
  if (state === "drag") return "surprised";
  if (state === "wave" || state === "pat") return "happy";
  return "idle";
}

/** L'immagine di uno stato, seguendo i ripieghi fino a `idle`. */
export function imageFor(avatar: AvatarImages, state: string): string | undefined {
  let current: string | null = state;
  while (current) {
    const image = avatar.emotions[current] ?? avatar.states[current];
    if (image) return image;
    current = fallback(current);
  }
  return avatar.states.idle;
}

/** Va specchiata l'immagine mentre cammina verso `direction` (-1 sinistra, 1 destra)? */
export function mirrored(facing: Facing, direction: number): boolean {
  if (facing === "right") return direction < 0;
  if (facing === "left") return direction > 0;
  return false;
}

/** Quanto può stare lontano dal bordo basso per contare "a terra" (pixel logici). */
const GROUND_SNAP = 48;

/** La finestra poggia sul bordo basso dell'area di lavoro (sopra la barra delle applicazioni)? */
export function onGround(g: Ground): boolean {
  const bottom = g.workY + g.workHeight;
  return Math.abs(g.windowY + g.windowHeight - bottom) <= GROUND_SNAP * g.scaleFactor;
}

/** La `y` della finestra appoggiata sul bordo basso. */
export function groundY(g: Ground): number {
  return g.workY + g.workHeight - g.windowHeight;
}

/**
 * Fin dove può camminare la finestra: il personaggio (largo `characterWidth`
 * pixel fisici, al centro della finestra) resta tutto sullo schermo.
 */
export function walkBounds(g: Ground, characterWidth: number): [number, number] {
  const margin = Math.max(0, (g.windowWidth - characterWidth) / 2);
  return [g.workX - margin, g.workX + g.workWidth - g.windowWidth + margin];
}

/** Un passo: la nuova `x` e la direzione (che si inverte al bordo). */
export function step(x: number, direction: number, dx: number, bounds: [number, number]): { x: number; direction: number } {
  const next = x + direction * dx;
  if (next <= bounds[0]) return { x: bounds[0], direction: 1 };
  if (next >= bounds[1]) return { x: bounds[1], direction: -1 };
  return { x: next, direction };
}

/** Lo stato "di fondo" del companion, deciso ogni secondo. */
export type Mood = {
  /** Secondi passati senza camminare né essere toccato. */
  calm: number;
  /** Secondi di cammino rimasti; 0 = fermo. */
  walking: number;
  direction: number;
  sleeping: boolean;
};

export const START_MOOD: Mood = { calm: 0, walking: 0, direction: 1, sleeping: false };

export type Context = {
  walk: boolean;
  grounded: boolean;
  /** Secondi senza mouse e tastiera nel sistema. */
  idleSeconds: number;
  /** Minuti prima di dormire; 0 = mai. */
  sleepAfterMinutes: number;
};

/** Dopo quanto tempo calmo si siede e si annoia. */
const SIT_AFTER = 90;
const BORED_AFTER = 240;
/** Ogni secondo, la probabilità di mettersi a camminare (finché non è pigro). */
const WALK_CHANCE = 1 / 20;

/**
 * Un secondo di vita del companion. `random` restituisce numeri in [0, 1).
 * Restituisce il nuovo umore e se si è appena svegliato.
 */
export function tick(mood: Mood, ctx: Context, random: () => number): { mood: Mood; wokeUp: boolean } {
  const sleepy = ctx.sleepAfterMinutes > 0 && ctx.idleSeconds >= ctx.sleepAfterMinutes * 60;
  if (sleepy) return { mood: { ...mood, sleeping: true, walking: 0 }, wokeUp: false };
  if (mood.sleeping) return { mood: { ...START_MOOD, direction: mood.direction }, wokeUp: true };

  if (mood.walking > 0) {
    const walking = ctx.walk && ctx.grounded ? mood.walking - 1 : 0;
    return { mood: { ...mood, walking, calm: 0 }, wokeUp: false };
  }
  if (ctx.walk && ctx.grounded && mood.calm < SIT_AFTER * 2 && random() < WALK_CHANCE) {
    const seconds = 3 + Math.floor(random() * 6);
    const direction = random() < 0.5 ? -1 : 1;
    return { mood: { ...mood, walking: seconds, direction, calm: 0 }, wokeUp: false };
  }
  return { mood: { ...mood, calm: mood.calm + 1 }, wokeUp: false };
}

/** Lo stato da disegnare per un umore (senza gli stati di un momento, come "felice"). */
export function moodState(mood: Mood): string {
  if (mood.sleeping) return "sleep";
  if (mood.walking > 0) return "walk";
  if (mood.calm >= BORED_AFTER && Math.floor(mood.calm / 20) % 3 === 0) return "bored";
  if (mood.calm >= SIT_AFTER) return "sit";
  return "idle";
}

// ── Le risposte del modello ─────────────────────────────────────────────

/** I segni delle emozioni di sempre, in italiano e in inglese, e lo stato che disegnano. */
const EMOTION_TAGS: Record<string, string> = {
  felice: "happy",
  happy: "happy",
  triste: "sad",
  sad: "sad",
  sorpreso: "surprised",
  sorpresa: "surprised",
  surprised: "surprised",
};

/**
 * Toglie dal testo i segni delle emozioni (`[felice]`, o una delle emozioni
 * in più del personaggio) e restituisce l'ultima trovata, come stato da
 * disegnare. Le parentesi quadre che non sono emozioni restano.
 */
export function takeEmotion(text: string, extra: string[]): { text: string; emotion: string | null } {
  let emotion: string | null = null;
  const cleaned = text.replace(/\[([\p{L}\p{N}_-]{1,24})\]\s?/gu, (whole, name: string) => {
    const key = name.toLowerCase();
    const state = EMOTION_TAGS[key] ?? extra.find((e) => e.toLowerCase() === key);
    if (!state) return whole;
    emotion = state;
    return "";
  });
  return { text: cleaned, emotion };
}

/** Il testo per il fumetto: il Markdown più evidente diventa testo semplice. */
export function bubbleText(markdown: string): string {
  return markdown
    .replace(/```[\s\S]*?(```|$)/g, "…")
    .replace(/^#{1,6}\s+/gm, "")
    .replace(/\*\*(.+?)\*\*/g, "$1")
    .replace(/__(.+?)__/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\[([^\]]+)\]\((?:[^)]+)\)/g, "$1")
    .trim();
}

/** La bocca è aperta con questo volume dell'audio (0–1). */
export const MOUTH_OPEN_LEVEL = 0.035;
