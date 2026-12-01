// Le pose di un personaggio VRM (ADR 0033, fase 5), senza three.js: per ogni
// stato del companion la posa del corpo, le espressioni e dove guarda.
// Gli angoli sono in radianti sulle ossa "normalizzate" di three-vrm, con il
// personaggio rivolto verso chi guarda (+Z) e la sua sinistra verso +X.
// Tutto qui è calcolo puro, per poterlo provare.

export type Vec3 = [number, number, number];

export const BONES = [
  "hips",
  "spine",
  "chest",
  "neck",
  "head",
  "leftUpperArm",
  "rightUpperArm",
  "leftLowerArm",
  "rightLowerArm",
  "leftHand",
  "rightHand",
  "leftUpperLeg",
  "rightUpperLeg",
  "leftLowerLeg",
  "rightLowerLeg",
  "leftFoot",
  "rightFoot",
] as const;

export type BoneName = (typeof BONES)[number];

/** Dove guarda: il mouse, chi guarda (la camera), in alto, davanti a sé, o a occhi chiusi. */
export type Look = "cursor" | "camera" | "up" | "ahead" | "closed";

export type Pose = {
  bones: Partial<Record<BoneName, Vec3>>;
  /** Quanto si abbassa il bacino, in frazioni della sua altezza (seduto ≈ 0,7). */
  drop: number;
  /** Rotazione di tutto il corpo intorno all'asse verticale. */
  yaw: number;
  look: Look;
  /** Secondi di un respiro. */
  breath: number;
  /** Peso delle espressioni dello stato (oltre a bocca e palpebre). */
  expressions: Record<string, number>;
  /** Cammina (gambe e braccia si muovono a tempo). */
  walking: boolean;
  /** Dondola appeso (trascinato). */
  dangling: boolean;
  /** Saltella contento. */
  bouncing: boolean;
  /** Saluta con la mano destra alzata (fase 4). */
  waving: boolean;
  /** Ogni tanto si stiracchia (annoiato). */
  stretching: boolean;
};

/** Braccia lungo i fianchi: `down` è quanto scendono dal T, `forward` in avanti, `elbow` il gomito. */
function arms(down: number, forward = 0, elbow = 0.25): Partial<Record<BoneName, Vec3>> {
  return {
    leftUpperArm: [-forward, 0, -down],
    rightUpperArm: [-forward, 0, down],
    leftLowerArm: [0, -elbow, 0],
    rightLowerArm: [0, elbow, 0],
  };
}

/** Le gambe: `thigh` negativo porta le cosce in avanti, `knee` positivo piega il ginocchio. */
function legs(thigh: number, knee: number): Partial<Record<BoneName, Vec3>> {
  return {
    leftUpperLeg: [thigh, 0, 0],
    rightUpperLeg: [thigh, 0, 0],
    leftLowerLeg: [knee, 0, 0],
    rightLowerLeg: [knee, 0, 0],
  };
}

const REST = arms(1.2);
/**
 * Seduto per terra con le ginocchia su e le mani sulle ginocchia: visto di
 * fronte resta tutto nella finestra (con le gambe distese in avanti i piedi
 * uscirebbero verso chi guarda).
 */
const SITTING = { ...arms(1.25, 0.65, 0.55), ...legs(-2.0, 1.7), spine: [0.08, 0, 0] as Vec3 };
/** Quanto si abbassa il bacino da seduto (vedi `Pose.drop`). */
const SIT_DROP = 0.72;

const BASE: Pose = {
  bones: REST,
  drop: 0,
  yaw: 0,
  look: "cursor",
  breath: 3.6,
  expressions: {},
  walking: false,
  dangling: false,
  bouncing: false,
  waving: false,
  stretching: false,
};

/** Le emozioni di sempre: lo stato e l'espressione VRM con lo stesso nome. */
export const BASE_EMOTIONS = ["happy", "sad", "surprised"];

/** Quando un modello non ha l'espressione di un'emozione, una vicina. */
const EXPRESSION_FALLBACK: Record<string, [string, number][]> = {
  happy: [["relaxed", 1]],
  surprised: [["oh", 0.6]],
  sad: [],
  angry: [],
  relaxed: [["happy", 0.5]],
};

/**
 * L'espressione con cui mostrare un'emozione: quella scelta nel pacchetto,
 * altrimenti quella con lo stesso nome se il modello ce l'ha, altrimenti
 * una vicina. `has` dice se il modello ha un'espressione.
 */
export function emotionExpression(
  emotion: string,
  chosen: Record<string, string>,
  has: (name: string) => boolean,
): Record<string, number> {
  const name = chosen[emotion] ?? emotion;
  if (has(name)) return { [name]: 1 };
  for (const [fallback, weight] of EXPRESSION_FALLBACK[emotion] ?? []) {
    if (has(fallback)) return { [fallback]: weight };
  }
  return {};
}

/**
 * La posa di uno stato del companion. `direction` è il verso del cammino
 * (-1 sinistra, 1 destra); `expression` dà le espressioni di un'emozione.
 */
