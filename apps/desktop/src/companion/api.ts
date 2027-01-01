// Comandi e tipi del companion sul desktop (ADR 0033). Stanno qui e non in
// `api.ts` perché la finestra del companion li carica da sola: deve restare
// leggera.

import { Channel, invoke } from "@tauri-apps/api/core";

export type Facing = "front" | "left" | "right";

export type CompanionPosition = { x: number; y: number; monitor: string | null };

/** Il modello: locale (il principale, senza percorso) o cloud. */
export type CompanionModel = { kind: "local"; path?: string } | { kind: "cloud"; providerId: string; model: string };

/** La vista dello schermo (fase 3). */
export type ScreenSettings = {
  enabled: boolean;
  keep: number;
  eyesModel: CompanionModel | null;
  cloud: boolean;
  exclusions: { apps: string[]; titles: string[] };
};

/** La pausa "finché non lo dico io" (come nel nucleo). */
export const PAUSE_FOREVER = Number.MAX_SAFE_INTEGER;

/** La vista è in pausa adesso. */
export function screenPaused(settings: CompanionSettings | null): boolean {
  const until = settings?.screenPausedUntil;
  return until != null && until > Date.now() / 1000;
}

/** Quanto spesso parla da solo (fase 4). */
export type Frequency = "never" | "rarely" | "normal" | "often";

/** L'iniziativa: quando e di che cosa parla da solo (fase 4). */
export type InitiativeSettings = {
  frequency: Frequency;
  dailyLimit: number;
  quietHours: boolean;
  /** Minuti dalla mezzanotte. */
  quietStart: number;
  quietEnd: number;
  fullscreenSilence: boolean;
  greeting: boolean;
  reminders: boolean;
  /** 0 = mai. */
  screenMinutes: number;
  /** Si accorge quando lo schermo cambia e lo commenta se c'è qualcosa di interessante. */
  screenNotice: boolean;
  /** 0 = mai. */
  breakMinutes: number;
  schedules: boolean;
  appContext: boolean;
};

/** Un'occasione per parlare da solo, decisa dal nucleo. */
export type Occasion =
  | { kind: "greeting"; awayMinutes: number }
  | { kind: "reminder"; id: number; text: string }
  | { kind: "chatter" }
  | { kind: "screen" }
  | { kind: "noticed" }
  | { kind: "break"; minutes: number }
  | { kind: "scheduleSoon"; agent: string; minutes: number }
  | { kind: "scheduleDone"; agent: string; summary: string; ok: boolean; sessionId: number | null };

export type Reminder = { id: number; dueAt: number; text: string };

export type SpontaneousOutcome = { silent: boolean; notice: string | null };

/** Il "non disturbare" a mano è acceso adesso. */
export function quietNow(settings: CompanionSettings | null): boolean {
  const until = settings?.quietUntil;
  return until != null && until > Date.now() / 1000;
}

/** Uno scambio di prova della scheda. */
export type ProfileExample = { user: string; reply: string };

/** La scheda del personaggio (fase 4): tutti i campi facoltativi. */
export type Profile = {
  age: string;
  species: string;
  appearance: string;
  backstory: string;
  temperament: string;
  traits: string[];
  likes: string;
  dislikes: string;
  quirks: string;
  register: string;
  /** "short" | "medium" | "long" | "" */
  replyLength: string;
  catchphrases: string;
  /** "never" | "sometimes" | "often" | "" */
  emoji: string;
  language: string;
  examples: ProfileExample[];
  role: string;
  callsUser: string;
  closeness: string;
  avoid: string;
  never: string;
  /** -1 timido, 0, 1 chiacchierone. */
  talkativeness: number;
  favoriteTopics: string;
};

export const EMPTY_PROFILE: Profile = {
  age: "",
  species: "",
  appearance: "",
  backstory: "",
  temperament: "",
  traits: [],
  likes: "",
  dislikes: "",
  quirks: "",
  register: "",
  replyLength: "",
  catchphrases: "",
  emoji: "",
  language: "",
  examples: [],
  role: "",
  callsUser: "",
  closeness: "",
  avoid: "",
  never: "",
  talkativeness: 0,
  favoriteTopics: "",
};

