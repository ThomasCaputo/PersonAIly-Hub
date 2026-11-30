// @vitest-environment happy-dom
//
// Prove della voce in chat (ADR 0032): la scorciatoia, premi e parla con il
// testo che arriva nella casella, la risposta letta mentre arriva quando il
// messaggio è stato detto a voce, "Leggi" sotto le risposte e la licenza
// mostrata prima di scaricare una voce Piper. Al posto del nucleo c'è un
// finto `invoke` di Tauri, come in `transcription.test.tsx`.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (args: Record<string, unknown>) => unknown;

const backend = vi.hoisted(() => ({
  handlers: {} as Record<string, Handler>,
  calls: [] as { cmd: string; args: Record<string, unknown> }[],
  // Chi segue gli eventi "voice" del nucleo.
  listeners: [] as ((event: { payload: unknown }) => void)[],
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    backend.calls.push({ cmd, args });
    const handler = backend.handlers[cmd];
    if (handler) return handler(args);
    return cmd.startsWith("list_") ? [] : null;
  },
  Channel: class {
    onmessage: (event: unknown) => void = () => {};
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_name: string, handler: (event: { payload: unknown }) => void) => {
    backend.listeners.push(handler);
    return () => {
      backend.listeners = backend.listeners.filter((h) => h !== handler);
    };
  },
}));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const { ChatArea } = await import("./areas/ChatArea");
const { VoiceSection } = await import("./components/VoiceSection");
const { matchesShortcut, releasesShortcut, shortcutFromEvent, shortcutLabel } = await import("./voice");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// ── Dati finti ──────────────────────────────────────────────────────────

const SAMPLING = { temperature: 0.7, topP: 0.9, topK: 40, minP: 0.05, repeatPenalty: 1.1, maxTokens: null, seed: null, stop: [] };
const LOAD = { placement: "vram", contextLength: 4096, kvCacheType: "q8_0", gpuLayers: null, threads: null, batchSize: null, vision: false };
const RUNTIME = {
  loading: false,
  loaded: { modelPath: "C:\\m\\prova.gguf", modelName: "Prova 7B", params: LOAD, port: 1, pid: 1, engine: "b1", vision: false },
  memory: { ramTotalBytes: 16 * 2 ** 30, ramAvailableBytes: 8 * 2 ** 30, gpu: null },
  processRamBytes: null,
  processGpu: null,
  vramSpillBytes: null,
  models: [],
  multiModel: false,
  roomVramBytes: null,
  roomRamBytes: null,
};
const TOOLS = { files: false, web: false, terminal: false, documents: false, permission: "ask" };
const VOICE = {
  voiceIt: null,
  voiceEn: null,
  rate: 1,
  inputDevice: null,
  outputDevice: null,
  autoSend: false,
  autoRead: true,
  shortcut: "F9",
  dictation: "fast",
};
const OUTCOME = {
  conversation: { id: 1, title: "Prova", createdAt: "", updatedAt: "" },
  assistantMessage: null,
  stats: { promptTokens: 1, completionTokens: 1, tokensPerSecond: 1, cacheReadTokens: null, cacheWriteTokens: null },
  cancelled: false,
  notice: null,
};
const REPLY = {
  id: 2,
  role: "assistant",
  content: "Ecco la risposta.",
  model: "Prova 7B",
  attachments: [],
  toolCalls: [],
  toolCallId: null,
  siblings: [2],
  promptTokens: 1,
  completionTokens: 1,
  costUsd: null,
};

// ── Montaggio ───────────────────────────────────────────────────────────

let root: Root;
let container: HTMLElement;

async function render(element: React.ReactElement) {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => root.render(element));
  await settle();
}

async function settle(ms = 100) {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
}

const text = () => container.textContent ?? "";
const calls = (cmd: string) => backend.calls.filter((c) => c.cmd === cmd);
const button = (label: string) => {
  const found = [...container.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
  if (!found) throw new Error(`manca il pulsante «${label}»; c'è: ${text()}`);
  return found;
};
const mic = () => container.querySelector<HTMLButtonElement>("button.mic-button")!;
const box = () => container.querySelector<HTMLTextAreaElement>('textarea[aria-label="Messaggio"]')!;

/** Tiene premuto il microfono, poi lo lascia. */
async function holdMic() {
  await act(async () => {
    mic().dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0 }));
  });
  await settle();
  expect(mic().classList.contains("recording")).toBe(true);
  await act(async () => {
    mic().dispatchEvent(new PointerEvent("pointerup", { bubbles: true, button: 0 }));
  });
  await settle();
}

function emit(event: unknown) {
  for (const listener of backend.listeners) listener({ payload: event });
}

function chat() {
  return (
    <ChatArea
      status={RUNTIME as never}
      providers={[]}
      activeModel={{ kind: "local" }}
      onModelChange={() => {}}
      preset={{ sampling: SAMPLING, load: LOAD, systemPrompt: "" } as never}
      onPresetChange={() => {}}
      onOpenModels={() => {}}
      onOpenSettings={() => {}}
    />
  );
}