export function poseFor(
  state: string,
  direction: number,
  expression: (emotion: string) => Record<string, number>,
): Pose {
  switch (state) {
    case "walk":
      // Si gira verso dove va, ma non di profilo: si vede ancora il viso.
      return { ...BASE, yaw: direction * 1.05, look: "ahead", walking: true };
    case "sit":
      return { ...BASE, bones: SITTING, drop: SIT_DROP };
    case "bored":
      return {
        ...BASE,
        bones: { ...SITTING, head: [0.12, 0, 0.28], neck: [0.05, 0, 0.08] },
        drop: SIT_DROP,
        breath: 4.5,
        look: "ahead",
        expressions: expression("relaxed"),
        stretching: true,
      };
    case "sleep":
      return {
        ...BASE,
        bones: { ...SITTING, spine: [0.18, 0, 0], head: [0.42, 0, 0.18], neck: [0.12, 0, 0] },
        drop: SIT_DROP,
        breath: 5.5,
        look: "closed",
        expressions: expression("relaxed"),
      };
    case "drag":
      return {
        ...BASE,
        bones: { ...arms(0.55, 0.15, 0.3), ...legs(-0.1, 0.35) },
        look: "camera",
        dangling: true,
        expressions: expression("surprised"),
      };
    case "listen":
      return {
        ...BASE,
        bones: { ...REST, spine: [0.05, 0, 0], head: [0.04, 0, 0.16] },
        look: "camera",
      };
    case "think":
      return {
        ...BASE,
        bones: { ...arms(1.15, 0.2, 0.5), neck: [-0.06, 0, -0.08], head: [-0.14, 0.12, -0.2] },
        look: "up",
        breath: 4.2,
      };
    case "talk":
    case "mouthOpen":
    case "mouthClosed":
      return { ...BASE, look: "camera" };
    case "noLook":
      // Gira la testa e chiude gli occhi: non guarda lo schermo.
      return {
        ...BASE,
        bones: { ...REST, neck: [0, 0.3, 0], head: [0.1, 0.45, 0] },
        look: "closed",
      };
    case "wave":
      // Il braccio destro alzato e piegato: la mano saluta (fase 4).
      return {
        ...BASE,
        bones: { ...REST, rightUpperArm: [-0.2, 0, -1.15], rightLowerArm: [0, 1.2, 0], head: [0, 0, 0.08] },
        look: "camera",
        waving: true,
        expressions: expression("happy"),
      };
    case "pat":
      // Una carezza sulla testa: chiude gli occhi contento e inclina la testa.
      return {
        ...BASE,
        bones: { ...arms(1.1, 0.15, 0.4), neck: [0.06, 0, 0.1], head: [0.1, 0, 0.22] },
        look: "closed",
        bouncing: true,
        expressions: expression("happy"),
      };
    case "happy":
      return { ...BASE, bones: arms(1.0, 0.1, 0.35), look: "camera", bouncing: true, expressions: expression("happy") };
    case "sad":
      return {
        ...BASE,
        bones: { ...arms(1.3, 0.1, 0.15), spine: [0.08, 0, 0], head: [0.28, 0, 0] },
        breath: 4.8,
        look: "ahead",
        expressions: expression("sad"),
      };
    case "surprised":
      return {
        ...BASE,
        bones: { ...arms(0.85, 0.3, 0.6), spine: [-0.08, 0, 0], head: [-0.06, 0, 0] },
        look: "camera",
        // Un'espressione mista: sorpreso, con un filo di contento.
        expressions: { ...scaled(expression("happy"), 0.25), ...expression("surprised") },
      };
    case "idle":
      return BASE;
    default:
      // Un'emozione in più del personaggio.
      return { ...BASE, look: "camera", expressions: expression(state) };
  }
}

/** Le espressioni con un peso ridotto, per mescolarle. */
function scaled(expressions: Record<string, number>, factor: number): Record<string, number> {
  return Object.fromEntries(Object.entries(expressions).map(([name, weight]) => [name, weight * factor]));
}

/** Avvicina `current` a `target` in modo dolce, indipendente dai fotogrammi. */
export function approach(current: number, target: number, rate: number, dt: number): number {
  return current + (target - current) * (1 - Math.exp(-rate * dt));
}

/** Quanto aprire la bocca per un volume dell'audio (0–1). */
export function mouthOpening(level: number): number {
  return Math.max(0, Math.min(1, (level - 0.012) * 9));
}

/** Le vocali per la bocca, con quanto spesso usarle. */
const VOWELS: [string, number][] = [
  ["aa", 0.4],
  ["oh", 0.2],
  ["ee", 0.15],
  ["ih", 0.15],
  ["ou", 0.1],
];

/** Una vocale a caso, per una bocca che non sembri sempre uguale. */
export function pickVowel(random: number): string {
  let sum = 0;
  for (const [vowel, weight] of VOWELS) {
    sum += weight;
    if (random < sum) return vowel;
  }
  return "aa";
}

export const MOUTH_EXPRESSIONS = VOWELS.map(([vowel]) => vowel);

/**
 * Quanto girare testa e collo verso un punto: `dx`, `dy`, `dz` vanno dalla
 * testa al punto. Restituisce [beccheggio, imbardata] già limitati; il
 * beccheggio è positivo verso il basso, come le ossa.
 */
export function headTurn(dx: number, dy: number, dz: number): [number, number] {
  const yaw = Math.atan2(dx, Math.max(0.05, dz));
  const pitch = -Math.atan2(dy, Math.max(0.05, Math.hypot(dx, dz)));
  const clamp = (v: number, limit: number) => Math.max(-limit, Math.min(limit, v));
  return [clamp(pitch, 0.4), clamp(yaw, 0.7)];
}
