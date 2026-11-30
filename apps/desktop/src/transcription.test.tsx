// @vitest-environment happy-dom
//
// Prove della trascrizione (ADR 0031): la pagina Trascrizione con motore,
// modelli e lavori, e un file audio allegato in chat, che si trascrive subito
// e all'invio diventa la sua trascrizione. Al posto del nucleo c'è un finto
// `invoke` di Tauri, come in `paths.test.tsx`.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (args: Record<string, unknown>) => unknown;

const backend = vi.hoisted(() => ({
  handlers: {} as Record<string, Handler>,
  calls: [] as { cmd: string; args: Record<string, unknown> }[],
}));
const dialog = vi.hoisted(() => ({ open: vi.fn(), save: vi.fn() }));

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
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => dialog);

const { TranscriptionArea } = await import("./areas/TranscriptionArea");
const { ChatArea } = await import("./areas/ChatArea");
const { clock } = await import("./transcription");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

// ── Dati finti ──────────────────────────────────────────────────────────

const SETTINGS = {
  model: "C:\\dati\\models\\whisper\\ggml-large-v3-turbo.bin",
  chatModel: null as string | null,
  translateModel: null as string | null,
  language: null as string | null,
  translate: false,
  device: "auto",
  vad: true,
  variant: "cuda",
  extraModels: [],
};
const MODELS = [
  {
    name: "large-v3-turbo",
    catalogId: "large-v3-turbo",
    path: SETTINGS.model,
    sizeBytes: 1_624_555_275,
    engine: "whisper",
    translates: false,
    owned: true,
    memoryBytes: 2_264_000_000,
  },
  {
    name: "large-v3",
    catalogId: "large-v3",
    path: null as string | null,
    sizeBytes: 3_095_033_483,
    engine: "whisper",
    translates: true,
    owned: true,
    memoryBytes: 4e9,
  },
];
const PARAKEET = {
  name: "parakeet-tdt-0.6b-v3-q8_0",
  catalogId: "parakeet-tdt-0.6b-v3",
  path: "C:\\dati\\models\\whisper\\ggml-parakeet-tdt-0.6b-v3-q8_0.bin",
  sizeBytes: 668_757_119,
  engine: "parakeet",
  translates: false,
  owned: true,
  memoryBytes: 1e9,
};
const STATUS = {
  build: "b5907",
  recommended: "cuda",
  variants: [
    { variant: "cuda", downloadBytes: 735_571_214 },
    { variant: "cpu", downloadBytes: 21_955_392 },
  ],
  engines: [{ dirName: "b5907-cuda", variant: "cuda" }],
  active: "b5907-cuda",
  settings: SETTINGS,
  models: MODELS,
  hasNvidia: true,
  vadReady: true,
  recommendedModel: "large-v3-turbo",
};

function job(extra: object) {
  return {
    id: 1,
    path: "C:\\audio\\intervista.m4a",
    fileName: "intervista.m4a",
    phase: "running",
    doneSecs: 600,
    totalSecs: 1800,
    chunk: 1,
    chunks: 3,
    gpu: true,
    language: null,
    modelName: "large-v3-turbo",
    chars: 0,
    error: null,
    retryOnCpu: false,
    attachment: false,
    ...extra,
  };
}

