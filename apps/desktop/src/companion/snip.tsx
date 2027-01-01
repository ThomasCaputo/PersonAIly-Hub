// La finestra che copre lo schermo per scegliere che cosa far guardare al
// companion (ADR 0033): trascini un rettangolo; Invio o un clic senza
// trascinare mandano tutto lo schermo; Esc annulla.

import React, { useEffect, useRef, useState } from "react";
import ReactDOM from "react-dom/client";
import { companionApi } from "./api";
import { applyLanguage, isLang, t } from "../i18n";
import "./snip.css";

type Point = { x: number; y: number };

/** Sotto questa grandezza (in pixel CSS) un trascinamento è un clic. */
const MIN_SIDE = 8;

function rect(a: Point, b: Point) {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  };
}

function Snip() {
  const [start, setStart] = useState<Point | null>(null);
  const [end, setEnd] = useState<Point | null>(null);
  const [, setLanguageTick] = useState(0);
  const finished = useRef(false);
  const startRef = useRef<Point | null>(null);
  startRef.current = start;

  const finish = (area: ReturnType<typeof rect> | null, cancelled: boolean) => {
    if (finished.current) return;
    finished.current = true;
    companionApi.snipDone(area, cancelled).catch(() => {});
  };

  useEffect(() => {
    companionApi
      .language()
      .then((lang) => {
        if (isLang(lang)) {
          applyLanguage(lang);
          setLanguageTick((n) => n + 1);
        }
      })
      .catch(() => {});
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") finish(null, true);
      else if (e.key === "Enter") finish(null, false);
    };
    const onWindowMouseUp = (e: MouseEvent) => {
      if (e.button !== 0 || !startRef.current) return;
      const area = rect(startRef.current, { x: e.clientX, y: e.clientY });
      const small = area.width < MIN_SIDE || area.height < MIN_SIDE;
      finish(small ? null : area, false);
    };
    // Passando a un'altra finestra la scelta si annulla: su Linux il window manager
    // può emettere un `blur` transitorio nei primi istanti di apertura a tutto schermo.
    const onBlur = () => finish(null, true);
    const blurTimer = window.setTimeout(() => window.addEventListener("blur", onBlur), 250);
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onWindowMouseUp);
    return () => {
      window.clearTimeout(blurTimer);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onWindowMouseUp);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  const box = start && end ? rect(start, end) : null;

  return (
    <div
      className={box ? "snip-stage" : "snip-stage snip-dim"}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        setStart({ x: e.clientX, y: e.clientY });
        setEnd({ x: e.clientX, y: e.clientY });
      }}
      onMouseMove={(e) => {
        if (start && e.buttons & 1) setEnd({ x: e.clientX, y: e.clientY });
      }}
      onMouseUp={(e) => {
        if (!start) return;
        const area = rect(start, { x: e.clientX, y: e.clientY });
        const small = area.width < MIN_SIDE || area.height < MIN_SIDE;
        finish(small ? null : area, false);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        finish(null, true);
      }}
    >
      {box && (
        <div className="snip-box" style={{ left: box.x, top: box.y, width: box.width, height: box.height }} />
      )}
      <p className="snip-hint">
        {t("Trascina per scegliere la zona da far guardare · Invio o un clic: tutto lo schermo · Esc: annulla")}
      </p>
    </div>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Snip />
  </React.StrictMode>,
);
