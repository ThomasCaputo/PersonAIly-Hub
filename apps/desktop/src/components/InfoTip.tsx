import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { t } from "../i18n";

type Props = {
  /** Testo o contenuto esplicativo mostrato solo su richiesta (hover/focus/clic). */
  text?: ReactNode;
  children?: ReactNode;
  /** Etichetta accessibile del pulsante ⓘ (opzionale). */
  label?: string;
};

/**
 * Toggletip compatto ⓘ: sostituisce i lunghi blocchi di testo esplicativo
 * mantenendo le spiegazioni sempre raggiungibili con mouse, tocco o tastiera
 * (WCAG 1.4.13: hoverable, dismissible con Esc, posizionamento adattivo).
 */
export function InfoTip({ text, children, label }: Props) {
  const content = text ?? children;
  const id = useId();
  const [open, setOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [coords, setCoords] = useState<{ top: number; left: number; above: boolean } | null>(null);
  const btnRef = useRef<HTMLButtonElement>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const closeTimer = useRef<number | undefined>(undefined);

  const cancelClose = () => {
    if (closeTimer.current !== undefined) {
      window.clearTimeout(closeTimer.current);
      closeTimer.current = undefined;
    }
  };

  const scheduleClose = () => {
    if (pinned) return;
    cancelClose();
    closeTimer.current = window.setTimeout(() => setOpen(false), 120);
  };

  useEffect(() => () => cancelClose(), []);

  // Calcola la posizione ancorata al pulsante restando sempre dentro la finestra.
  useEffect(() => {
    if (!open || !btnRef.current) return;
    const place = () => {
      const rect = btnRef.current?.getBoundingClientRect();
      if (!rect) return;
      const tipW = Math.min(320, window.innerWidth - 24);
      const tipH = tipRef.current?.offsetHeight ?? 96;
      const spaceBelow = window.innerHeight - rect.bottom;
      const above = spaceBelow < tipH + 16 && rect.top > tipH + 16;
      const top = above ? Math.max(12, rect.top - tipH - 8) : Math.min(window.innerHeight - tipH - 12, rect.bottom + 8);
      const left = Math.max(12, Math.min(window.innerWidth - tipW - 12, rect.left + rect.width / 2 - tipW / 2));
      setCoords({ top, left, above });
    };
    place();
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    return () => {
      window.removeEventListener("resize", place);
      window.removeEventListener("scroll", place, true);
    };
  }, [open]);

  // Chiude con Escape o clic fuori.
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setOpen(false);
        setPinned(false);
      }
    };
    const onDown = (e: MouseEvent) => {
      const target = e.target as Node;
      if (!btnRef.current?.contains(target) && !tipRef.current?.contains(target)) {
        setOpen(false);
        setPinned(false);
      }
    };
    window.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onDown);
    };
  }, [open]);

  if (!content) return null;

  return (
    <span className="info-tip">
      <button
        ref={btnRef}
        type="button"
        className={open ? "info-tip-btn open" : "info-tip-btn"}
        aria-label={label ?? t("Informazioni")}
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onMouseEnter={() => {
          cancelClose();
          setOpen(true);
        }}
        onMouseLeave={scheduleClose}
        onFocus={() => {
          cancelClose();
          setOpen(true);
        }}
        onBlur={(e) => {
          if (!tipRef.current?.contains(e.relatedTarget as Node | null)) {
            setPinned(false);
            setOpen(false);
          }
        }}
        onClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          cancelClose();
          if (pinned && open) {
            setPinned(false);
            setOpen(false);
          } else {
            setPinned(true);
            setOpen(true);
          }
        }}
      >
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" aria-hidden="true">
          <circle cx="12" cy="12" r="10" />
          <path d="M12 16v-4" strokeLinecap="round" />
          <circle cx="12" cy="8" r="0.8" fill="currentColor" stroke="none" />
        </svg>
      </button>
      {open && (
        <div
          ref={tipRef}
          id={id}
          role="tooltip"
          className={coords?.above ? "info-tip-pop above" : "info-tip-pop"}
          style={coords ? { top: `${coords.top}px`, left: `${coords.left}px` } : undefined}
          onMouseEnter={cancelClose}
          onMouseLeave={scheduleClose}
        >
          {content}
        </div>
      )}
    </span>
  );
}
