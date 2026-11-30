// Comandi e tipi del companion sul desktop (ADR 0033). Stanno qui e non in
// `api.ts` perché la finestra del companion li carica da sola: deve restare
// leggera.

import { Channel, invoke } from "@tauri-apps/api/core";

export type Facing = "front" | "left" | "right";

export type CompanionPosition = { x: number; y: number; monitor: string | null };

/** Il modello: locale (il principale, senza percorso) o cloud. */
export type CompanionModel = { kind: "local"; path?: string } | { kind: "cloud"; providerId: string; model: string };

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
};

export type AppVoice = { type: "app"; engine: "windows" | "piper"; id: string; rate?: number };
export type PackPiperVoice = { type: "piper"; model: string; tokens: string; espeakData?: string; rate?: number };

export type CompanionManifest = {
  format: number;
  name: string;
  description: string;
  author: string;
  license: string;
  personality: string;
  avatar:
    | { type: "images"; states: Record<string, string>; emotions?: Record<string, string>; walkFacing?: Facing }
    | { type: "vrm"; file: string };
  voice?: AppVoice | PackPiperVoice;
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
};

export type ImageSlot = { kind: "state" | "emotion"; name: string };

export type AvatarImages = {
  id: string;
  name: string;
  walkFacing: Facing;
  states: Record<string, string>;
  emotions: Record<string, string>;
};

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

/** I pezzi della risposta, come nella chat. */
export type CompanionStreamEvent =
  | { type: "text"; text: string }
  | { type: "reasoning"; text: string }
  | { type: "saved" }
  | { type: "toolRequest"; id: string; name: string; summary: string; arguments: unknown }
  | { type: "modelSwitch"; from: string; to: string; reason: string };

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
  export: (id: string, path: string) => invoke<void>("export_companion", { id, path }),
  duplicate: (id: string, suffix: string) => invoke<string>("duplicate_companion", { id, suffix }),
  review: (id: string) => invoke<void>("review_companion", { id }),
  saveText: (id: string, text: CompanionText) => invoke<void>("save_companion_text", { id, text }),
  setImage: (id: string, slot: ImageSlot, path: string | null) =>
    invoke<void>("set_companion_image", { id, slot, path }),
  remove: (id: string) => invoke<void>("delete_companion", { id }),
  avatar: (id: string) => invoke<AvatarImages>("companion_avatar", { id }),
  preview: (id: string) => invoke<string>("companion_preview", { id }),
  active: () => invoke<string>("active_companion"),
  shown: () => invoke<boolean>("companion_shown"),
  setShown: (shown: boolean) => invoke<void>("set_companion_shown", { shown }),
  // Solo per la finestra del companion.
  hitAreas: (areas: HitArea[]) => invoke<void>("companion_hit_areas", { areas }),
  menu: () => invoke<void>("companion_menu"),
  ground: () => invoke<Ground>("companion_ground"),
  idleSeconds: () => invoke<number>("companion_idle_seconds"),
  openApp: () => invoke<void>("open_main_window"),
  language: () => invoke<string | null>("language"),
  send: (message: string, onEvent: (event: CompanionStreamEvent) => void) => {
    const channel = new Channel<CompanionStreamEvent>();
    channel.onmessage = onEvent;
    return invoke<string | null>("companion_send", { message, onEvent: channel });
  },
  speak: (markdown: string, done: boolean) => invoke<void>("companion_speak", { markdown, done }),
  stop: () => invoke<void>("companion_stop"),
  conversation: () => invoke<number>("companion_conversation"),
  answer: (id: string, approval: "deny" | "once" | "always") => invoke<void>("answer_tool_request", { id, approval }),
};
