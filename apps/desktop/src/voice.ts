// Scorciatoia da tastiera per "premi e parla" (ADR 0032): come si scrive e
// come si riconosce. Si salva come "Ctrl+Alt+Shift+Tasto", con i
// modificatori sempre in quest'ordine.

type KeyLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

const MODIFIERS = ["Control", "Alt", "Shift", "Meta", "AltGraph", "OS"];

/** Il nome del tasto principale, senza modificatori. */
function keyName(e: KeyLike): string | null {
  if (MODIFIERS.includes(e.key)) return null;
  if (e.code === "Space" || e.key === " ") return "Space";
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key;
}

/** La scorciatoia di un tasto premuto; `null` se è solo un modificatore. */
export function shortcutFromEvent(e: KeyLike): string | null {
  const key = keyName(e);
  if (!key) return null;
  const parts: string[] = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Meta");
  parts.push(key);
  return parts.join("+");
}

/** Il tasto premuto è la scorciatoia. */
export function matchesShortcut(e: KeyLike, shortcut: string): boolean {
  return shortcut !== "" && shortcutFromEvent(e) === shortcut;
}

/**
 * Il tasto lasciato chiude la scorciatoia tenuta premuta: il tasto principale
 * o uno dei suoi modificatori.
 */
export function releasesShortcut(e: Pick<KeyboardEvent, "key" | "code">, shortcut: string): boolean {
  if (!shortcut) return false;
  const parts = shortcut.split("+");
  const main = parts[parts.length - 1];
  const name = e.code === "Space" || e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  if (name === main) return true;
  const modifier = { Control: "Ctrl", Alt: "Alt", Shift: "Shift", Meta: "Meta" }[e.key];
  return modifier !== undefined && parts.slice(0, -1).includes(modifier);
}

/** La scorciatoia scritta per chi la legge ("Ctrl+Spazio"). */
export function shortcutLabel(shortcut: string, space: string): string {
  return shortcut
    .split("+")
    .map((part) => (part === "Space" ? space : part))
    .join("+");
}
