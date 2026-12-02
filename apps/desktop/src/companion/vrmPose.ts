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
  // Le dita (se il modello le ha): mani un po' chiuse a riposo, l'indice teso per indicare.
  "leftIndexProximal",
  "leftIndexIntermediate",
  "leftMiddleProximal",
  "leftMiddleIntermediate",
  "leftRingProximal",
  "leftRingIntermediate",
  "leftLittleProximal",
  "leftLittleIntermediate",
  "rightIndexProximal",
  "rightIndexIntermediate",
  "rightMiddleProximal",
  "rightMiddleIntermediate",
  "rightRingProximal",
  "rightRingIntermediate",
  "rightLittleProximal",
  "rightLittleIntermediate",
] as const;

export type BoneName = (typeof BONES)[number];

/** Dove guarda: il mouse, chi guarda (la camera), in alto, davanti a sé, a
 * occhi chiusi, o il punto che indica. */
export type Look = "cursor" | "camera" | "up" | "ahead" | "closed" | "point";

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
  /** Indica con il braccio da questa parte (1 = a destra dello schermo, -1 a
   * sinistra); 0 = non indica. L'angolo del braccio lo calcola chi disegna. */
  pointing: number;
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

/** Le dita: `curl` le chiude verso il palmo; con `index` l'indice resta teso. */
function fingers(side: "left" | "right", curl: number, index = false): Partial<Record<BoneName, Vec3>> {
  // Con il palmo in giù (posa a T), chiudere le dita è una rotazione su z,
  // di verso opposto per le due mani.
  const z = side === "left" ? -curl : curl;
  const out: Partial<Record<BoneName, Vec3>> = {};
  for (const finger of ["Index", "Middle", "Ring", "Little"]) {
    const bend = index && finger === "Index" ? 0 : 1;
    out[`${side}${finger}Proximal` as BoneName] = [0, 0, z * bend];
    out[`${side}${finger}Intermediate` as BoneName] = [0, 0, z * bend * 1.2];
  }
  return out;
}

/** Mani rilassate: le dita appena piegate, non tese come un manichino. */
const HANDS = { ...fingers("left", 0.25), ...fingers("right", 0.25) };

/** Scambia destra e sinistra di una posa (le rotazioni su y e z cambiano verso). */
export function mirror(bones: Partial<Record<BoneName, Vec3>>): Partial<Record<BoneName, Vec3>> {
  const out: Partial<Record<BoneName, Vec3>> = {};
  for (const [name, [x, y, z]] of Object.entries(bones) as [BoneName, Vec3][]) {
    const other = (
      name.startsWith("left") ? "right" + name.slice(4) : name.startsWith("right") ? "left" + name.slice(5) : name
    ) as BoneName;
    out[other] = [x, -y, -z];
  }
  return out;
}

const REST = { ...arms(1.2), ...HANDS };
/**
 * Seduto per terra con le ginocchia su e le mani sulle ginocchia: visto di
 * fronte resta tutto nella finestra (con le gambe distese in avanti i piedi
 * uscirebbero verso chi guarda).
 */
const SITTING = { ...HANDS, ...arms(1.25, 0.65, 0.55), ...legs(-2.0, 1.7), spine: [0.08, 0, 0] as Vec3 };
/**
 * Seduto di lato, appoggiato all'indietro sulle mani: si gira verso il
 * centro dello schermo e guarda quello che fai (lo sguardo segue il mouse).
 */
const SITTING_BACK = {
  ...HANDS,
  ...arms(1.35, -0.55, 0.05),
  ...legs(-1.75, 1.35),
  spine: [-0.12, 0, 0] as Vec3,
  chest: [-0.04, 0, 0] as Vec3,
};
/** A gambe incrociate: cosce in avanti e aperte, ginocchia piegate verso il centro, mani in grembo. */
const CROSS_LEGGED = {
  ...HANDS,
  ...arms(1.2, 0.55, 0.75),
  leftUpperLeg: [-1.45, 0, 0.85] as Vec3,
  rightUpperLeg: [-1.45, 0, -0.85] as Vec3,
  leftLowerLeg: [2.35, 0, 0] as Vec3,
  rightLowerLeg: [2.35, 0, 0] as Vec3,
  spine: [0.1, 0, 0] as Vec3,
};
/**
 * Seduto su un fianco: le gambe piegate tutte e due verso la sua sinistra,
 * il peso sulla mano destra appoggiata a terra; la sinistra in grembo.
 */