const activity = (jobs: object[], extra: object = {}) => ({
  jobs,
  downloads: [],
  server: null,
  installing: false,
  ...extra,
});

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
const button = (label: string) => {
  const found = [...container.querySelectorAll("button")].find((b) => b.textContent?.trim() === label);
  if (!found) throw new Error(`manca il pulsante «${label}»; c'è: ${text()}`);
  return found;
};
async function click(element: HTMLElement) {
  await act(async () => element.click());
  await settle();
}
async function type(element: HTMLTextAreaElement, value: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(element, value);
    element.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
const calls = (cmd: string) => backend.calls.filter((c) => c.cmd === cmd);

beforeEach(() => {
  backend.handlers = {};
  backend.calls = [];
  dialog.open.mockReset();
  dialog.save.mockReset();
});
afterEach(async () => {
  await act(async () => root?.unmount());
  container?.remove();
});

// ── Pagina Trascrizione ─────────────────────────────────────────────────

describe("pagina Trascrizione", () => {
  it("senza whisper.cpp dice che cosa manca e non lascia scegliere file", async () => {
    Object.assign(backend.handlers, {
      transcription_status: () => ({
        ...STATUS,
        engines: [],
        active: null,
        settings: { ...SETTINGS, model: null },
        models: MODELS.map((m) => ({ ...m, path: null })),
      }),
      transcription_activity: () => activity([]),
    });
    await render(<TranscriptionArea />);
    expect(text()).toContain("Per trascrivere installa whisper.cpp");
    expect(button("Scegli file audio…").disabled).toBe(true);
    expect(button("Scarica e installa")).toBeTruthy();
    // Il modello del catalogo non ancora scaricato si offre da scaricare.
    const downloads = [...container.querySelectorAll("button")].filter((b) => b.textContent === "Scarica");
    expect(downloads).toHaveLength(2);
    await click(downloads[0]);
    expect(calls("start_whisper_model_download")[0].args).toEqual({ id: "large-v3-turbo" });
  });

  it("l'installazione si segue dal nucleo: riaprendo la pagina si vede ancora, e a fine corsa si aggiorna", async () => {
    let install: object | null = {
      variant: "cuda",
      progress: { phase: "download", doneBytes: 367_785_607, totalBytes: 735_571_214 },
      running: true,
      error: null,
    };
    let engines: object[] = [];
    Object.assign(backend.handlers, {
      transcription_status: () => ({ ...STATUS, engines, active: engines.length ? "b5907-cuda" : null }),
      transcription_activity: () => activity([], { installing: install !== null && (install as { running: boolean }).running, install }),
    });
    // La pagina si apre a download già avviato (per esempio dopo esserne usciti).
    await render(<TranscriptionArea />);
    await settle(50);
    expect(text()).toContain("Download di whisper.cpp: 50%");
    expect(text()).not.toContain("in corso…");

    // Finisce: la pagina rilegge lo stato e mostra la versione installata.
    install = { variant: "cuda", progress: { phase: "extract", doneBytes: 1, totalBytes: 1 }, running: false, error: null };
    engines = [{ dirName: "b5907-cuda", variant: "cuda" }];
    await settle(1100);
    expect(text()).toContain("b5907-cuda");
    expect(text()).not.toContain("Download di whisper.cpp");

    // Un errore resta visibile finché non lo si toglie.
    install = { variant: "cpu", progress: null, running: false, error: "Download non riuscito." };
    await settle(1100);
    expect(text()).toContain("non riuscita");
    await click(button("Togli dall'elenco"));
    expect(calls("dismiss_whisper_install")).toHaveLength(1);
  }, 30_000);

  it("un modello per uso, etichette, avvisi sulla traduzione e filtro VAD (ADR 0034)", async () => {
    let settings = { ...SETTINGS, translate: true, language: "ja", chatModel: PARAKEET.path };
    Object.assign(backend.handlers, {
      transcription_status: () => ({
        ...STATUS,
        settings,
        models: [MODELS[0], PARAKEET, MODELS[1]],
        vadReady: false,
      }),
      transcription_activity: () => activity([]),
      set_transcription_settings: (args) => {
        settings = (args as { settings: typeof settings }).settings;
      },
    });
    await render(<TranscriptionArea />);
    // Etichette: lingue, traduzione, consigliato, usi.
    expect(text()).toContain("Consigliato per questo PC");
    expect(text()).toContain("25 lingue europee");
    expect(text()).toContain("non traduce");
    expect(text()).toContain("In uso: file");
    expect(text()).toContain("In uso: chat");
    // Nessun modello scaricato traduce: lo dice sia negli usi sia nelle opzioni.
    expect(text()).toContain("Nessun modello scaricato sa tradurre");
    // Parakeet in uso con una lingua che non conosce.
    expect(text()).toContain("Parakeet riconosce da solo la lingua");
    // Il filtro VAD manca: si offre di scaricarlo.
    await click(button("Scarica il filtro (885 KB)"));
    expect(calls("start_whisper_model_download")[0].args).toEqual({ id: "vad" });

    // Gli allegati in chat tornano a usare il modello dei file.
    const chat = container.querySelector<HTMLSelectElement>("#use-chat")!;
    await act(async () => {
      chat.value = "";
      chat.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await settle();
    expect(calls("set_transcription_settings").at(-1)?.args).toMatchObject({ settings: { chatModel: null } });
  });

  it("mette in coda i file scelti, mostra l'avanzamento e salva il risultato", async () => {
    let jobs: object[] = [];
    Object.assign(backend.handlers, {
      transcription_status: () => STATUS,
      transcription_activity: () => activity(jobs),
      start_transcription: () => {
        jobs = [job({})];
        return 1;
      },
    });
    dialog.open.mockResolvedValue(["C:\\audio\\intervista.m4a"]);
    await render(<TranscriptionArea />);
    expect(text()).toContain("large-v3-turbo");
    expect(text()).toContain("In uso");

    await click(button("Scegli file audio…"));
    expect(calls("start_transcription")[0].args).toEqual({
      path: "C:\\audio\\intervista.m4a",
      forceCpu: false,
      attachment: false,
    });
    expect(text()).toContain("Trascrizione sulla GPU: 10:00 di 30:00 (pezzo 2 di 3)");
    expect(container.querySelector('[role="progressbar"]')?.getAttribute("aria-valuenow")).toBe("33");

    await click(button("Interrompi"));
    expect(calls("cancel_transcription")[0].args).toEqual({ id: 1 });

    // Finito: si salva in .srt con il nome del file audio.
    jobs = [job({ phase: "done", doneSecs: 1800, chunk: 3, chars: 25_000, language: "it" })];
    await settle(1100);
    expect(text()).toContain("Fatto: 30:00 di audio, 25.000 caratteri");
    dialog.save.mockResolvedValue("C:\\audio\\intervista.srt");
    await click(button("Salva .srt"));
    expect(dialog.save.mock.calls[0][0]).toMatchObject({ defaultPath: "intervista.srt" });
    expect(calls("save_transcription")[0].args).toEqual({ id: 1, path: "C:\\audio\\intervista.srt" });
  });

  it("se il modello non entra nella VRAM propone il processore", async () => {
    let jobs: object[] = [
      job({ phase: "failed", error: "Il modello di trascrizione non entra nella VRAM libera", retryOnCpu: true }),
    ];
    Object.assign(backend.handlers, {
      transcription_status: () => STATUS,
      transcription_activity: () => activity(jobs),
      start_transcription: () => {
        jobs = [job({ id: 2, phase: "queued", gpu: null })];
        return 2;
      },
    });
    await render(<TranscriptionArea />);
    await click(button("Trascrivi sul processore"));
    expect(calls("start_transcription")[0].args).toMatchObject({ forceCpu: true, attachment: false });
    expect(calls("dismiss_transcription")[0].args).toEqual({ id: 1 });
    expect(text()).toContain("In coda");
  });

  it("i lavori partiti dalla chat non compaiono nella pagina", async () => {
    Object.assign(backend.handlers, {
      transcription_status: () => STATUS,
      transcription_activity: () => activity([job({ attachment: true })]),
    });
    await render(<TranscriptionArea />);
    expect(text()).not.toContain("intervista.m4a");
  });

  it("ore, minuti e secondi", () => {
    expect(clock(5)).toBe("0:05");
    expect(clock(600)).toBe("10:00");
    expect(clock(3723.4)).toBe("1:02:03");
  });
});

// ── Allegato audio in chat ──────────────────────────────────────────────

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

describe("audio allegato in chat", () => {
  it("si trascrive subito, Invia aspetta, e all'invio va la trascrizione", async () => {
    let phase = "running";
    Object.assign(backend.handlers, {
      list_conversations: () => [{ id: 1, title: "Prova", createdAt: "", updatedAt: "" }],
      get_messages: () => [],
      conversation_tools: () => TOOLS,
      tool_defaults: () => TOOLS,
      start_transcription: () => 7,
      transcription_activity: () =>
        activity([job({ id: 7, attachment: true, phase, doneSecs: phase === "done" ? 1800 : 900 })]),
      send_message: () => ({
        conversation: { id: 1, title: "Prova", createdAt: "", updatedAt: "" },
        assistantMessage: null,
        stats: { promptTokens: 1, completionTokens: 1, tokensPerSecond: 1, cacheReadTokens: null, cacheWriteTokens: null },
        cancelled: false,
        notice: null,
      }),
    });
    dialog.open.mockResolvedValue(["C:\\audio\\intervista.m4a", "C:\\doc\\note.txt"]);
    await render(
      <ChatArea
        status={RUNTIME as never}
        providers={[]}
        activeModel={{ kind: "local" }}
        onModelChange={() => {}}
        preset={{ sampling: SAMPLING, load: LOAD, systemPrompt: "" } as never}
        onPresetChange={() => {}}
        onOpenModels={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await click(container.querySelector<HTMLButtonElement>('button[aria-label="Allega file"]')!);
    // Solo il file audio si trascrive; il testo si legge all'invio come sempre.
    expect(calls("start_transcription")).toHaveLength(1);
    expect(calls("start_transcription")[0].args).toEqual({
      path: "C:\\audio\\intervista.m4a",
      forceCpu: false,
      attachment: true,
    });
    expect(text()).toContain("trascrizione 50%");

    const box = container.querySelector<HTMLTextAreaElement>('textarea[aria-label="Messaggio"]')!;
    await type(box, "Riassumi l'intervista");
    expect(button("Invia").disabled).toBe(true);

    phase = "done";
    await settle(1100);
    expect(text()).toContain("trascritto");
    expect(button("Invia").disabled).toBe(false);
    await click(button("Invia"));
    expect(calls("send_message")[0].args).toMatchObject({ attachments: ["trascrizione:7", "C:\\doc\\note.txt"] });
    expect(calls("dismiss_transcription")[0].args).toEqual({ id: 7 });
  }, 30_000);

  it("cambiando pagina allegati e testo restano, e la trascrizione continua", async () => {
    Object.assign(backend.handlers, {
      list_conversations: () => [],
      conversation_tools: () => TOOLS,
      tool_defaults: () => TOOLS,
      start_transcription: () => 11,
      transcription_activity: () => activity([job({ id: 11, attachment: true })]),
    });
    dialog.open.mockResolvedValue(["C:\\audio\\riunione.mp3", "C:\\doc\\note.txt"]);
    const chat = (active: boolean) => (
      <ChatArea
        active={active}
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
    await render(chat(true));
    await click(container.querySelector<HTMLButtonElement>('button[aria-label="Allega file"]')!);
    await type(container.querySelector<HTMLTextAreaElement>('textarea[aria-label="Messaggio"]')!, "Riassumi");
    // L'app nasconde la pagina (un'altra è in primo piano) e poi la rimostra.
    await act(async () => root.render(chat(false)));
    await act(async () => root.render(chat(true)));
    await settle();
    expect(text()).toContain("riunione.mp3");
    expect(text()).toContain("note.txt");
    expect(container.querySelector<HTMLTextAreaElement>('textarea[aria-label="Messaggio"]')!.value).toBe("Riassumi");
    expect(calls("dismiss_transcription")).toHaveLength(0);
    expect(calls("start_transcription")).toHaveLength(1);
    // La barra degli strumenti resta una sola anche dopo più ritorni.
    for (let i = 0; i < 3; i++) {
      await act(async () => root.render(chat(false)));
      await act(async () => root.render(chat(true)));
      await settle();
    }
    expect(container.querySelectorAll(".tools-bar")).toHaveLength(1);
  });

  it("chiudendo la chat la trascrizione dell'allegato si ferma", async () => {
    Object.assign(backend.handlers, {
      list_conversations: () => [],
      conversation_tools: () => TOOLS,
      tool_defaults: () => TOOLS,
      start_transcription: () => 9,
      transcription_activity: () => activity([job({ id: 9, attachment: true })]),
    });
    dialog.open.mockResolvedValue(["C:\\audio\\lunga.mp3"]);
    await render(
      <ChatArea
        status={RUNTIME as never}
        providers={[]}
        activeModel={{ kind: "local" }}
        onModelChange={() => {}}
        preset={{ sampling: SAMPLING, load: LOAD, systemPrompt: "" } as never}
        onPresetChange={() => {}}
        onOpenModels={() => {}}
        onOpenSettings={() => {}}
      />,
    );
    await click(container.querySelector<HTMLButtonElement>('button[aria-label="Allega file"]')!);
    expect(calls("dismiss_transcription")).toHaveLength(0);
    // Se la chat si smonta davvero, il lavoro non resta orfano.
    // (Un secondo `unmount`, dopo la prova, non fa nulla.)
    await act(async () => root.unmount());
    expect(calls("dismiss_transcription")[0]?.args).toEqual({ id: 9 });
  });
});
