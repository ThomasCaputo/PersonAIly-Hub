// Finestre di conferma e di avviso.
//
// Nell'app Tauri `window.confirm` e `window.alert` sono sostituiti dal plugin
// dialog con funzioni asincrone: `confirm()` restituisce una Promise, che in
// `if (!window.confirm(...))` vale sempre "sì". Per questo si usano sempre
// queste due funzioni, da attendere con `await`. Fuori da Tauri (le prove con
// happy-dom) si ricade sulle funzioni del browser.

import { message } from "@tauri-apps/plugin-dialog";
import { t } from "./i18n";

const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/**
 * Chiede conferma all'utente. Restituisce `true` solo se ha scelto di
 * continuare; se la finestra non si apre, la risposta è "no".
 */
export async function confirmAction(text: string, danger = true): Promise<boolean> {
  if (!inTauri()) return Boolean(window.confirm(text));
  const ok = t("Continua");
  try {
    const answer = await message(text, {
      title: "PersonAIly Hub",
      kind: danger ? "warning" : "info",
      buttons: { ok, cancel: t("Annulla") },
    });
    return answer === ok;
  } catch (error) {
    console.error("Finestra di conferma non disponibile:", error);
    return false;
  }
}

/** Mostra un avviso con il solo pulsante OK. */
export async function showAlert(text: string): Promise<void> {
  if (!inTauri()) {
    window.alert(text);
    return;
  }
  try {
    await message(text, { title: "PersonAIly Hub", kind: "error" });
  } catch (error) {
    console.error("Finestra di avviso non disponibile:", error);
  }
}
