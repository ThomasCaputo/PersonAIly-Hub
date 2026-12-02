// @vitest-environment happy-dom
//
// Prove della pagina Sintesi vocale (ADR 0039): il nome proposto per il file,
// la richiesta mandata al nucleo con voce, lingua, velocità e formato, la
// licenza della voce scelta e i lavori in corso. Al posto del nucleo c'è un
// finto `invoke` di Tauri, come in `voice.test.tsx`.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Handler = (args: Record<string, unknown>) => unknown;

const backend = vi.hoisted(() => ({
  handlers: {} as Record<string, Handler>,
  calls: [] as { cmd: string; args: Record<string, unknown> }[],
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
    backend.calls.push({ cmd, args });
    const handler = backend.handlers[cmd];
    if (handler) return handler(args);
    return null;
  },
  Channel: class {
    onmessage: (event: unknown) => void = () => {};
  },
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const dialog = await import("@tauri-apps/plugin-dialog");
const { SpeechArea, suggestedName } = await import("./areas/SpeechArea");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const VOICES = [
  { engine: "windows", id: "W-ELSA", name: "Microsoft Elsa", language: "it", license: null, licenseUrl: null, commercial: null },
  {
    engine: "piper",
    id: "it_IT-miro-high",
    name: "Miro",
    language: "it",
    license: "CC BY-NC-SA 4.0",
    licenseUrl: "https://example.org",
    commercial: false,
  },
];

let root: Root;
let container: HTMLElement;

async function render() {
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
  await act(async () => root.render(<SpeechArea />));
}

function button(label: string): HTMLButtonElement {
  const found = [...container.querySelectorAll("button")].find((b) => b.textContent === label);
  if (!found) throw new Error(`pulsante "${label}" non trovato`);
  return found;
}

async function type(element: HTMLTextAreaElement | HTMLSelectElement, value: string) {
  const proto = element instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLSelectElement.prototype;
  Object.getOwnPropertyDescriptor(proto, "value")?.set?.call(element, value);
  await act(async () => {
    element.dispatchEvent(new Event(element instanceof HTMLTextAreaElement ? "input" : "change", { bubbles: true }));
  });
}

beforeEach(() => {
  backend.calls = [];
  backend.handlers = {
    speech_voices: () => VOICES,
    speech_jobs: () => [],
    voice_settings: () => ({ rate: 1.2 }),
  };
});

afterEach(() => {
  if (!container) return;
  act(() => root.unmount());
  container.remove();
});

describe("nome proposto", () => {
  it("prende le prime parole, senza segni del Markdown", () => {
    expect(suggestedName("# Capitolo uno: l'inizio\nC'era una volta")).toBe("Capitolo uno l'inizio C'era una volta");
    expect(suggestedName("```\n```")).toBe("sintesi");
  });
});

describe("pagina Sintesi vocale", () => {
  it("manda al nucleo testo, voce, lingua, velocità e formato", async () => {
    vi.mocked(dialog.save).mockResolvedValue("C:\\Audio\\prova.mp3");
    backend.handlers.start_speech_file = () => 1;
    await render();
    expect(button("Crea il file…").disabled).toBe(true);

    await type(container.querySelector("#speech-text")!, "Ciao a tutti.");
    await type(container.querySelector("#speech-voice")!, "piper:it_IT-miro-high");
    await type(container.querySelector("#speech-language")!, "it");
    // La licenza della voce scelta, e che non permette l'uso commerciale.
    expect(container.textContent).toContain("CC BY-NC-SA 4.0");
    expect(container.textContent).toContain("Non permette l'uso commerciale");

    await act(async () => button("Crea il file…").click());
    expect(vi.mocked(dialog.save).mock.calls[0][0]?.defaultPath).toBe("Ciao a tutti.mp3");
    const call = backend.calls.find((c) => c.cmd === "start_speech_file");
    expect(call?.args.request).toEqual({
      text: "Ciao a tutti.",
      destination: "C:\\Audio\\prova.mp3",
      format: "mp3",
      voice: { engine: "piper", id: "it_IT-miro-high" },
      language: "it",
      rate: 1.2,
    });
  });

  it("mostra l'avanzamento di un lavoro e lo interrompe", async () => {
    backend.handlers.speech_jobs = () => [
      {
        id: 7,
        destination: "C:\\Audio\\libro.mp3",
        fileName: "libro.mp3",
        format: "mp3",
        phase: "running",
        done: 30,
        total: 120,
        audioSecs: 95,
        elapsedSecs: 15,
        voiceName: "Paola",
        language: "it",
        source: "tool",
        sizeBytes: null,
        error: null,
      },
    ];
    await render();
    expect(container.textContent).toContain("Frase 30 di 120 · 1:35 di audio · circa 0:45 alla fine");
    expect(container.textContent).toContain("chiesto da un modello");
    await act(async () => button("Interrompi").click());
    expect(backend.calls.some((c) => c.cmd === "cancel_speech_job" && c.args.id === 7)).toBe(true);
  });
});