const SIDE_SIT = {
  ...HANDS,
  leftUpperLeg: [-1.35, 0, 0.55] as Vec3,
  rightUpperLeg: [-1.35, 0, 0.5] as Vec3,
  leftLowerLeg: [2.2, 0, 0] as Vec3,
  rightLowerLeg: [2.3, 0, 0] as Vec3,
  rightUpperArm: [0.1, 0, 0.95] as Vec3,
  rightLowerArm: [0, 0.05, 0] as Vec3,
  leftUpperArm: [-0.6, 0, -1.2] as Vec3,
  leftLowerArm: [0, -0.7, 0] as Vec3,
  hips: [0, 0, -0.08] as Vec3,
  spine: [0.05, 0, 0.14] as Vec3,
  neck: [0, 0, -0.08] as Vec3,
};
/** Abbraccia le ginocchia, il mento appoggiato sopra. */
const HUGGING = {
  ...fingers("left", 0.6),
  ...fingers("right", 0.6),
  ...arms(1.0, 1.15, 1.25),
  ...legs(-2.25, 2.05),
  spine: [0.32, 0, 0] as Vec3,
  chest: [0.12, 0, 0] as Vec3,
  neck: [-0.1, 0, 0] as Vec3,
  head: [-0.05, 0, 0] as Vec3,
};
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
  pointing: 0,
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
  const pose = statePose(state, direction, expression);
  // Le mani rilassate, se la posa non dice altro.
  return { ...pose, bones: { ...HANDS, ...pose.bones } };
}

