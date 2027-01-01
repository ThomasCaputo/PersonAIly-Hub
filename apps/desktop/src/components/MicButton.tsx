import { useEffect, useRef, useState } from "react";
import { api, onVoiceEvent } from "../api";
import { t } from "../i18n";
import { isCharacterOnlyShortcut, matchesShortcut, releasesShortcut, shortcutLabel } from "../voice";

/** Come va il microfono. */
export type MicState = "idle" | "starting" | "recording" | "transcribing";

type Props = {
  disabled: boolean;
  /** Il tasto da tenere premuto per parlare; vuoto = solo il pulsante. */
  shortcut: string;
  /** Il testo detto (mai vuoto). */
  onText: (text: string) => void;
  onError: (error: string) => void;
  /** Avvisi che non sono errori (niente parlato, limite di durata). */
  onNotice: (notice: string) => void;
};

/**
 * Premi e parla (ADR 0032): il microfono è acceso solo mentre si tiene premuto
 * il pulsante (o la scorciatoia). Quando lo si lascia, il nucleo trascrive e
 * il testo arriva nella casella del messaggio.
 */
export function MicButton({ disabled, shortcut, onText, onError, onNotice }: Props) {
  const [state, setState] = useState<MicState>("idle");
  const [level, setLevel] = useState(0);
  const stateRef = useRef<MicState>("idle");
  // Lasciato mentre il microfono si stava ancora aprendo: si chiude appena è aperto.
  const releaseWanted = useRef(false);
  const heldByKey = useRef(false);
  // Le funzioni dell'ultimo disegno: chi chiama dopo un `await` non usa quelle vecchie.
  const handlers = useRef({ onText, onError, onNotice });
  handlers.current = { onText, onError, onNotice };

  const change = (next: MicState) => {
    stateRef.current = next;
    setState(next);
    if (next !== "recording") setLevel(0);
  };

  const finish = async () => {
    change("transcribing");
    try {
      const text = (await api.stopDictation()).trim();
      if (text) handlers.current.onText(text);
      else handlers.current.onNotice(t("Non ho sentito parlare: riprova più vicino al microfono."));
    } catch (e) {
      handlers.current.onError(String(e));
    } finally {
      change("idle");
    }
  };

  const press = async () => {
    if (disabled || stateRef.current !== "idle") return;
    releaseWanted.current = false;
    change("starting");
    try {
      await api.startDictation();
    } catch (e) {
      change("idle");
      handlers.current.onError(String(e));
      return;
    }
    change("recording");
    if (releaseWanted.current) await finish();
  };

  const release = async () => {
    if (stateRef.current === "starting") releaseWanted.current = true;
    else if (stateRef.current === "recording") await finish();
  };

  // Livello del microfono e limite dei 5 minuti.
  useEffect(() => {
    let stop: (() => void) | null = null;
    let gone = false;
    onVoiceEvent((event) => {
      if (event.type === "level" && stateRef.current === "recording") setLevel(event.level);
      if (event.type === "recordingLimit") {
        handlers.current.onNotice(t("Hai parlato per 5 minuti: il resto non è stato registrato."));
      }
    }).then((unlisten) => {
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  // La scorciatoia, tenuta premuta in qualsiasi punto della finestra.
  useEffect(() => {
    if (!shortcut) return;
    const charOnly = isCharacterOnlyShortcut(shortcut);
    const down = (e: KeyboardEvent) => {
      if (e.repeat || !matchesShortcut(e, shortcut)) return;
      if (
        charOnly &&
        e.target instanceof Element &&
        e.target.closest('input, textarea, select, [contenteditable="true"]')
      ) {
        return;
      }
      e.preventDefault();
      heldByKey.current = true;
      void press();
    };
    const up = (e: KeyboardEvent) => {
      if (!heldByKey.current || !releasesShortcut(e, shortcut)) return;
      e.preventDefault();
      heldByKey.current = false;
      void release();
    };
    // Cambiando finestra il tasto lasciato non arriva: si chiude lo stesso.
    const blur = () => {
      if (!heldByKey.current) return;
      heldByKey.current = false;
      void release();
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("blur", blur);
    return () => {
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", blur);
      if (heldByKey.current) {
        heldByKey.current = false;
        releaseWanted.current = false;
        if (stateRef.current === "recording" || stateRef.current === "starting") {
          change("idle");
          api.cancelDictation().catch(() => {});
        }
      }
    };
    // `press` e `release` leggono lo stato dai riferimenti: basta la scorciatoia.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shortcut, disabled]);

  // Lasciando la pagina con il microfono acceso, lo si spegne senza trascrivere.
  useEffect(
    () => () => {
      if (stateRef.current === "recording" || stateRef.current === "starting") {
        api.cancelDictation().catch(() => {});
      }
    },
    [],
  );

  const live = state === "recording" || state === "starting";
  const label = live
    ? t("Sto ascoltando: lascia per finire")
    : state === "transcribing"
      ? t("Sto trascrivendo…")
      : shortcut
        ? t("Tieni premuto per parlare ({key})", { key: shortcutLabel(shortcut, t("Spazio")) })
        : t("Tieni premuto per parlare");

  return (
    <button
      type="button"
      className={`btn mic-button ${live ? "recording" : ""} ${state === "transcribing" ? "busy" : ""}`}
      title={label}
      aria-label={label}
      aria-pressed={live}
      disabled={disabled && state === "idle"}
      style={live ? { ["--mic-level" as string]: String(Math.min(1, level * 3)) } : undefined}
      onPointerDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        e.currentTarget.setPointerCapture?.(e.pointerId);
        void press();
      }}
      onPointerUp={() => void release()}
      onPointerCancel={() => void release()}
      onKeyDown={(e) => {
        if ((e.key === " " || e.key === "Enter") && !e.repeat) {
          e.preventDefault();
          void press();
        }
      }}
      onKeyUp={(e) => {
        if (e.key === " " || e.key === "Enter") {
          e.preventDefault();
          void release();
        }
      }}
    >
      {state === "transcribing" ? (
        <span className="spinner" aria-hidden="true" />
      ) : (
        <svg
          width="18"
          height="18"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2"
          strokeLinecap="round"
          strokeLinejoin="round"
          aria-hidden="true"
        >
          <rect x="9" y="3" width="6" height="11" rx="3" />
          <path d="M5 11a7 7 0 0 0 14 0" />
          <path d="M12 18v3" />
        </svg>
      )}
      {live && <span className="mic-level" aria-hidden="true" />}
    </button>
  );
}