beforeEach(() => {
  backend.handlers = {
    list_conversations: () => [{ id: 1, title: "Prova", createdAt: "", updatedAt: "" }],
    get_messages: () => [],
    conversation_tools: () => TOOLS,
    tool_defaults: () => TOOLS,
    voice_settings: () => VOICE,
  };
  backend.calls = [];
  backend.listeners = [];
});
afterEach(async () => {
  await act(async () => root?.unmount());
  container?.remove();
});

// ── Scorciatoia ─────────────────────────────────────────────────────────

describe("scorciatoia", () => {
  const key = (key: string, extra: Partial<KeyboardEvent> = {}) =>
    ({ key, code: key === " " ? "Space" : `Key${key}`, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...extra }) as KeyboardEvent;

  it("si scrive con i modificatori in ordine e si riconosce", () => {
    expect(shortcutFromEvent(key("F9"))).toBe("F9");
    expect(shortcutFromEvent(key(" ", { ctrlKey: true }))).toBe("Ctrl+Space");
    expect(shortcutFromEvent(key("m", { shiftKey: true, altKey: true }))).toBe("Alt+Shift+M");
    // Un modificatore da solo non è una scorciatoia.
    expect(shortcutFromEvent(key("Control", { ctrlKey: true }))).toBeNull();
    expect(matchesShortcut(key(" ", { ctrlKey: true }), "Ctrl+Space")).toBe(true);
    expect(matchesShortcut(key(" "), "Ctrl+Space")).toBe(false);
    expect(matchesShortcut(key("F9"), "")).toBe(false);
  });

  it("lasciare il tasto o un suo modificatore la chiude", () => {
    expect(releasesShortcut(key(" "), "Ctrl+Space")).toBe(true);
    expect(releasesShortcut(key("Control"), "Ctrl+Space")).toBe(true);
    expect(releasesShortcut(key("Shift"), "Ctrl+Space")).toBe(false);
    expect(shortcutLabel("Ctrl+Space", "Spazio")).toBe("Ctrl+Spazio");
  });
});

// ── Premi e parla ───────────────────────────────────────────────────────

describe("premi e parla", () => {
  it("il testo detto arriva nella casella e la risposta si legge mentre arriva", async () => {
    let saved: unknown[] = [];
    Object.assign(backend.handlers, {
      stop_dictation: () => "Che tempo fa?",
      get_messages: () => saved,
      send_message: async (args: Record<string, unknown>) => {
        const channel = args.onEvent as { onmessage: (event: unknown) => void };
        channel.onmessage({ type: "text", text: "Oggi c'è il sole. " });
        await new Promise((resolve) => setTimeout(resolve, 300));
        channel.onmessage({ type: "text", text: "Domani piove." });
        saved = [REPLY];
        return OUTCOME;
      },
    });
    await render(chat());
    await holdMic();
    expect(calls("start_dictation")).toHaveLength(1);
    expect(calls("stop_dictation")).toHaveLength(1);
    // Il testo va nella casella, da rivedere: non parte da solo.
    expect(box().value).toBe("Che tempo fa?");
    expect(calls("send_message")).toHaveLength(0);

    await act(async () => button("Invia").click());
    await settle(500);
    const spoken = calls("speak");
    expect(spoken.length).toBeGreaterThanOrEqual(2);
    // Tutte con la stessa chiave; l'ultima ha tutto il testo e chiude la lettura.
    const keys = new Set(spoken.map((c) => c.args.key));
    expect(keys.size).toBe(1);
    expect(spoken[0].args).toMatchObject({ markdown: "Oggi c'è il sole. ", done: false });
    expect(spoken[spoken.length - 1].args).toMatchObject({ markdown: "Oggi c'è il sole. Domani piove.", done: true });
    expect(calls("stop_reading")).toHaveLength(0);
  }, 20_000);

  it("un messaggio scritto non si legge, e con «Invia subito» il detto parte da solo", async () => {
    Object.assign(backend.handlers, {
      voice_settings: () => ({ ...VOICE, autoSend: true }),
      stop_dictation: () => "Ciao",
      send_message: () => OUTCOME,
    });
    await render(chat());
    await holdMic();
    expect(calls("send_message")).toHaveLength(1);
    expect(calls("send_message")[0].args).toMatchObject({ text: "Ciao" });
    await settle();

    // Scritto a mano: la lettura di prima si ferma e la risposta non si legge.
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(box(), "Scritto");
      box().dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => button("Invia").click());
    await settle();
    expect(calls("send_message")).toHaveLength(2);
    expect(calls("stop_reading").length).toBeGreaterThanOrEqual(1);
    expect(calls("speak").every((c) => c.args.done === true)).toBe(true);
  }, 20_000);

  it("senza parlato avvisa, e il microfono negato porta alle impostazioni", async () => {
    let result: () => unknown = () => "";
    Object.assign(backend.handlers, { stop_dictation: () => result() });
    await render(chat());
    await holdMic();
    expect(text()).toContain("Non ho sentito parlare");
    expect(box().value).toBe("");

    result = () => {
      throw "Windows non lascia usare il microfono a questa app. Apri Impostazioni → Privacy e sicurezza → Microfono e consenti l'accesso alle app desktop.";
    };
    await holdMic();
    await act(async () => button("Apri le impostazioni del microfono").click());
    expect(calls("open_microphone_privacy")).toHaveLength(1);
  }, 20_000);

  it("«Leggi» sotto una risposta diventa «Ferma» mentre la si legge", async () => {
    Object.assign(backend.handlers, { get_messages: () => [REPLY] });
    await render(chat());
    const read = () => container.querySelector<HTMLButtonElement>('button[aria-label="Leggi ad alta voce"]');
    await act(async () => read()!.click());
    expect(calls("speak")[0].args).toEqual({ key: "m2", markdown: "Ecco la risposta.", done: true });
    await act(async () => emit({ type: "speaking", key: "m2" }));
    const stop = container.querySelector<HTMLButtonElement>('.message-actions button[aria-label="Ferma la lettura"]')!;
    await act(async () => stop.click());
    expect(calls("stop_reading")).toHaveLength(1);
    await act(async () => emit({ type: "speaking", key: null }));
    expect(read()).not.toBeNull();
  }, 20_000);
});

