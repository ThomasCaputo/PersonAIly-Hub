import {
  Component,
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type HTMLAttributes,
  type RefObject,
  type ReactNode,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { currentMonitor, getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import {
  BUILTIN_COMPANION,
  CHARACTER,
  CHARACTER_SIZE_MAX,
  CHARACTER_SIZE_MIN,
  characterSize,
  COMPANION_SPEECH_KEY,
  companionApi,
  PAUSE_FOREVER,
  quietNow,
  screenPaused,
  VRM_TALL,
  type AvatarData,
  type CharacterSize,
  type CompanionSettings,
  type CompanionStreamEvent,
  type CompanionVoiceEvent,
  type Ground,
  type HitArea,
  type Occasion,
  type ScreenArea,
  type Snipped,
} from "./api";
import {
  bubbleText,
  groundY,
  imageFor,
  isGreeting,
  mirrored,
  moodState,
  MOUTH_OPEN_LEVEL,
  onGround,
  START_MOOD,
  step,
  takeEmotion,
  takeGesture,
  tick,
  walkBounds,
  withoutOpenTag,
  type Gesture,
  type Mood,
} from "./behavior";
import { applyLanguage, isLang, t, tc } from "../i18n";

/** Il personaggio VRM, con three.js: si scarica nella finestra solo se serve. */
const VrmCharacter = lazy(() => import("./VrmCharacter"));

/**
 * Velocità del cammino, in altezze del personaggio al secondo: cresce con la
 * grandezza, così un personaggio grande non scivola e uno piccolo non corre.
 * Un VRM fa passi veri, che devono coprire la strada.
 */
const WALK_SPEED = { images: 42 / CHARACTER, vrm: 0.25 };
/** Quanto ci mette a prendere il passo. */
const WALK_RAMP_MS = 500;
/** Al bordo dello schermo si gira sul posto prima di ripartire. */
const TURN_PAUSE_MS = 450;
/** Quanto dura un gesto: salutare, indicare. */
const GESTURE_MS = { wave: 2600, point: 3400 };
const FRAME_MS = 33;
/** Un trascinamento comincia dopo qualche pixel: prima è un clic. */
const DRAG_THRESHOLD = 4;
/** Dopo quanto tempo senza spostamenti un trascinamento è finito. */
const DRAG_END_MS = 260;
/** Il fumetto si chiude da solo dopo la risposta, se non lo stai usando. */
const BUBBLE_CLOSE_MS = 15000;
/** Quanto resta l'emozione dopo la risposta. */
const EMOTION_MS = 4000;

type Status = "idle" | "listening" | "thinking" | "answering";

type Bubble = {
  open: boolean;
  status: Status;
  /** Ciò che hai detto o scritto. */
  heard: string;
  /** La risposta, senza i segni delle emozioni. */
  reply: string;
  error: string | null;
  notice: string | null;
  request: { id: string; summary: string } | null;
  /** Parla di sua iniziativa (fase 4): sotto, «Meno spesso» e «Non ora». */
  spontaneous: Occasion | null;
  /** Immagini create in questa risposta da `create_image` / `edit_image` (ADR 0040). */
  mediaIds: number[];
};

const CLOSED: Bubble = {
  open: false,
  status: "idle",
  heard: "",
  reply: "",
  error: null,
  notice: null,
  request: null,
  spontaneous: null,
  mediaIds: [],
};

/** «Modifica altezza»: le misure che stai provando e se restano in proporzione. */
type Resize = CharacterSize & { lock: boolean };

/** Il passo dei cursori di «Modifica altezza». */
const SIZE_STEP = 0.05;

function clampSize(value: number): number {
  return Math.min(CHARACTER_SIZE_MAX, Math.max(CHARACTER_SIZE_MIN, Math.round(value * 100) / 100));
}

/** Un gesto in corso: fino a quando, il punto da indicare (pixel CSS della
 * finestra) e da che parte. */
type ActiveGesture = { kind: Gesture["kind"]; until: number; at: [number, number] | null; side: number };

/** Una carezza: un tocco nella parte alta del personaggio. */
const HEAD_SHARE = 0.25;

/** La finestra del companion: il personaggio che vive sul desktop (ADR 0033). */
export function Companion() {
  const [settings, setSettings] = useState<CompanionSettings | null>(null);
  const [avatar, setAvatar] = useState<AvatarData | null>(null);
  const [mood, setMood] = useState<Mood>(START_MOOD);
  /** Uno stato di un momento (felice dopo un clic, un'emozione) e fino a quando. */
  const [moment, setMoment] = useState<{ state: string; until: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const [grounded, setGrounded] = useState(false);
  const [bubble, setBubble] = useState<Bubble>(CLOSED);
  const [draft, setDraft] = useState("");
  const [speaking, setSpeaking] = useState(false);
  const [mouthOpen, setMouthOpen] = useState(false);
  /** Modalità fantasma: trasparente ai clic e un po' alla vista (fase 4). */
  const [ghost, setGhost] = useState(false);
  /** «Modifica altezza» aperto, con le misure provate. */
  const [resize, setResize] = useState<Resize | null>(null);
  /** Saluta o indica (anche mentre pensa o parla). */
  const [gesture, setGesture] = useState<ActiveGesture | null>(null);
  /** Quanto veloce sta camminando, in pixel logici al secondo (per i passi del VRM). */
  const [walkSpeed, setWalkSpeed] = useState(0);
  /** L'ultima cosa vista sullo schermo: la zona scelta, `null` = tutto lo
   * schermo, `undefined` = niente. Serve per sapere dove indicare. */
  const seenArea = useRef<ScreenArea | null | undefined>(undefined);
  /** Le misure da provare sulla finestra (null = quelle salvate): una
   * richiesta alla volta, sempre l'ultima, così non arrivano in disordine. */
  const trial = useRef<{ next: CharacterSize | null | undefined; busy: boolean }>({ next: undefined, busy: false });
  const trySize = useCallback(async (size: CharacterSize | null) => {
    const q = trial.current;
    q.next = size;
    if (q.busy) return;
    q.busy = true;
    while (q.next !== undefined) {
      const current = q.next;
      q.next = undefined;
      await companionApi.trySize(current).catch(() => {});
    }
    q.busy = false;
  }, []);
  const ghostRef = useRef(ghost);
  ghostRef.current = ghost;
  const [, setLanguageTick] = useState(0);
  const imgRef = useRef<HTMLImageElement>(null);
  /** Il rettangolo del personaggio VRM, calcolato da chi lo disegna. */
  const vrmArea = useRef<HitArea | null>(null);
  const bubbleRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const ground = useRef<Ground | null>(null);
  /** Ultime posizioni chieste dall'app (cammino o appoggio a terra): su X11 gli
   * eventi `onMoved` arrivano in ritardo e fuori passo con i frame a 33 ms. */
  const recentMoves = useRef<{ x: number; y: number; at: number }[]>([]);
  const recordProgrammaticMove = useCallback((x: number, y: number) => {
    const now = Date.now();
    recentMoves.current = [
      ...recentMoves.current.filter((m) => now - m.at < 1500).slice(-15),
      { x, y, at: now },
    ];
  }, []);
  const dragTimer = useRef<number | undefined>(undefined);
  const moodRef = useRef(mood);
  moodRef.current = mood;
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const avatarRef = useRef(avatar);
  avatarRef.current = avatar;
  const busy = bubble.status === "thinking" || bubble.status === "answering";
  const busyRef = useRef(busy);
  busyRef.current = busy;

  const load = useCallback(async () => {
    try {
      const [s, id, lang] = await Promise.all([companionApi.settings(), companionApi.active(), companionApi.language()]);
      if (isLang(lang)) {
        applyLanguage(lang);
        setLanguageTick((n) => n + 1);
      }
      setSettings(s);
      setAvatar(await companionApi.avatar(id));
    } catch (e) {
      console.error("companion non caricato:", e);
    }
  }, []);

  const refreshGround = useCallback(async () => {
    try {
      const g = await companionApi.ground();
      ground.current = g;
      setGrounded(onGround(g));
      return g;
    } catch {
      return null;
    }
  }, []);

  useEffect(() => {
    load();
    refreshGround();
    const off = listen<CompanionSettings>("companion-changed", () => {
      load();
      // La finestra può aver cambiato grandezza.
      window.setTimeout(refreshGround, 150);
    });
    return () => {
      off.then((f) => f());
    };
  }, [load, refreshGround]);

  // ── Parlare ──────────────────────────────────────────────────────────

  /**
   * Un gesto: salutare, oppure indicare. Il punto da indicare è in percentuale
   * di quello che ha visto (la zona scelta o lo schermo intero); senza punto,
   * il centro.
   */
  const doGesture = useCallback(async (g: Gesture) => {
    if (g.kind === "wave") {
      setGesture({ kind: "wave", until: Date.now() + GESTURE_MS.wave, at: null, side: 1 });
      return;
    }
    try {
      let area = seenArea.current ?? null;
      if (!area) {
        const monitor = await currentMonitor();
        if (!monitor) return;
        area = { x: monitor.position.x, y: monitor.position.y, width: monitor.size.width, height: monitor.size.height };
      }
      const [px, py] = g.at ?? [50, 50];
      const win = getCurrentWindow();
      const [origin, scale] = await Promise.all([win.outerPosition(), win.scaleFactor()]);
      const x = (area.x + (area.width * px) / 100 - origin.x) / scale;
      const y = (area.y + (area.height * py) / 100 - origin.y) / scale;
      setGesture({
        kind: "point",
        until: Date.now() + GESTURE_MS.point,
        at: [x, y],
        side: x >= window.innerWidth / 2 ? 1 : -1,
      });
    } catch {
      // Senza schermo o finestra non indica: non è grave.
    }
  }, []);

  /** Manda un messaggio; con `look` prima guarda lo schermo, tutto o la zona
   * scelta (il messaggio può mancare). */
  const send = useCallback(async (message: string, look = false, area: ScreenArea | null = null) => {
    const text = message.trim();
    if ((!text && !look) || busyRef.current) return;
    setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
    setBubble({ ...CLOSED, open: true, status: "thinking", heard: text || t("Guarda lo schermo") });
    setDraft("");
    if (look) seenArea.current = area;
    // Lo saluti: ti saluta con la mano, mentre pensa alla risposta.
    if (isGreeting(text)) doGesture({ kind: "wave" });
    let raw = "";
    let emotion: string | null = null;
    let gestured = false;
    const speak = settingsRef.current?.speak ?? false;
    const extra = Object.keys(avatarRef.current?.emotions ?? {});
    const show = (done: boolean) => {
      const gestureTaken = takeGesture(raw);
      if (gestureTaken.gesture && !gestured) {
        gestured = true;
        doGesture(gestureTaken.gesture);
      }
      const taken = takeEmotion(done ? gestureTaken.text : withoutOpenTag(gestureTaken.text), extra);
      if (taken.emotion && taken.emotion !== emotion) {
        emotion = taken.emotion;
        setMoment({ state: emotion, until: Date.now() + 60_000 });
      }
      const reply = bubbleText(taken.text);
      setBubble((b) => ({ ...b, status: done ? "idle" : "answering", reply }));
      if (speak) companionApi.speak(taken.text, done).catch((e) => setBubble((b) => ({ ...b, error: String(e) })));
    };
    try {
      const onEvent = (event: CompanionStreamEvent) => {
        if (event.type === "text") {
          raw += event.text;
          show(false);
        } else if (event.type === "toolRequest") {
          setBubble((b) => ({ ...b, request: { id: event.id, summary: event.summary } }));
        } else if (event.type === "media") {
          setBubble((b) => ({ ...b, mediaIds: b.mediaIds.includes(event.id) ? b.mediaIds : [...b.mediaIds, event.id] }));
        }
      };
      const notice = look ? await companionApi.look(text, area, onEvent) : await companionApi.send(text, onEvent);
      show(true);
      if (notice) setBubble((b) => ({ ...b, notice }));
    } catch (e) {
      setBubble((b) => ({ ...b, status: "idle", error: String(e) }));
    }
    // L'emozione resta ancora un po' dopo la risposta.
    if (emotion) setMoment({ state: emotion, until: Date.now() + EMOTION_MS });
  }, [doGesture]);

  /**
   * Parla di sua iniziativa (fase 4): il fumetto si apre solo quando c'è
   * qualcosa da dire, senza prendere il fuoco. Se il modello sceglie il
   * silenzio non compare nulla.
   */
  const speakUp = useCallback(async (occasion: Occasion) => {
    const reminder = occasion.kind === "reminder";
    // Mentre parlate non si intromette; un promemoria diventa una notifica.
    if (busyRef.current || document.activeElement === inputRef.current) {
      if (reminder) companionApi.reminderFallback(occasion.text).catch(() => {});
      return;
    }
    if (occasion.kind === "greeting") doGesture({ kind: "wave" });
    // Un commento sullo schermo: ha guardato lo schermo intero.
    if (occasion.kind === "screen" || occasion.kind === "noticed") seenArea.current = null;
    if (reminder) setMoment({ state: "surprised", until: Date.now() + 2500 });
    setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
    let raw = "";
    let emotion: string | null = null;
    let shown = false;
    let gestured = false;
    const speak = settingsRef.current?.speak ?? false;
    const extra = Object.keys(avatarRef.current?.emotions ?? {});
    const show = (done: boolean) => {
      const gestureTaken = takeGesture(raw);
      const taken = takeEmotion(done ? gestureTaken.text : withoutOpenTag(gestureTaken.text), extra);
      const reply = bubbleText(taken.text);
      // "[silenzio]" arriva a pezzi: finché può esserlo, non si mostra nulla.
      if (!shown && (reply.trim() === "" || reply.trim().startsWith("["))) return;
      shown = true;
      if (gestureTaken.gesture && !gestured) {
        gestured = true;
        doGesture(gestureTaken.gesture);
      }
      if (taken.emotion && taken.emotion !== emotion) {
        emotion = taken.emotion;
        setMoment({ state: emotion, until: Date.now() + 60_000 });
      }
      setBubble((b) => ({
        ...CLOSED,
        request: b.request,
        mediaIds: [...b.mediaIds],
        open: true,
        status: done ? "idle" : "answering",
        reply,
        spontaneous: occasion,
      }));
      if (speak) companionApi.speak(taken.text, done).catch(() => {});
    };
    try {
      const outcome = await companionApi.spontaneous(occasion, (event) => {
        if (event.type === "text") {
          raw += event.text;
          show(false);
        } else if (event.type === "toolRequest") {
          setBubble((b) => ({ ...b, open: true, spontaneous: occasion, request: { id: event.id, summary: event.summary } }));
        } else if (event.type === "media") {
          setBubble((b) => ({
            ...b,
            open: true,
            spontaneous: occasion,
            mediaIds: b.mediaIds.includes(event.id) ? b.mediaIds : [...b.mediaIds, event.id],
          }));
        }
      });
      if (outcome.silent) {
        if (shown) setBubble(CLOSED);
      } else {
        // Gli avvisi (per esempio "questo modello non usa strumenti") qui sarebbero
        // solo rumore: si vedono quando gli scrivi tu.
        show(true);
      }
    } catch (e) {
      if (reminder) {
        // Senza modello il promemoria arriva lo stesso, così com'è.
        setBubble({ ...CLOSED, open: true, reply: `⏰ ${occasion.text}`, spontaneous: occasion });
      } else {
        console.warn("intervento spontaneo non riuscito:", e);
      }
    }
    if (emotion) setMoment({ state: emotion, until: Date.now() + EMOTION_MS });
  }, [doGesture]);

  /** Il messaggio scritto prima di «Guarda»: parte con la cattura. */
  const lookDraft = useRef("");
  /** «Guarda»: prima scegli la zona dello schermo da fargli vedere. */
  const startLook = useCallback((message: string) => {
    if (busyRef.current) return;
    lookDraft.current = message;
    companionApi.snip().catch((e) => setBubble((b) => ({ ...b, open: true, status: "idle", error: String(e) })));
  }, []);

  // Premi e parla: il guscio ascolta la scorciatoia anche con un'altra finestra davanti.
  useEffect(() => {
    const offs = [
      listen<boolean>("companion-listening", ({ payload }) => {
        if (payload) {
          setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
          setBubble({ ...CLOSED, open: true, status: "listening" });
        } else {
          setBubble((b) => (b.status === "listening" ? { ...b, status: "idle" } : b));
        }
      }),
      listen<string>("companion-heard", ({ payload }) => send(payload)),
      // Un'occasione per parlare da solo, decisa dal nucleo (fase 4).
      listen<Occasion>("companion-occasion", ({ payload }) => speakUp(payload)),
      listen<boolean>("companion-ghost", ({ payload }) => setGhost(payload)),
      // «Modifica altezza» dal menu del personaggio.
      listen("companion-resize", () => {
        const id = avatarRef.current?.id;
        if (!id) return;
        const saved = characterSize(settingsRef.current, id);
        setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
        setResize({ ...saved, lock: saved.width === saved.height });
      }),
      // "Guarda lo schermo" dal menu del personaggio o dell'area di notifica.
      listen("companion-look", () => startLook("")),
      // La zona scelta (o tutto lo schermo): ora guarda davvero.
      listen<Snipped>("companion-snipped", ({ payload }) => {
        if (!payload.cancelled) send(lookDraft.current, true, payload.area);
      }),
      listen<string>("companion-error", ({ payload }) =>
        setBubble((b) => ({ ...b, open: true, status: "idle", error: payload })),
      ),
      listen<CompanionVoiceEvent>("voice", ({ payload }) => {
        if (payload.type === "speaking") {
          setSpeaking(payload.key === COMPANION_SPEECH_KEY);
          if (payload.key !== COMPANION_SPEECH_KEY) setMouthOpen(false);
        } else if (payload.type === "output") {
          setMouthOpen(payload.level > MOUTH_OPEN_LEVEL);
        } else if (payload.type === "speakError") {
          setBubble((b) => (b.open ? { ...b, error: payload.message } : b));
        }
      }),
    ];
    return () => {
      offs.forEach((off) => off.then((f) => f()));
    };
  }, [send, startLook, speakUp]);

  const answer = (approval: "deny" | "once") => {
    const request = bubble.request;
    if (!request) return;
    setBubble((b) => ({ ...b, request: null }));
    companionApi.answer(request.id, approval).catch(() => {});
  };

  const stop = () => {
    companionApi.stop().catch(() => {});
    setSpeaking(false);
    setMouthOpen(false);
  };

  // Il fumetto si chiude da solo, finita la risposta, se non lo stai usando.
  useEffect(() => {
    if (!bubble.open || bubble.status !== "idle" || speaking || bubble.request || draft) return;
    const timer = window.setTimeout(() => {
      if (document.activeElement !== inputRef.current) setBubble(CLOSED);
    }, BUBBLE_CLOSE_MS);
    return () => window.clearTimeout(timer);
  }, [bubble, speaking, draft]);

  // ── Trascinamento ────────────────────────────────────────────────────

  /** Finito di trascinare: vicino al bordo basso si appoggia a terra, altrimenti resta lì. */
  const dropped = useCallback(async () => {
    setDragging(false);
    const g = await refreshGround();
    if (g && onGround(g) && g.windowY !== groundY(g)) {
      recordProgrammaticMove(g.windowX, groundY(g));
      await getCurrentWindow().setPosition(new PhysicalPosition(g.windowX, groundY(g)));
      await refreshGround();
    }
  }, [refreshGround, recordProgrammaticMove]);

  useEffect(() => {
    const off = getCurrentWindow().onMoved(({ payload }) => {
      const now = Date.now();
      const mine = recentMoves.current.some(
        (m) => now - m.at < 1500 && Math.abs(m.x - payload.x) <= 2 && Math.abs(m.y - payload.y) <= 2,
      );
      if (mine) return;
      // Uno spostamento non chiesto dal cammino: l'utente lo sta trascinando.
      setDragging(true);
      setMood((m) => ({ ...m, walking: 0, calm: 0 }));
      window.clearTimeout(dragTimer.current);
      dragTimer.current = window.setTimeout(dropped, DRAG_END_MS);
    });
    return () => {
      off.then((f) => f());
      window.clearTimeout(dragTimer.current);
    };
  }, [dropped]);

  // ── Vita: un passo al secondo ────────────────────────────────────────

  const engaged = bubble.open || speaking || resize !== null;
  useEffect(() => {
    if (!settings) return;
    let idle = 0;
    let lastIdleCheck = 0;
    const timer = window.setInterval(async () => {
      const now = Date.now();
      if (now - lastIdleCheck > 5000) {
        lastIdleCheck = now;
        idle = await companionApi.idleSeconds().catch(() => 0);
      } else {
        idle += 1;
      }
      if (dragging) return;
      // Mentre parlate non cammina e non si addormenta.
      const { mood: next, wokeUp } = tick(
        moodRef.current,
        {
          walk: settings.walk && !engaged,
          grounded,
          idleSeconds: engaged ? 0 : idle,
          sleepAfterMinutes: settings.sleepAfterMinutes,
        },
        Math.random,
      );
      if (wokeUp) {
        // Si sveglia quando l'utente torna: contento di rivederlo.
        idle = 0;
        setMoment({ state: "happy", until: Date.now() + 2500 });
      }
      setMood(engaged ? { ...next, calm: 0 } : next);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [settings, grounded, dragging, engaged]);

  // ── Il cammino ───────────────────────────────────────────────────────

  const walking = mood.walking > 0 && !dragging && !moment && !gesture && !engaged;
  useEffect(() => {
    if (!walking || !settings) return;
    let stopped = false;
    let moving = false;
    let last = performance.now();
    let x: number | null = null;
    let started = last;
    let pauseUntil = 0;
    let reported = -1;
    const report = (speed: number) => {
      const rounded = Math.round(speed);
      if (rounded === reported) return;
      reported = rounded;
      setWalkSpeed(rounded);
    };
    const frame = window.setInterval(async () => {
      const g = ground.current;
      if (stopped || moving || !g) return;
      const now = performance.now();
      const dt = (now - last) / 1000;
      last = now;
      // Si gira sul posto, poi riparte.
      if (now < pauseUntil) {
        report(0);
        return;
      }
      if (x === null) x = g.windowX;
      const avatar = avatarRef.current;
      const shape = characterSize(settings, avatar?.id ?? "");
      const vrm = avatar?.type === "vrm";
      const characterWidth = CHARACTER * settings.scale * shape.width * g.scaleFactor;
      const characterHeight = CHARACTER * settings.scale * shape.height * (vrm ? VRM_TALL : 1);
      // Prende il passo piano piano, non parte di scatto.
      const ramp = Math.min(1, (now - started) / WALK_RAMP_MS);
      const speed = (vrm ? WALK_SPEED.vrm : WALK_SPEED.images) * characterHeight * moodRef.current.pace * ramp;
      report(speed);
      const result = step(x, moodRef.current.direction, speed * g.scaleFactor * dt, walkBounds(g, characterWidth));
      x = result.x;
      if (result.direction !== moodRef.current.direction) {
        setMood((m) => ({ ...m, direction: result.direction }));
        pauseUntil = now + TURN_PAUSE_MS;
        started = pauseUntil;
      }
      const target = { x: Math.round(x), y: groundY(g) };
      if (target.x === g.windowX && target.y === g.windowY) return;
      recordProgrammaticMove(target.x, target.y);
      ground.current = { ...g, windowX: target.x, windowY: target.y };
      moving = true;
      try {
        await getCurrentWindow()
          .setPosition(new PhysicalPosition(target.x, target.y))
          .catch(() => {});
      } finally {
        moving = false;
      }
    }, FRAME_MS);
    return () => {
      stopped = true;
      window.clearInterval(frame);
      setWalkSpeed(0);
    };
  }, [walking, settings, recordProgrammaticMove]);

  // I gesti finiscono da soli.
  useEffect(() => {
    if (!gesture) return;
    const timer = window.setTimeout(() => setGesture(null), Math.max(0, gesture.until - Date.now()));
    return () => window.clearTimeout(timer);
  }, [gesture]);

  // Gli stati di un momento finiscono da soli.
  useEffect(() => {
    if (!moment) return;
    const timer = window.setTimeout(() => setMoment(null), Math.max(0, moment.until - Date.now()));
    return () => window.clearTimeout(timer);
  }, [moment]);

  // ── Zone cliccabili ──────────────────────────────────────────────────

  /** Il personaggio (il rettangolo dell'immagine davvero disegnata) e il fumetto, se aperto. */
  const lastAreas = useRef("");
  const reportHitAreas = useCallback(() => {
    const areas: HitArea[] = [];
    const img = imgRef.current;
    if (ghostRef.current) {
      // Modalità fantasma: il personaggio non prende i clic.
    } else if (avatarRef.current?.type === "vrm") {
      if (vrmArea.current) areas.push(vrmArea.current);
    } else if (img && img.naturalWidth && img.naturalHeight) {
      const box = img.getBoundingClientRect();
      if (img.dataset.stretched) {
        // Allungato: l'immagine riempie tutto il suo rettangolo.
        areas.push(toArea(box));
      } else {
        const ratio = Math.min(box.width / img.naturalWidth, box.height / img.naturalHeight);
        const width = img.naturalWidth * ratio;
        const height = img.naturalHeight * ratio;
        areas.push({ x: box.left + (box.width - width) / 2, y: box.bottom - height, width, height });
      }
    }
    const card = bubbleRef.current?.getBoundingClientRect();
    if (card) areas.push({ x: card.left, y: card.top, width: card.width, height: card.height });
    // Si manda solo quando cambia: il personaggio si ridisegna spesso.
    const key = JSON.stringify(areas.map((a) => [a.x, a.y, a.width, a.height].map(Math.round)));
    if (key === lastAreas.current) return;
    lastAreas.current = key;
    companionApi.hitAreas(areas).catch(() => {});
  }, []);

  useLayoutEffect(() => {
    reportHitAreas();
  });

  // La modalità fantasma cambia le zone cliccabili.
  useEffect(() => {
    lastAreas.current = "";
    reportHitAreas();
  }, [ghost, reportHitAreas]);

  useEffect(() => {
    window.addEventListener("resize", reportHitAreas);
    return () => window.removeEventListener("resize", reportHitAreas);
  }, [reportHitAreas]);

  /** Un VRM che non si disegna: si dice perché e torna Pino. */
  const vrmFailed = useCallback((error: string) => {
    console.error("VRM non disegnato:", error);
    vrmArea.current = null;
    setBubble((b) => ({
      ...b,
      open: true,
      status: "idle",
      error: t("Non riesco a disegnare il modello VRM ({error}): per ora c'è Pino.", { error }),
    }));
    companionApi
      .avatar(BUILTIN_COMPANION)
      .then(setAvatar)
      .catch(() => {});
  }, []);

  const vrmMoved = useCallback(
    (area: HitArea | null) => {
      vrmArea.current = area;
      reportHitAreas();
    },
    [reportHitAreas],
  );

  const openBubble = () => {
    setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
    setBubble((b) => ({ ...b, open: true }));
    window.setTimeout(() => inputRef.current?.focus(), 0);
  };

  const pointer = usePointer(
    () => {
      setDragging(true);
      setMood((m) => ({ ...m, walking: 0, calm: 0 }));
    },
    () => setDragging(false),
    (clientY) => {
      // Un tocco sulla testa è una carezza; altrove è contento e ti ascolta.
      const box =
        avatarRef.current?.type === "vrm" ? vrmArea.current : imgRef.current ? toArea(imgRef.current.getBoundingClientRect()) : null;
      if (box && clientY < box.y + box.height * HEAD_SHARE) {
        setMoment({ state: "pat", until: Date.now() + 2200 });
        return;
      }
      setMoment({ state: "happy", until: Date.now() + 1600 });
      openBubble();
    },
  );

  if (!settings || !avatar) return null;

  const vrm = avatar.type === "vrm";
  const hasMouth = !vrm && Boolean(avatar.states.mouthOpen && avatar.states.mouthClosed);
  const talkState = hasMouth ? (mouthOpen ? "mouthOpen" : "mouthClosed") : "talk";
  const momentState = moment && moment.until > Date.now() ? moment.state : null;
  const paused = screenPaused(settings);
  const quiet = quietNow(settings);
  const canLook = settings.screen.enabled && !paused;
  // Con la vista in pausa, da fermo mostra che non guarda.
  const resting = moodState(mood);
  const restState = paused && resting === "idle" ? "noLook" : resting;
  // Un gesto (saluto, indicare) vale anche mentre pensa o parla.
  const gestureState = gesture && gesture.until > Date.now() ? gesture.kind : null;
  const state = dragging
    ? "drag"
    : bubble.status === "listening"
      ? "listen"
      : (gestureState ??
        (bubble.status === "thinking"
          ? "think"
          : speaking
            ? talkState
            : (momentState ?? (bubble.status === "answering" ? talkState : restState))));
  // Seduto a guardarti (o su un fianco) si gira verso il centro dello schermo,
  // dove lavori; mentre indica, verso quello che indica.
  const g = ground.current;
  const towardScreen = g && g.workX + g.workWidth / 2 < g.windowX + g.windowWidth / 2 ? -1 : 1;
  const poseDirection =
    state === "point" && gesture ? gesture.side : state === "sitWatch" || state === "sitSide" ? towardScreen : mood.direction;
  const size = CHARACTER * settings.scale;
  // Altezza e larghezza del personaggio: quelle che stai provando, o le salvate.
  const shape = resize ?? characterSize(settings, avatar.id);
  const width = size * shape.width;
  const height = (vrm ? size * VRM_TALL : size) * shape.height;
  /** Altezza e larghezza cambiate in modo diverso: il personaggio si allunga. */
  const stretched = shape.width !== shape.height;
  const flip = !vrm && state === "walk" && mirrored(avatar.walkFacing, mood.direction);

  return (
    <div className={ghost ? "companion-stage ghost" : "companion-stage"}>
      {resize && (
        <ResizePanel
          panelRef={bubbleRef}
          name={avatar.name}
          bottom={height + 6}
          value={resize}
          onChange={(next) => {
            setResize(next);
            trySize({ width: next.width, height: next.height });
          }}
          onCancel={() => {
            setResize(null);
            trySize(null);
          }}
          onSave={() => {
            companionApi
              .setSize({ width: resize.width, height: resize.height })
              .then((saved) => {
                setSettings(saved);
                setResize(null);
              })
              .catch((e) => {
                setResize(null);
                trySize(null);
                setBubble((b) => ({ ...b, open: true, status: "idle", error: String(e) }));
              });
          }}
        />
      )}
      {bubble.open && !resize && (
        <div
          ref={bubbleRef}
          className="companion-bubble"
          style={{ bottom: height + 6 }}
          role="dialog"
          aria-label={t("Fumetto di {name}", { name: avatar.name })}
        >
          <button className="companion-close" aria-label={t("Chiudi")} title={t("Chiudi")} onClick={() => setBubble(CLOSED)}>
            ×
          </button>
          {bubble.heard && <p className="companion-heard">{bubble.heard}</p>}
          {bubble.status === "listening" && <p className="companion-status">{t("Ti ascolto…")}</p>}
          {bubble.status === "thinking" && <p className="companion-status">{t("Ci penso…")}</p>}
          {bubble.reply && (
            <p className="companion-reply" aria-live="polite">
              {bubble.reply}
            </p>
          )}
          {bubble.mediaIds.length > 0 && (
            <div className="companion-media-list">
              {bubble.mediaIds.map((id) => (
                <CompanionMedia key={id} id={id} />
              ))}
            </div>
          )}
          {bubble.request && (
            <div className="companion-request">
              <p>{t("Posso fare questo? {action}", { action: tc(bubble.request.summary) })}</p>
              <span className="companion-row">
                <button className="companion-btn primary" onClick={() => answer("once")}>
                  {t("Consenti")}
                </button>
                <button className="companion-btn" onClick={() => answer("deny")}>
                  {t("Rifiuta")}
                </button>
              </span>
            </div>
          )}
          {bubble.notice && <p className="companion-status">{tc(bubble.notice)}</p>}
          {bubble.spontaneous && bubble.spontaneous.kind !== "reminder" && bubble.status === "idle" && (
            <span className="companion-row">
              <button
                className="companion-btn"
                title={t("Parla da solo un po' meno spesso")}
                onClick={() => {
                  companionApi.feedback(true).catch(() => {});
                  setBubble(CLOSED);
                }}
              >
                {t("Meno spesso")}
              </button>
              <button
                className="companion-btn"
                title={t("Non parla da solo per un'ora")}
                onClick={() => {
                  companionApi.feedback(false).catch(() => {});
                  setBubble(CLOSED);
                }}
              >
                {t("Non ora")}
              </button>
            </span>
          )}
          {settings.screen.enabled && !busy && bubble.status !== "listening" && (
            <span className="companion-row">
              {paused ? (
                <>
                  <span className="companion-status companion-grow">
                    {settings.screenPausedUntil === PAUSE_FOREVER
                      ? t("Non guardo lo schermo finché non me lo dici.")
                      : t("Non guardo lo schermo fino alle {time}.", {
                          time: new Date((settings.screenPausedUntil ?? 0) * 1000).toLocaleTimeString([], {
                            hour: "2-digit",
                            minute: "2-digit",
                          }),
                        })}
                  </span>
                  <button className="companion-btn" onClick={() => companionApi.resumeScreen().catch(() => {})}>
                    {t("Riprendi")}
                  </button>
                </>
              ) : (
                <>
                  <button
                    className="companion-btn"
                    disabled={!canLook}
                    title={t("Scegli la zona dello schermo (o tutto lo schermo) da mandare a {name}, con quello che hai scritto", {
                      name: avatar.name,
                    })}
                    onClick={() => startLook(draft)}
                  >
                    {t("Guarda")}
                  </button>
                  <select
                    className="companion-select"
                    aria-label={t("Non guardare lo schermo")}
                    value=""
                    onChange={(e) => {
                      const minutes = e.target.value === "forever" ? null : Number(e.target.value);
                      companionApi.pauseScreen(minutes).catch(() => {});
                    }}
                  >
                    <option value="" disabled>
                      {t("Non guardare…")}
                    </option>
                    <option value="15">{t("per 15 minuti")}</option>
                    <option value="60">{t("per un'ora")}</option>
                    <option value="forever">{t("finché non lo dico")}</option>
                  </select>
                </>
              )}
            </span>
          )}
          {bubble.error && <p className="companion-error">{tc(bubble.error)}</p>}
          {!busy && bubble.status !== "listening" && !bubble.spontaneous && (
            <span className="companion-row">
              {quiet ? (
                <>
                  <span className="companion-status companion-grow">
                    {t("Non disturbo fino alle {time}.", {
                      time: new Date((settings.quietUntil ?? 0) * 1000).toLocaleTimeString([], {
                        hour: "2-digit",
                        minute: "2-digit",
                      }),
                    })}
                  </span>
                  <button className="companion-btn" onClick={() => companionApi.setQuiet(null).catch(() => {})}>
                    {t("Riprendi")}
                  </button>
                </>
              ) : (
                <select
                  className="companion-select"
                  aria-label={t("Non disturbare")}
                  value=""
                  onChange={(e) => companionApi.setQuiet(Number(e.target.value)).catch(() => {})}
                >
                  <option value="" disabled>
                    {t("Non disturbare…")}
                  </option>
                  <option value="30">{t("per 30 minuti")}</option>
                  <option value="60">{t("per un'ora")}</option>
                  <option value="120">{t("per 2 ore")}</option>
                </select>
              )}
            </span>
          )}
          <form
            className="companion-row"
            onSubmit={(e) => {
              e.preventDefault();
              send(draft);
            }}
          >
            <input
              ref={inputRef}
              className="companion-input"
              value={draft}
              disabled={busy || bubble.status === "listening"}
              placeholder={t("Scrivi a {name}…", { name: avatar.name })}
              aria-label={t("Messaggio per {name}", { name: avatar.name })}
              onChange={(e) => setDraft(e.target.value)}
            />
            {busy || speaking ? (
              <button type="button" className="companion-btn" onClick={stop}>
                {t("Ferma")}
              </button>
            ) : (
              <button type="submit" className="companion-btn primary" disabled={!draft.trim()}>
                {t("Invia")}
              </button>
            )}
          </form>
        </div>
      )}
      {vrm ? (
        <VrmBoundary key={avatar.id} onError={vrmFailed}>
          <Suspense fallback={null}>
            <VrmCharacter
              avatar={avatar}
              state={state}
              direction={poseDirection}
              speaking={speaking}
              width={width}
              height={height}
              renderWidth={size * shape.height}
              walkSpeed={state === "walk" ? walkSpeed : 0}
              point={state === "point" && gesture ? gesture.at : null}
              onArea={vrmMoved}
              onError={vrmFailed}
              pointer={pointer}
            />
          </Suspense>
        </VrmBoundary>
      ) : (
        <img
          ref={imgRef}
          className="companion-character"
          src={imageFor(avatar, state)}
          alt={avatar.name}
          title={avatar.name}
          draggable={false}
          data-stretched={stretched ? "1" : undefined}
          style={{
            width,
            height,
            objectFit: stretched ? "fill" : undefined,
            transform: flip ? "scaleX(-1)" : undefined,
          }}
          onLoad={reportHitAreas}
          {...pointer}
        />
      )}
    </div>
  );
}

/**
 * «Modifica altezza»: due cursori, altezza e larghezza del personaggio. Il
 * personaggio cambia mentre li muovi; si salva solo con «Salva».
 */
function ResizePanel({
  panelRef,
  name,
  bottom,
  value,
  onChange,
  onCancel,
  onSave,
}: {
  panelRef: RefObject<HTMLDivElement | null>;
  name: string;
  bottom: number;
  value: Resize;
  onChange: (next: Resize) => void;
  onCancel: () => void;
  onSave: () => void;
}) {
  /** Un cursore mosso: in proporzione, l'altro lo segue. */
  const move = (side: "width" | "height", v: number) => {
    const next = clampSize(v);
    if (!value.lock) {
      onChange({ ...value, [side]: next });
      return;
    }
    const other = side === "width" ? "height" : "width";
    // Lo stesso fattore per tutte e due, senza uscire dai limiti.
    let k = next / value[side];
    k = Math.min(k, CHARACTER_SIZE_MAX / value[other], CHARACTER_SIZE_MAX / value[side]);
    k = Math.max(k, CHARACTER_SIZE_MIN / value[other], CHARACTER_SIZE_MIN / value[side]);
    onChange({ ...value, [side]: clampSize(value[side] * k), [other]: clampSize(value[other] * k) });
  };
  const slider = (side: "width" | "height", label: string) => (
    <label className="companion-row companion-size-row">
      <span className="companion-size-label">{label}</span>
      <input
        type="range"
        className="companion-grow"
        min={CHARACTER_SIZE_MIN}
        max={CHARACTER_SIZE_MAX}
        step={SIZE_STEP}
        value={value[side]}
        onChange={(e) => move(side, Number(e.target.value))}
      />
      <span className="companion-size-value">{Math.round(value[side] * 100)}%</span>
    </label>
  );
  const title = t("Altezza e larghezza di {name}", { name });
  return (
    <div
      ref={panelRef}
      className="companion-bubble"
      style={{ bottom }}
      role="dialog"
      aria-label={title}
      onKeyDown={(e) => {
        if (e.key === "Escape") onCancel();
      }}
    >
      <button className="companion-close" aria-label={t("Annulla")} title={t("Annulla")} onClick={onCancel}>
        ×
      </button>
      <p className="companion-status">{title}</p>
      {slider("height", t("Altezza"))}
      {slider("width", t("Larghezza"))}
      <label className="companion-row companion-size-row">
        <input
          type="checkbox"
          checked={value.lock}
          onChange={(e) => {
            const lock = e.target.checked;
            // Di nuovo in proporzione: la larghezza segue l'altezza.
            onChange(lock ? { ...value, lock, width: value.height } : { ...value, lock });
          }}
        />
        <span>{t("Mantieni le proporzioni")}</span>
      </label>
      <span className="companion-row">
        <button
          className="companion-btn"
          title={t("Torna alla grandezza normale")}
          onClick={() => onChange({ width: 1, height: 1, lock: true })}
        >
          {t("Normale")}
        </button>
        <span className="companion-grow" />
        <button className="companion-btn" onClick={onCancel}>
          {t("Annulla")}
        </button>
        <button className="companion-btn primary" onClick={onSave}>
          {t("Salva")}
        </button>
      </span>
    </div>
  );
}

/**
 * Un errore nel personaggio VRM (il pezzo con three.js che non si carica,
 * un modello che rompe il disegno) non deve lasciare la finestra vuota:
 * lo si dice e torna Pino.
 */
class VrmBoundary extends Component<{ onError: (error: string) => void; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: unknown) {
    this.props.onError(String(error));
  }

  render() {
    return this.state.failed ? null : this.props.children;
  }
}

/** Miniatura cliccabile di un'immagine creata dal companion (`create_image`/`edit_image`). */
function CompanionMedia({ id }: { id: number }) {
  const [url, setUrl] = useState<string | null>(null);

  useEffect(() => {
    let created: string | null = null;
    let cancelled = false;
    companionApi
      .mediaThumbnail(id)
      .then((next) => {
        if (cancelled) {
          if (next) URL.revokeObjectURL(next);
          return;
        }
        created = next;
        setUrl(next);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      if (created) URL.revokeObjectURL(created);
    };
  }, [id]);

  if (!url) return null;
  return (
    <button
      type="button"
      className="companion-media-btn"
      title={t("Mostra nella cartella")}
      onClick={() => companionApi.revealMedia(id).catch(() => {})}
    >
      <img className="companion-media-img" src={url} alt={t("Immagine creata")} />
    </button>
  );
}

/** Un rettangolo dello schermo come zona. */
function toArea(rect: DOMRect): HitArea {
  return { x: rect.left, y: rect.top, width: rect.width, height: rect.height };
}

/** Clic, trascinamento, doppio clic e menu sul personaggio. */
function usePointer(
  onDragStart: () => void,
  onDragFail: () => void,
  onTap: (clientY: number) => void,
): HTMLAttributes<HTMLElement> {
  const press = useRef<{ x: number; y: number } | null>(null);
  return {
    onMouseDown: (e) => {
      if (e.button === 0) press.current = { x: e.screenX, y: e.screenY };
    },
    onMouseMove: (e) => {
      const start = press.current;
      if (!start || !(e.buttons & 1)) return;
      if (Math.abs(e.screenX - start.x) + Math.abs(e.screenY - start.y) < DRAG_THRESHOLD) return;
      press.current = null;
      onDragStart();
      getCurrentWindow()
        .startDragging()
        .catch(onDragFail);
    },
    onMouseUp: (e) => {
      if (!press.current) return;
      press.current = null;
      onTap(e.clientY);
    },
    onDoubleClick: () => companionApi.openApp().catch(() => {}),
    onContextMenu: (e) => {
      e.preventDefault();
      companionApi.menu().catch(() => {});
    },
  };
}
