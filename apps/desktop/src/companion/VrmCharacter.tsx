// Il personaggio VRM nella finestra del companion (ADR 0033, fase 5). Si
// carica solo con un personaggio VRM: three.js e three-vrm stanno in un pezzo
// a parte (vedi `Companion.tsx`).

import { useEffect, useRef, type HTMLAttributes } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { companionApi, type AvatarVrm, type CompanionVoiceEvent, type HitArea } from "./api";
import { VrmStage } from "./vrmStage";

/** Ogni quanto si chiede dove sta il mouse, per lo sguardo. */
const CURSOR_MS = 100;

export type VrmCharacterProps = {
  avatar: AvatarVrm;
  state: string;
  direction: number;
  /** Sta parlando con la sua voce: la bocca segue il volume. */
  speaking: boolean;
  width: number;
  height: number;
  /** La larghezza in cui si disegna il modello: diversa da `width` quando
   * altezza e larghezza sono state cambiate in modo diverso (la tela si allunga). */
  renderWidth: number;
  /** Quanto veloce cammina, in pixel CSS della finestra al secondo (0 = fermo). */
  walkSpeed: number;
  /** Il punto da indicare, in pixel CSS della finestra (anche fuori). */
  point: [number, number] | null;
  /** Il rettangolo del personaggio nella finestra, per i clic. */
  onArea: (area: HitArea | null) => void;
  onError: (error: string) => void;
  /** Clic, trascinamento e menu, come per l'immagine. */
  pointer: HTMLAttributes<HTMLDivElement>;
};

export default function VrmCharacter({
  avatar,
  state,
  direction,
  speaking,
  width,
  height,
  renderWidth,
  walkSpeed,
  point,
  onArea,
  onError,
  pointer,
}: VrmCharacterProps) {
  const boxRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stageRef = useRef<VrmStage | null>(null);
  const speakingRef = useRef(speaking);
  speakingRef.current = speaking;
  const callbacks = useRef({ onArea, onError });
  callbacks.current = { onArea, onError };
  const sleeping = state === "sleep";
  const sleepingRef = useRef(sleeping);
  sleepingRef.current = sleeping;
  const latest = useRef({ renderWidth, height, state, direction, emotions: avatar.emotions });
  latest.current = { renderWidth, height, state, direction, emotions: avatar.emotions };  /** Quanto la tela è allungata in orizzontale rispetto al disegno. */
  const stretch = useRef(1);
  stretch.current = renderWidth > 0 ? width / renderWidth : 1;

  // Il modello: si carica una volta per personaggio, su una tela nuova ogni
  // volta (una tela il cui WebGL è stato chiuso non ne dà un altro: succede
  // quando React monta il componente due volte).
  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const canvas = document.createElement("canvas");
    box.prepend(canvas);
    canvasRef.current = canvas;
    let stage: VrmStage;
    try {
      stage = new VrmStage(canvas);
    } catch (e) {
      // Niente WebGL (scheda video o driver): si torna a Pino.
      canvas.remove();
      callbacks.current.onError(String(e));
      return;
    }
    stageRef.current = stage;
    const now = latest.current;
    stage.setSize(now.renderWidth, now.height);
    stage.set({ state: now.state, direction: now.direction, emotions: now.emotions });
    getCurrentWindow()
      .outerPosition()
      .then((p) => stage.setWindowPosition(p.x, p.y))
      .catch(() => {});
    stage.onBounds = (rect) => {
      const box = canvas.getBoundingClientRect();
      const k = stretch.current;
      callbacks.current.onArea({ x: box.left + rect.x * k, y: box.top + rect.y, width: rect.width * k, height: rect.height });
    };
    let cancelled = false;
    companionApi
      .vrm(avatar.id)
      .then((data) => (cancelled ? undefined : stage.load(data)))
      .catch((e) => {
        if (!cancelled) callbacks.current.onError(String(e));
      });
    return () => {
      cancelled = true;
      stage.dispose();
      canvas.remove();
      stageRef.current = null;
      canvasRef.current = null;
      callbacks.current.onArea(null);
    };
  }, [avatar.id]);

  useEffect(() => {
    stageRef.current?.setSize(renderWidth, height);
  }, [renderWidth, height]);

  useEffect(() => {
    const k = stretch.current;
    // Il punto da indicare, dalla finestra alla tela (che può essere allungata).
    const box = canvasRef.current?.getBoundingClientRect();
    const target: [number, number] | null =
      point && box ? [(point[0] - box.left) / k, point[1] - box.top] : null;
    stageRef.current?.set({ state, direction, emotions: avatar.emotions, walkSpeed: walkSpeed / k, point: target });
  }, [state, direction, avatar.emotions, walkSpeed, point]);

  // La bocca, la finestra che si sposta e il mouse.
  useEffect(() => {
    const offs = [
      listen<CompanionVoiceEvent>("voice", ({ payload }) => {
        if (payload.type === "output" && speakingRef.current) stageRef.current?.setMouthLevel(payload.level);
      }),
      getCurrentWindow().onMoved(({ payload }) => stageRef.current?.setWindowPosition(payload.x, payload.y)),
    ];
    let busy = false;
    const timer = window.setInterval(async () => {
      const canvas = canvasRef.current;
      if (busy || !canvas || sleepingRef.current) return;
      busy = true;
      try {
        const [x, y] = await companionApi.cursor();
        const box = canvas.getBoundingClientRect();
        stageRef.current?.setCursor([(x - box.left) / stretch.current, y - box.top]);
      } catch {
        stageRef.current?.setCursor(null);
      }
      busy = false;
    }, CURSOR_MS);
    return () => {
      window.clearInterval(timer);
      offs.forEach((off) => off.then((f) => f()));
    };
  }, []);

  return (
    <div
      ref={boxRef}
      className="companion-character companion-vrm"
      style={{ width, height }}
      title={avatar.name}
      role="img"
      aria-label={avatar.name}
      {...pointer}
    >
      {/* La tela la mette l'effetto qui sopra. */}
      {sleeping && (
        <span className="companion-zzz" aria-hidden="true">
          z<span>z</span>
          <span>z</span>
        </span>
      )}
    </div>
  );
}