/** Altezza e larghezza di un personaggio rispetto alla sua grandezza normale (1). */
export type CharacterSize = { width: number; height: number };

/** I limiti di altezza e larghezza (come nel nucleo). */
export const CHARACTER_SIZE_MIN = 0.5;
export const CHARACTER_SIZE_MAX = 3;
export const NORMAL_SIZE: CharacterSize = { width: 1, height: 1 };

/** Altezza e larghezza scelte per un personaggio, o quelle normali. */
export function characterSize(settings: CompanionSettings | null, id: string): CharacterSize {
  return settings?.sizes?.[id] ?? NORMAL_SIZE;
}

export type CompanionSettings = {
  enabled: boolean;
  model: CompanionModel | null;
  speak: boolean;
  shortcut: string;
  shortcutShared: boolean;
  conversationId: number | null;
  character: string;
  scale: number;
  walk: boolean;
  sleepAfterMinutes: number;
  position: CompanionPosition | null;
  reviewed: Record<string, string>;
  screen: ScreenSettings;
  screenPausedUntil: number | null;
  initiative: InitiativeSettings;
  /** "Non disturbare" a mano fino a (secondi Unix): lo cambia solo `setQuiet`. */
  quietUntil: number | null;
  /** "Non ora": zitto fino a (secondi Unix). */
  mutedUntil: number | null;
  /** La scorciatoia della modalità fantasma; "" = nessuna. */
  ghostShortcut: string;
  /** Personaggio → altezza e larghezza («Modifica altezza»): le cambia solo `setSize`. */
  sizes?: Record<string, CharacterSize>;
};

export type AppVoice = { type: "app"; engine: "windows" | "piper" | "custom" | "sample"; id: string; rate?: number };
export type PackPiperVoice = { type: "piper"; model: string; tokens: string; espeakData?: string; rate?: number };
export type PackSampleVoice = { type: "sample"; audio: string; rate?: number };
export type PackVoice = AppVoice | PackPiperVoice | PackSampleVoice;

export type CompanionManifest = {
  format: number;
  name: string;
  description: string;
  author: string;
  license: string;
  personality: string;
  avatar:
    | { type: "images"; states: Record<string, string>; emotions?: Record<string, string>; walkFacing?: Facing }
    | { type: "vrm"; file: string; emotions?: Record<string, string> };
  voice?: PackVoice;
  profile?: Profile;
};

export type CompanionInfo = {
  id: string;
  builtin: boolean;
  manifest: CompanionManifest | null;
  error: string | null;
  personalityReviewed: boolean;
};

export type CompanionImport = { installed?: CompanionInfo; existing?: string };

export type CompanionText = {
  name: string;
  description: string;
  author: string;
  license: string;
  personality: string;
  profile?: Profile | null;
};

export type ImageSlot = { kind: "state" | "emotion"; name: string };

export type AvatarImages = {
  type: "images";
  id: string;
  name: string;
  walkFacing: Facing;
  states: Record<string, string>;
  emotions: Record<string, string>;
};

/** Un personaggio VRM: il modello si chiede a parte, con `companionApi.vrm`. */
export type AvatarVrm = {
  type: "vrm";
  id: string;
  name: string;
  /** Emozione → espressione del modello (solo quelle scelte nel pacchetto). */
  emotions: Record<string, string>;
};

export type AvatarData = AvatarImages | AvatarVrm;

/** Le informazioni scritte in un modello VRM. */
export type VrmInfo = {
  version: string;
  title: string;
  authors: string[];
  terms: { key: string; value: string }[];
  expressions: string[];
};

/** Il personaggio di base (come nel nucleo). */
export const BUILTIN_COMPANION = "pino";

/** Lato del personaggio, in pixel logici, a grandezza 1 (come nel guscio). */
export const CHARACTER = 180;
/** Un VRM è una figura in piedi: il suo spazio è più alto (come nel guscio). */
export const VRM_TALL = 1.6;

