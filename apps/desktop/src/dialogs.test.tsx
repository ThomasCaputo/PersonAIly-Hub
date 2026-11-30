// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";

const { message } = vi.hoisted(() => ({ message: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ message }));
vi.mock("./api", () => ({ api: {} }));

import { confirmAction } from "./dialogs";
import MarkdownRenderer from "./components/MarkdownRenderer";

describe("conferme nell'app Tauri", () => {
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    message.mockReset();
  });

  it("con «Annulla» la risposta è no, e si aspetta la finestra", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    message.mockResolvedValue("Annulla");
    await expect(confirmAction("Eliminare?")).resolves.toBe(false);
    message.mockResolvedValue("Continua");
    await expect(confirmAction("Eliminare?")).resolves.toBe(true);
  });

  it("se la finestra non si apre la risposta è no", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    message.mockRejectedValue(new Error("dialog.message not allowed"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(confirmAction("Eliminare?")).resolves.toBe(false);
  });
});

describe("a capo nelle risposte", () => {
  it("una riga per verso, ma il codice resta com'è", () => {
    const html = renderToStaticMarkup(<MarkdownRenderer text={"uno\ndue\ntre\n\n```\na\nb\n```"} />);
    expect(html).toContain("uno<br/>\ndue<br/>\ntre");
    expect(html).not.toContain("a<br/>");
  });
});
