import { useEffect, useRef, useState, type ReactNode } from "react";
import { t } from "../i18n";

/** Icone a tratto, del colore del testo: come quelle del resto dell'app. */
function Icon({ children }: { children: ReactNode }) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}

const COPY = (
  <Icon>
    <rect x="9" y="9" width="12" height="12" rx="2" />
    <path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1" />
  </Icon>
);
const DONE = (
  <Icon>
    <path d="M5 12l5 5L20 7" />
  </Icon>
);
const BRANCH = (
  <Icon>
    <circle cx="6" cy="5" r="2" />
    <circle cx="6" cy="19" r="2" />
    <circle cx="18" cy="8" r="2" />
    <path d="M6 7v10" />
    <path d="M18 10c0 4-6 3-11.5 7" />
  </Icon>
);
const RETRY = (
  <Icon>
    <path d="M3 12a9 9 0 0 1 15.5-6.2L21 8" />
    <path d="M21 3v5h-5" />
    <path d="M21 12a9 9 0 0 1-15.5 6.2L3 16" />
    <path d="M3 21v-5h5" />
  </Icon>
);
const EDIT = (
  <Icon>
    <path d="M12 20h9" />
    <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" />
  </Icon>
);

const SPEAK = (
  <Icon>
    <path d="M11 5 6 9H3v6h3l5 4z" />
    <path d="M15.5 8.5a5 5 0 0 1 0 7" />
    <path d="M18.5 5.5a9 9 0 0 1 0 13" />
  </Icon>
);
const STOP = (
  <Icon>
    <rect x="6" y="6" width="12" height="12" rx="1" />
  </Icon>
);

/** Quanto resta la spunta dopo aver copiato. */
const COPIED_MS = 1500;

type Props = {
  /** Il testo da copiare. */
  text: string;
  /** Assenti: il pulsante non c'è (per esempio mentre il modello risponde). */
  onBranch?: () => void;
  onRetry?: () => void;
  onEdit?: () => void;
  /** Legge il messaggio ad alta voce (ADR 0032). */
  onRead?: () => void;
  /** Lo si sta leggendo: il pulsante diventa "Ferma". */
  reading?: boolean;
};

/**
 * Sotto un messaggio, visibili al passaggio del mouse: copia, ramifica in una
 * chat nuova e, a seconda del messaggio, riprova o modifica.
 */
export function MessageActions({ text, onBranch, onRetry, onEdit, onRead, reading = false }: Props) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current);
  }, []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), COPIED_MS);
  };

  return (
    <div className="message-actions" role="toolbar" aria-label={t("Azioni sul messaggio")}>
      <button className="icon-btn" title={copied ? t("Copiato") : t("Copia")} aria-label={t("Copia")} onClick={copy}>
        {copied ? DONE : COPY}
      </button>
      {onRead && (
        <button
          className="icon-btn"
          title={reading ? t("Ferma la lettura") : t("Leggi ad alta voce")}
          aria-label={reading ? t("Ferma la lettura") : t("Leggi ad alta voce")}
          aria-pressed={reading}
          onClick={onRead}
        >
          {reading ? STOP : SPEAK}
        </button>
      )}
      {onEdit && (
        <button className="icon-btn" title={t("Modifica")} aria-label={t("Modifica")} onClick={onEdit}>
          {EDIT}
        </button>
      )}
      {onRetry && (
        <button className="icon-btn" title={t("Rigenera")} aria-label={t("Rigenera")} onClick={onRetry}>
          {RETRY}
        </button>
      )}
      {onBranch && (
        <button
          className="icon-btn"
          title={t("Ramifica in una nuova chat")}
          aria-label={t("Ramifica in una nuova chat")}
          onClick={onBranch}
        >
          {BRANCH}
        </button>
      )}
    </div>
  );
}
