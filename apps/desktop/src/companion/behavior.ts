// Il comportamento del companion senza finestra: quale stato mostrare,
// quando camminare, sedersi, annoiarsi e dormire, dove sta il "pavimento".
// Tutto qui è calcolo puro, per poterlo provare.

import type { AvatarImages, Facing, Ground } from "./api";

/** Lo stato da usare quando il personaggio non ha un'immagine per `state` (come nel nucleo). */
export function fallback(state: string): string | null {
  if (state === "idle") return null;
  if (state === "bored" || SEATS.includes(state)) return state === "sit" ? "idle" : "sit";
  if (state === "drag") return "surprised";
  if (state === "point") return "talk";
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

/** I modi di stare seduti (gli stati), con quanto spesso sceglierli. «Seduto
 * di lato a guardarti» è il più frequente; «sit» resta l'ultimo, quello di sempre. */
const SEAT_WEIGHTS: [string, number][] = [
  ["sitWatch", 0.35],
  ["sitSide", 0.2],
  ["sitCross", 0.15],
  ["sitHug", 0.1],
  ["sit", 0.2],
];
export const SEATS = SEAT_WEIGHTS.map(([seat]) => seat);

/** Un modo di sedersi, con `random` in [0, 1). */
export function pickSeat(random: number): string {
  let sum = 0;
  for (const [seat, weight] of SEAT_WEIGHTS) {
    sum += weight;
    if (random < sum) return seat;
  }
  return "sit";
}

/** Lo stato "di fondo" del companion, deciso ogni secondo. */
export type Mood = {
  /** Secondi passati senza camminare né essere toccato. */
  calm: number;
  /** Secondi di cammino rimasti; 0 = fermo. */
  walking: number;
  direction: number;
  sleeping: boolean;
  /** Come sta seduto, quando si siede (uno di `SEATS`). */
  seat: string;
  /** Il passo di questa camminata: 1 = normale, un po' più lento o svelto. */
  pace: number;
};

export const START_MOOD: Mood = { calm: 0, walking: 0, direction: 1, sleeping: false, seat: "sit", pace: 1 };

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
/** Ogni quanto, seduto, cambia posizione. */
const SEAT_CHANGE = 100;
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
    const pace = 0.85 + random() * 0.3;
    return { mood: { ...mood, walking: seconds, direction, pace, calm: 0 }, wokeUp: false };
  }
  const calm = mood.calm + 1;
  // Si siede in un modo a caso, e ogni tanto si risistema.
  if (calm === SIT_AFTER || (calm > SIT_AFTER && (calm - SIT_AFTER) % SEAT_CHANGE === 0)) {
    let seat = pickSeat(random());
    if (seat === mood.seat && calm > SIT_AFTER) seat = pickSeat(random());
    return { mood: { ...mood, calm, seat }, wokeUp: false };
  }
  return { mood: { ...mood, calm }, wokeUp: false };
}

/** Lo stato da disegnare per un umore (senza gli stati di un momento, come "felice"). */
export function moodState(mood: Mood): string {
  if (mood.sleeping) return "sleep";
  if (mood.walking > 0) return "walk";
  if (mood.calm >= BORED_AFTER && Math.floor(mood.calm / 20) % 3 === 0) return "bored";
  if (mood.calm >= SIT_AFTER) return mood.seat;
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

/** Un gesto chiesto dal modello con un segno nella risposta. `at` è il punto
 * da indicare in percentuale di quello che ha visto (0–100), se l'ha detto. */
export type Gesture = { kind: "wave" } | { kind: "point"; at: [number, number] | null };

const GESTURE_TAGS: Record<string, Gesture["kind"]> = {
  saluta: "wave",
  wave: "wave",
  indica: "point",
  point: "point",
};

/**
 * Toglie dal testo i segni dei gesti (`[saluta]`, `[indica]`, `[indica:30,60]`
 * e gli stessi in inglese) e restituisce il primo trovato.
 */
export function takeGesture(text: string): { text: string; gesture: Gesture | null } {
  let gesture: Gesture | null = null;
  const cleaned = text.replace(
    /\[(\p{L}{2,10})(?:\s*:\s*(\d{1,3}(?:\.\d+)?)\s*[,;]\s*(\d{1,3}(?:\.\d+)?)\s*%?)?\]\s?/gu,
    (whole, name: string, x?: string, y?: string) => {
      const kind = GESTURE_TAGS[name.toLowerCase()];
      if (!kind) return whole;
      if (!gesture) {
        const clamp = (v: string) => Math.max(0, Math.min(100, Number(v)));
        gesture = kind === "wave" ? { kind } : { kind, at: x && y ? [clamp(x), clamp(y)] : null };
      }
      return "";
    },
  );
  return { text: cleaned, gesture };
}

/** Mentre la risposta arriva: un segno non ancora chiuso alla fine (`[indi`) non si mostra. */
export function withoutOpenTag(text: string): string {
  return text.replace(/\[[^\]\n]{0,24}$/u, "");
}

/** Le parole con cui si saluta (all'inizio del messaggio), anche per andarsene. */
const GREETINGS = [
  "ciao",
  "salve",
  "buongiorno",
  "buon giorno",
  "buonasera",
  "buona sera",
  "buon pomeriggio",
  "buonanotte",
  "buona notte",
  "bentrovat",
  "bentornat",
  "eccomi",
  "rieccomi",
  "arrivederci",
  "a dopo",
  "a domani",
  "ehi",
  "ehilà",
  "hey",
  "hi",
  "hello",
  "hiya",
  "howdy",
  "good morning",
  "good afternoon",
  "good evening",
  "good night",
  "goodnight",
  "bye",
  "goodbye",
  "see you",
  "hola",
  "yo",
];

/** Il messaggio comincia con un saluto ("Ciao!", "buongiorno Pino", "hey there"). */
export function isGreeting(message: string): boolean {
  const text = message
    .toLowerCase()
    .normalize("NFC")
    .replace(/[^\p{L}\s']/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
  return GREETINGS.some((g) => {
    if (!text.startsWith(g)) return false;
    // Una parola intera (o le forme con finale diversa: bentornato/a), non "hint" o "yoga".
    const next = text.charAt(g.length);
    return next === "" || next === " " || next === "'" || g.endsWith("t") || /^[o]+$/.test(text.slice(g.length).split(" ")[0]);
  });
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
