// @vitest-environment happy-dom
//
// La riga di un risultato mostra anche la chiamata: il pensiero di
// sequentialthinking (che il server non ripete) e gli argomenti delle altre.

import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Message, ToolCall } from "../api";

const invokeMock = vi.fn(async (cmd: string) => {
  if (cmd === "media_item_image") return new Uint8Array([137, 80, 78, 71]).buffer;
  return null;
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock, Channel: class {} }));
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({}) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: async () => null, save: async () => null }));

const { ToolResult, callsById } = await import("./ChatArea");

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const message = (over: Partial<Message>): Message =>
  ({
    id: 1,
    role: "tool",
    content: "",
    toolCalls: [],
    toolCallId: "c1",
    toolName: "mcp__x__sequentialthinking",
    isError: false,
    attachments: [],
    parentId: null,
    siblings: [],
    ...over,
  }) as Message;

let root: Root | null = null;
let host: HTMLElement | null = null;
afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
});

function render(result: Message, call?: ToolCall) {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => root!.render(<ToolResult message={result} call={call} />));
  return host;
}

describe("ToolResult", () => {
  it("mostra il pensiero al posto dei contatori", () => {
    const counters = '{\n  "thoughtNumber": 1,\n  "totalThoughts": 3\n}';
    const call: ToolCall = { id: "c1", name: "mcp__x__sequentialthinking", arguments: { thought: "Apro la scatola «Misto».", thoughtNumber: 1 } };
    const el = render(message({ content: counters }), call);
    expect(el.querySelector("summary")!.textContent).toContain("Apro la scatola «Misto».");
    expect(el.querySelector(".tool-thought")!.textContent).toBe("Apro la scatola «Misto».");
    expect(el.textContent).toContain('"thoughtNumber": 1');
  });

  it("mostra gli argomenti delle altre chiamate e una riga sola di anteprima", () => {
    const call: ToolCall = { id: "c1", name: "mcp__x__create_entities", arguments: { entities: [{ name: "Utente" }] } };
    const el = render(message({ content: '[\n  {\n    "name": "Utente"\n  }\n]', toolName: "mcp__x__create_entities" }), call);
    expect(el.querySelector("summary")!.textContent).toContain('[ { "name": "Utente" } ]');
    expect(el.querySelector(".tool-thought")).toBeNull();
    expect(el.querySelectorAll("pre")).toHaveLength(2);
  });

  it("senza chiamata mostra solo il risultato", () => {
    const el = render(message({ content: "Risultati per \"x\":" }));
    expect(el.querySelectorAll("pre")).toHaveLength(1);
  });

  it("ritrova le chiamate per id", () => {
    const calls = callsById([message({ role: "assistant", toolCalls: [{ id: "a", name: "n", arguments: {} }] })]);
    expect(calls.get("a")?.name).toBe("n");
    expect(calls.get("b")).toBeUndefined();
  });

  it("mostra subito in chat l'immagine creata da create_image", async () => {
    invokeMock.mockClear();
    const createObj = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:img-42");
    const revokeObj = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {});
    const call: ToolCall = { id: "c1", name: "create_image", arguments: { prompt: "un pino" } };
    const el = render(
      message({
        toolName: "create_image",
        content: "Creata l'immagine media:42 (1024×1024, modello: Z-Image Turbo Q4_K).",
        mediaIds: [42],
      }),
      call,
    );
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
    const img = el.querySelector<HTMLImageElement>(".tool-media-image");
    expect(img).not.toBeNull();
    expect(img!.getAttribute("src")).toBe("blob:img-42");
    const revealBtn = el.querySelector<HTMLButtonElement>(".tool-media-card button");
    expect(revealBtn?.textContent).toBe("Mostra nella cartella");
    await act(async () => revealBtn!.click());
    expect(invokeMock).toHaveBeenCalledWith("reveal_media_item", { id: 42 });
    createObj.mockRestore();
    revokeObj.mockRestore();
  });
});