/** Lo schermo del companion, in pixel fisici. */
export type Ground = {
  workX: number;
  workY: number;
  workWidth: number;
  workHeight: number;
  windowX: number;
  windowY: number;
  windowWidth: number;
  windowHeight: number;
  scaleFactor: number;
};

export type HitArea = { x: number; y: number; width: number; height: number };

/** Una zona dello schermo, in pixel fisici sul desktop. */
export type ScreenArea = { x: number; y: number; width: number; height: number };

/** Esito della scelta della zona da far guardare. */
export type Snipped = { cancelled: boolean; area: ScreenArea | null };

/** I pezzi della risposta, come nella chat. */
export type CompanionStreamEvent =
  | { type: "text"; text: string }
  | { type: "reasoning"; text: string }
  | { type: "saved" }
  | { type: "toolRequest"; id: string; name: string; summary: string; arguments: unknown }
  | { type: "modelSwitch"; from: string; to: string; reason: string }
  | { type: "media"; id: number };

export type CompanionVoiceEvent =
  | { type: "level"; level: number }
  | { type: "recordingLimit" }
  | { type: "speaking"; key: string | null }
  | { type: "speakError"; message: string }
  | { type: "output"; level: number };

/** La chiave delle letture del companion (come nel nucleo). */
export const COMPANION_SPEECH_KEY = "companion";