// ── Impostazioni → Voce ─────────────────────────────────────────────────

describe("impostazioni della voce", () => {
  const STATUS = {
    settings: VOICE,
    systemVoices: [
      { id: "elsa", name: "Microsoft Elsa", language: "it-IT", female: true },
      { id: "zira", name: "Microsoft Zira", language: "en-US", female: true },
    ],
    piperVoices: [
      {
        id: "it_IT-miro-high",
        name: "Miro",
        language: "it",
        female: false,
        sizeBytes: 67_162_890,
        license: "CC BY-NC-SA 4.0",
        licenseUrl: "https://example.org/licenza",
        commercial: false,
        installed: false,
      },
    ],
    sherpaVersion: "1.13.8",
    sherpaAvailable: true,
    sherpaInstalled: false,
    sherpaBytes: 8_551_938,
    inputs: [{ id: "wasapi:mic", name: "Microfono (Realtek)" }],
    outputs: [],
    downloads: [],
    dictationModel: {
      id: "parakeet-tdt-0.6b-v3-int8",
      sizeBytes: 487_211_443,
      license: "CC BY 4.0",
      licenseUrl: "https://example.org/parakeet",
      installed: false,
      loaded: false,
    },
    recording: false,
    speaking: null,
  };

  it("la licenza si mostra prima di scaricare una voce", async () => {
    Object.assign(backend.handlers, { voice_status: () => STATUS });
    await render(<VoiceSection />);
    expect(text()).toContain("Microsoft Elsa");
    const miro = [...container.querySelectorAll(".voice-item")].find((li) => li.textContent?.includes("Miro"))!;
    await act(async () => miro.querySelector("button")!.click());
    expect(calls("start_voice_download")).toHaveLength(0);
    expect(text()).toContain("CC BY-NC-SA 4.0");
    expect(text()).toContain("Non si può usare per scopi commerciali.");
    await act(async () => button("Leggi la licenza").click());
    expect(calls("open_external")[0].args).toEqual({ url: "https://example.org/licenza" });
    const accept = [...container.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Accetta e scarica"))!;
    await act(async () => accept.click());
    expect(calls("start_voice_download")[0].args).toEqual({ id: "it_IT-miro-high" });
  });

  it("il modello della dettatura si scarica dopo averne mostrato la licenza", async () => {
    Object.assign(backend.handlers, { voice_status: () => STATUS });
    await render(<VoiceSection />);
    expect(text()).toContain("Finché non lo scarichi, la dettatura usa il modello degli audio allegati in chat.");
    const download = [...container.querySelectorAll("button")].filter((b) => b.textContent === "Scarica")[0];
    await act(async () => download.click());
    expect(text()).toContain("Il modello Parakeet TDT 0.6B v3 è distribuito con la licenza CC BY 4.0.");
    const accept = [...container.querySelectorAll("button")].find((b) => b.textContent?.startsWith("Accetta e scarica"))!;
    await act(async () => accept.click());
    expect(calls("start_voice_download")[0].args).toEqual({ id: "parakeet-tdt-0.6b-v3-int8" });

    const select = container.querySelector<HTMLSelectElement>("#voice-dictation")!;
    await act(async () => {
      select.value = "transcription";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(calls("set_voice_settings")[0].args).toEqual({ settings: { ...VOICE, dictation: "transcription" } });
  });

  it("la scelta del microfono si salva", async () => {
    Object.assign(backend.handlers, { voice_status: () => STATUS });
    await render(<VoiceSection />);
    const select = container.querySelector<HTMLSelectElement>("#voice-input")!;
    await act(async () => {
      select.value = "wasapi:mic";
      select.dispatchEvent(new Event("change", { bubbles: true }));
    });
    expect(calls("set_voice_settings")[0].args).toEqual({ settings: { ...VOICE, inputDevice: "wasapi:mic" } });
  });
});