function statePose(state: string, direction: number, expression: (emotion: string) => Record<string, number>): Pose {
  switch (state) {
    case "walk":
      // Si gira verso dove va, ma non di profilo: si vede ancora il viso.
      return { ...BASE, yaw: direction * 1.05, look: "ahead", walking: true };
    case "sit":
      return { ...BASE, bones: SITTING, drop: SIT_DROP };
    case "sitWatch":
      // `direction` qui è la parte dello schermo dove lavori.
      return { ...BASE, bones: SITTING_BACK, drop: SIT_DROP, yaw: direction * 0.85, breath: 4 };
    case "sitCross":
      return { ...BASE, bones: CROSS_LEGGED, drop: SIT_DROP + 0.04, breath: 4.2 };
    case "sitSide":
      // Le gambe dalla parte opposta a `direction`, così si appoggia verso lo schermo.
      return { ...BASE, bones: direction > 0 ? mirror(SIDE_SIT) : SIDE_SIT, drop: SIT_DROP, yaw: direction * 0.25 };
    case "sitHug":
      return { ...BASE, bones: HUGGING, drop: SIT_DROP, breath: 4.6, look: "ahead" };
    case "point":
      // Si gira un po' verso quello che indica e lo guarda.
      return { ...BASE, yaw: direction * 0.3, look: "point", pointing: direction >= 0 ? 1 : -1 };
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
        bones: {
          ...REST,
          ...fingers("right", 0.05),
          rightUpperArm: [-0.2, 0, -1.15],
          rightLowerArm: [0, 1.2, 0],
          head: [0, 0, 0.08],
        },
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

/**
 * Il braccio che indica un punto, già girato verso di lui: `elevation` è
 * l'angolo sopra l'orizzonte (negativo sotto), `side` la parte dello schermo
 * (1 destra: il braccio sinistro del personaggio, che guarda verso di te).
 */
export function pointingArm(side: number, elevation: number): Partial<Record<BoneName, Vec3>> {
  const e = Math.max(-1.0, Math.min(1.25, elevation));
  // Un po' in avanti, verso chi guarda: di profilo puro sembrerebbe rigido.
  const left = { leftUpperArm: [0, -0.45, e] as Vec3, leftLowerArm: [0, -0.12, 0] as Vec3, leftHand: [0, 0, 0] as Vec3, ...fingers("left", 1.3, true) };
  return side >= 0 ? left : mirror(left);
}

/** La camminata in un istante: le ossa da aggiungere alla posa e quanto si
 * abbassa e si sposta di lato il bacino (in frazioni della sua altezza). */
export type Gait = { bones: Partial<Record<BoneName, Vec3>>; drop: number; shift: number };

/**
 * Un passo del ciclo del cammino. `phase` in radianti (un ciclo = due passi),
 * `stride` l'ampiezza delle cosce in radianti. Il ginocchio si piega quando la
 * gamba va avanti, il piede si alza in punta prima di staccarsi, il bacino
 * ruota con la gamba avanti e si abbassa tra un passo e l'altro, le spalle e
 * le braccia vanno al contrario: così non sembra un compasso.
 */
export function gait(phase: number, stride: number): Gait {
  const leg = (p: number) => {
    const sp = Math.sin(p);
    const cp = Math.cos(p);
    // Avanti con sp > 0; va avanti (in volo) quando cp > 0.
    const thigh = -stride * sp;
    const swing = Math.max(0, cp);
    const knee = 0.05 + stride * (2.1 * swing ** 1.5 + 0.35 * Math.max(0, Math.sin(2 * p - Math.PI)));
    // Il piede resta parallelo al terreno; in più la punta su all'appoggio e giù alla spinta.
    const toe = stride * (-0.6 * Math.max(0, sp) ** 2 + 1.1 * Math.max(0, -sp) ** 3);
    return { thigh, knee, foot: -(thigh + knee) * 0.85 + toe, sp };
  };
  const l = leg(phase);
  const r = leg(phase + Math.PI);
  const s = Math.sin(phase);
  const c = Math.cos(phase);
  const k = stride / 0.3;
  const bones: Partial<Record<BoneName, Vec3>> = {
    leftUpperLeg: [l.thigh, 0, 0],
    rightUpperLeg: [r.thigh, 0, 0],
    leftLowerLeg: [l.knee, 0, 0],
    rightLowerLeg: [r.knee, 0, 0],
    leftFoot: [l.foot, 0, 0],
    rightFoot: [r.foot, 0, 0],
    // Le braccia al contrario delle gambe; il gomito si piega di più quando il braccio va avanti.
    leftUpperArm: [stride * 0.9 * s, 0, 0.04 * k],
    rightUpperArm: [-stride * 0.9 * s, 0, -0.04 * k],
    leftLowerArm: [0, -0.3 * k * Math.max(0, -s), 0],
    rightLowerArm: [0, 0.3 * k * Math.max(0, s), 0],
    // Il bacino ruota con la gamba che va avanti e scende dalla parte della gamba in volo.
    hips: [0, -0.35 * stride * s, 0.1 * stride * -c],
    // Busto e testa compensano: le spalle girano al contrario, lo sguardo resta fermo.
    spine: [0.03 * k, 0.55 * stride * s, -0.06 * stride * -c],
    chest: [0, 0.2 * stride * s, 0],
    neck: [0, -0.3 * stride * s, 0.04 * stride * -c],
  };
  // Le gambe aperte (tra un passo e l'altro) accorciano l'altezza del bacino.
  const drop = 1 - Math.cos(stride * Math.abs(s)) + 0.012 * k * Math.max(0, -Math.cos(2 * phase));
  // Il peso passa sulla gamba d'appoggio (la sinistra quando cp < 0).
  const shift = 0.025 * k * -c;
  return { bones, drop, shift };
}

/** Quanto è ampio il passo e quanto è veloce il ciclo per camminare a `speed`
 * pixel al secondo, con le gambe lunghe `legPx` pixel viste di `sideways`
 * (1 di profilo). Restituisce [ampiezza in radianti, cicli al secondo]. */
export function stride(speed: number, legPx: number, sideways: number): [number, number] {
  const CADENCE = 0.8; // cicli al secondo (1,6 passi): una passeggiata tranquilla
  const span = 2 * legPx * Math.max(0.3, sideways);
  if (speed <= 0 || span <= 0) return [0.22, CADENCE];
  // Un passo copre speed / (2 × cadenza) pixel; un passo = span × sin(ampiezza).
  const wanted = Math.asin(Math.min(1, speed / (2 * CADENCE) / span));
  const amplitude = Math.max(0.14, Math.min(0.42, wanted));
  // Con l'ampiezza limitata, cambia il ritmo: i piedi non scivolano.
  return [amplitude, speed / (2 * span * Math.sin(amplitude))];
}

/** Dopo quanti secondi di mouse fermo smette di seguirlo con lo sguardo. */
export const IDLE_GAZE_AFTER = 7;

/** Dove guarda quando il mouse è fermo: te (dritto nello schermo) oppure in
 * giro, girando la testa di [imbardata, beccheggio] radianti; per quanti secondi. */
export type Glance = { target: "camera" | [number, number]; hold: number };

/**
 * Il prossimo sguardo con il mouse fermo. `random` dà numeri in [0, 1): un
 * po' più spesso guarda te, altrimenti un punto a caso di lato, in alto o in
 * basso, mai dritto alle spalle.
 */
export function nextGlance(random: () => number): Glance {
  if (random() < 0.45) return { target: "camera", hold: 2.5 + random() * 2.5 };
  const side = random() < 0.5 ? -1 : 1;
  const yaw = side * (0.35 + random() * 0.5);
  const pitch = -0.25 + random() * 0.45;
  return { target: [yaw, pitch], hold: 1.2 + random() * 1.8 };
}
