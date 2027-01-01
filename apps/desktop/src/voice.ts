// Scorciatoia da tastiera per "premi e parla" (ADR 0032): come si scrive e
// come si riconosce. Si salva come "Ctrl+Alt+Shift+Tasto", con i
// modificatori sempre in quest'ordine.

type KeyLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

const MODIFIERS = ["Control", "Alt", "Shift", "Meta", "AltGraph", "OS"];

/** Il nome del tasto principale, senza modificatori. */
function keyName(e: KeyLike): string | null {
  if (MODIFIERS.includes(e.key)) return null;
  if (e.code === "Space" || e.key === " ") return "Space";
  if (e.code && /^Digit[0-9]$/.test(e.code)) return e.code.slice(5);
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key;
}

/** Divide una scorciatoia nei suoi modificatori e nel tasto finale (gestisce anche `+` e `Ctrl++`). */
export function parseShortcut(shortcut: string): { modifiers: string[]; key: string } | null {
  if (!shortcut) return null;
  const modifiers: string[] = [];
  let rest = shortcut;
  for (const mod of ["Ctrl", "Alt", "Shift", "Meta"]) {
    const prefix = `${mod}+`;
    if (rest.startsWith(prefix) && rest.length > prefix.length) {
      modifiers.push(mod);
      rest = rest.slice(prefix.length);
    }
  }
  return rest ? { modifiers, key: rest } : null;
}

/** `true` se la scorciatoia è un singolo carattere o Spazio senza modificatori (non deve rubare la scrittura nei campi di testo). */
export function isCharacterOnlyShortcut(shortcut: string): boolean {
  const parsed = parseShortcut(shortcut);
  return (
    parsed !== null &&
    parsed.modifiers.length === 0 &&
    (parsed.key.length === 1 || parsed.key === "Space")
  );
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
  const parsed = parseShortcut(shortcut);
  if (!parsed) return false;
  const modifier = { Control: "Ctrl", Alt: "Alt", Shift: "Shift", Meta: "Meta" }[e.key];
  if (modifier !== undefined && parsed.modifiers.includes(modifier)) return true;
  const name =
    e.code === "Space" || e.key === " "
      ? "Space"
      : e.code && /^Digit[0-9]$/.test(e.code)
        ? e.code.slice(5)
        : e.key.length === 1
          ? e.key.toUpperCase()
          : e.key;
  if (name === parsed.key) return true;
  if (parsed.key.length === 1 && e.code === `Key${parsed.key}`) return true;
  return false;
}

/** La scorciatoia scritta per chi la legge ("Ctrl+Spazio"). */
export function shortcutLabel(shortcut: string, space: string): string {
  const parsed = parseShortcut(shortcut);
  if (!parsed) return "";
  return [...parsed.modifiers, parsed.key === "Space" ? space : parsed.key].join("+");
}