export const companionApi = {
  settings: () => invoke<CompanionSettings>("companion_settings"),
  setSettings: (settings: CompanionSettings) => invoke<CompanionSettings>("set_companion_settings", { settings }),
  list: () => invoke<CompanionInfo[]>("list_companions"),
  import: (path: string, replace: boolean) => invoke<CompanionImport>("import_companion", { path, replace }),
  export: (id: string, path: string, withMemory = false) =>
    invoke<void>("export_companion", { id, path, withMemory }),
  duplicate: (id: string, suffix: string) => invoke<string>("duplicate_companion", { id, suffix }),
  review: (id: string) => invoke<void>("review_companion", { id }),
  saveText: (id: string, text: CompanionText) => invoke<void>("save_companion_text", { id, text }),
  setImage: (id: string, slot: ImageSlot, path: string | null) =>
    invoke<void>("set_companion_image", { id, slot, path }),
  remove: (id: string) => invoke<void>("delete_companion", { id }),
  avatar: (id: string) => invoke<AvatarData>("companion_avatar", { id }),
  preview: (id: string) => invoke<string>("companion_preview", { id }),
  /** Il modello VRM intero, come dati binari. */
  vrm: (id: string) => invoke<ArrayBuffer>("companion_vrm", { id }),
  vrmInfo: (id: string) => invoke<VrmInfo>("companion_vrm_info", { id }),
  setVrm: (id: string, path: string) => invoke<void>("set_companion_vrm", { id, path }),
  setVrmEmotion: (id: string, emotion: string, expression: string | null) =>
    invoke<void>("set_companion_vrm_emotion", { id, emotion, expression }),
  /** Il mouse rispetto alla finestra del companion, in pixel CSS. */
  cursor: () => invoke<[number, number]>("companion_cursor"),
  active: () => invoke<string>("active_companion"),
  shown: () => invoke<boolean>("companion_shown"),
  setShown: (shown: boolean) => invoke<void>("set_companion_shown", { shown }),
  // Solo per la finestra del companion.
  hitAreas: (areas: HitArea[]) => invoke<void>("companion_hit_areas", { areas }),
  menu: () => invoke<void>("companion_menu"),
  /** Prova altezza e larghezza senza salvarle; null torna a quelle salvate. */
  trySize: (size: CharacterSize | null) => invoke<void>("companion_try_size", { size }),
  /** Salva altezza e larghezza del personaggio in uso; null le rimette normali. */
  setSize: (size: CharacterSize | null) => invoke<CompanionSettings>("set_companion_size", { size }),
  ground: () => invoke<Ground>("companion_ground"),
  idleSeconds: () => invoke<number>("companion_idle_seconds"),
  openApp: () => invoke<void>("open_main_window"),
  language: () => invoke<string | null>("language"),
  send: (message: string, onEvent: (event: CompanionStreamEvent) => void) => {
    const channel = new Channel<CompanionStreamEvent>();
    channel.onmessage = onEvent;
    return invoke<string | null>("companion_send", { message, onEvent: channel });
  },
  look: (message: string, area: ScreenArea | null, onEvent: (event: CompanionStreamEvent) => void) => {
    const channel = new Channel<CompanionStreamEvent>();
    channel.onmessage = onEvent;
    return invoke<string | null>("companion_look", { message, area, onEvent: channel });
  },
  /** Apre la copertura dello schermo per scegliere la zona. */
  snip: () => invoke<void>("companion_snip"),
  /** Solo per la copertura: la zona in pixel CSS (o tutto lo schermo) oppure annullato. */
  snipDone: (area: HitArea | null, cancelled: boolean) => invoke<void>("companion_snip_done", { area, cancelled }),
  pauseScreen: (minutes: number | null) => invoke<void>("companion_pause_screen", { minutes }),
  resumeScreen: () => invoke<void>("companion_resume_screen"),
  speak: (markdown: string, done: boolean) => invoke<void>("companion_speak", { markdown, done }),
  setVoice: (id: string, voice: PackVoice | null) => invoke<void>("set_companion_voice", { id, voice }),
  setVoiceSampleFile: (id: string, path: string, rate?: number | null) =>
    invoke<void>("set_companion_voice_sample_file", { id, path, rate: rate ?? null }),
  stopVoiceSample: (id: string, rate?: number | null) =>
    invoke<void>("stop_voice_sample_for_companion", { id, rate: rate ?? null }),
  setVoicePiper: (id: string, path: string, rate?: number | null) =>
    invoke<void>("set_companion_voice_piper", { id, path, rate: rate ?? null }),
  previewVoice: (id: string, sample: string) => invoke<void>("preview_companion_voice", { id, sample }),
  stop: () => invoke<void>("companion_stop"),
  conversation: () => invoke<number>("companion_conversation"),
  answer: (id: string, approval: "deny" | "once" | "always") => invoke<void>("answer_tool_request", { id, approval }),
  // Iniziativa e promemoria (fase 4).
  spontaneous: (occasion: Occasion, onEvent: (event: CompanionStreamEvent) => void) => {
    const channel = new Channel<CompanionStreamEvent>();
    channel.onmessage = onEvent;
    return invoke<SpontaneousOutcome>("companion_spontaneous", { occasion, onEvent: channel });
  },
  reminderFallback: (content: string) => invoke<void>("companion_reminder_fallback", { content }),
  /** "Non disturbare" per `minutes`; null lo toglie. */
  setQuiet: (minutes: number | null) => invoke<void>("set_companion_quiet", { minutes }),
  /** "Meno spesso" (less) o "Non ora". */
  feedback: (less: boolean) => invoke<void>("companion_initiative_feedback", { less }),
  reminders: () => invoke<Reminder[]>("list_reminders"),
  deleteReminder: (id: number) => invoke<void>("delete_reminder", { id }),
  // La scheda del personaggio.
  promptPreview: (id: string, draft: CompanionText) => invoke<string>("companion_prompt_preview", { id, draft }),
  tryProfile: (id: string, draft: CompanionText, question: string) =>
    invoke<string>("companion_try", { id, draft, question }),
  fillProfile: (description: string) => invoke<Profile>("companion_fill_profile", { description }),
  /** Miniatura di un'immagine creata da `create_image`/`edit_image` (ADR 0040). */
  mediaThumbnail: async (id: number): Promise<string | null> => {
    const bytes = await invoke<ArrayBuffer>("media_item_thumbnail", { id });
    return bytes.byteLength > 0 ? URL.createObjectURL(new Blob([bytes], { type: "image/png" })) : null;
  },
  revealMedia: (id: number) => invoke<void>("reveal_media_item", { id }),
};
