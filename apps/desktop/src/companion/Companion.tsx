import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow, PhysicalPosition } from "@tauri-apps/api/window";
import {
  COMPANION_SPEECH_KEY,
  companionApi,
  type AvatarImages,
  type CompanionSettings,
  type CompanionVoiceEvent,
  type Ground,
  type HitArea,
} from "./api";
import {
  bubbleText,
  groundY,
  imageFor,
  mirrored,
  moodState,
  MOUTH_OPEN_LEVEL,
  onGround,
  START_MOOD,
  step,
  takeEmotion,
  tick,
  walkBounds,
  type Mood,
} from "./behavior";
import { applyLanguage, isLang, t, tc } from "../i18n";

/** Lato del personaggio, in pixel logici, a grandezza 1 (come nel guscio). */
const CHARACTER = 180;
/** Velocità del cammino, in pixel logici al secondo. */
const WALK_SPEED = 42;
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
};

const CLOSED: Bubble = { open: false, status: "idle", heard: "", reply: "", error: null, notice: null, request: null };

/** La finestra del companion: il personaggio che vive sul desktop (ADR 0033). */
export function Companion() {
  const [settings, setSettings] = useState<CompanionSettings | null>(null);
  const [avatar, setAvatar] = useState<AvatarImages | null>(null);
  const [mood, setMood] = useState<Mood>(START_MOOD);
  /** Uno stato di un momento (felice dopo un clic, un'emozione) e fino a quando. */
  const [moment, setMoment] = useState<{ state: string; until: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  const [grounded, setGrounded] = useState(false);
  const [bubble, setBubble] = useState<Bubble>(CLOSED);
  const [draft, setDraft] = useState("");
  const [speaking, setSpeaking] = useState(false);
  const [mouthOpen, setMouthOpen] = useState(false);
  const [, setLanguageTick] = useState(0);
  const imgRef = useRef<HTMLImageElement>(null);
  const bubbleRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const ground = useRef<Ground | null>(null);
  /** La posizione chiesta dal cammino: uno spostamento diverso è dell'utente. */
  const expected = useRef<{ x: number; y: number } | null>(null);
  const dragTimer = useRef<number | undefined>(undefined);
  const press = useRef<{ x: number; y: number } | null>(null);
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

  const send = useCallback(async (message: string) => {
    const text = message.trim();
    if (!text || busyRef.current) return;
    setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
    setBubble({ ...CLOSED, open: true, status: "thinking", heard: text });
    setDraft("");
    let raw = "";
    let emotion: string | null = null;
    const speak = settingsRef.current?.speak ?? false;
    const extra = Object.keys(avatarRef.current?.emotions ?? {});
    const show = (done: boolean) => {
      const taken = takeEmotion(raw, extra);
      if (taken.emotion && taken.emotion !== emotion) {
        emotion = taken.emotion;
        setMoment({ state: emotion, until: Date.now() + 60_000 });
      }
      const reply = bubbleText(taken.text);
      setBubble((b) => ({ ...b, status: done ? "idle" : "answering", reply }));
      if (speak) companionApi.speak(taken.text, done).catch((e) => setBubble((b) => ({ ...b, error: String(e) })));
    };
    try {
      const notice = await companionApi.send(text, (event) => {
        if (event.type === "text") {
          raw += event.text;
          show(false);
        } else if (event.type === "toolRequest") {
          setBubble((b) => ({ ...b, request: { id: event.id, summary: event.summary } }));
        }
      });
      show(true);
      if (notice) setBubble((b) => ({ ...b, notice }));
    } catch (e) {
      setBubble((b) => ({ ...b, status: "idle", error: String(e) }));
    }
    // L'emozione resta ancora un po' dopo la risposta.
    if (emotion) setMoment({ state: emotion, until: Date.now() + EMOTION_MS });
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
  }, [send]);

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
      expected.current = { x: g.windowX, y: groundY(g) };
      await getCurrentWindow().setPosition(new PhysicalPosition(g.windowX, groundY(g)));
      await refreshGround();
    }
  }, [refreshGround]);

  useEffect(() => {
    const off = getCurrentWindow().onMoved(({ payload }) => {
      const mine = expected.current && expected.current.x === payload.x && expected.current.y === payload.y;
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

  const engaged = bubble.open || speaking;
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

  const walking = mood.walking > 0 && !dragging && !moment && !engaged;
  useEffect(() => {
    if (!walking || !settings) return;
    let stopped = false;
    let last = performance.now();
    let x: number | null = null;
    const frame = window.setInterval(async () => {
      const g = ground.current;
      if (stopped || !g) return;
      const now = performance.now();
      const dt = (now - last) / 1000;
      last = now;
      if (x === null) x = g.windowX;
      const characterWidth = CHARACTER * settings.scale * g.scaleFactor;
      const result = step(x, moodRef.current.direction, WALK_SPEED * g.scaleFactor * dt, walkBounds(g, characterWidth));
      x = result.x;
      if (result.direction !== moodRef.current.direction) {
        setMood((m) => ({ ...m, direction: result.direction }));
      }
      const target = { x: Math.round(x), y: groundY(g) };
      if (target.x === g.windowX && target.y === g.windowY) return;
      expected.current = target;
      ground.current = { ...g, windowX: target.x, windowY: target.y };
      await getCurrentWindow()
        .setPosition(new PhysicalPosition(target.x, target.y))
        .catch(() => {});
    }, FRAME_MS);
    return () => {
      stopped = true;
      window.clearInterval(frame);
    };
  }, [walking, settings]);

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
    if (img && img.naturalWidth && img.naturalHeight) {
      const box = img.getBoundingClientRect();
      const ratio = Math.min(box.width / img.naturalWidth, box.height / img.naturalHeight);
      const width = img.naturalWidth * ratio;
      const height = img.naturalHeight * ratio;
      areas.push({ x: box.left + (box.width - width) / 2, y: box.bottom - height, width, height });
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

  useEffect(() => {
    window.addEventListener("resize", reportHitAreas);
    return () => window.removeEventListener("resize", reportHitAreas);
  }, [reportHitAreas]);

  if (!settings || !avatar) return null;

  const hasMouth = Boolean(avatar.states.mouthOpen && avatar.states.mouthClosed);
  const talkState = hasMouth ? (mouthOpen ? "mouthOpen" : "mouthClosed") : "talk";
  const momentState = moment && moment.until > Date.now() ? moment.state : null;
  const state = dragging
    ? "drag"
    : bubble.status === "listening"
      ? "listen"
      : bubble.status === "thinking"
        ? "think"
        : speaking
          ? talkState
          : (momentState ?? (bubble.status === "answering" ? talkState : moodState(mood)));
  const size = CHARACTER * settings.scale;
  const flip = state === "walk" && mirrored(avatar.walkFacing, mood.direction);

  const openBubble = () => {
    setMood((m) => ({ ...m, walking: 0, calm: 0, sleeping: false }));
    setBubble((b) => ({ ...b, open: true }));
    window.setTimeout(() => inputRef.current?.focus(), 0);
  };

  return (
    <div className="companion-stage">
      {bubble.open && (
        <div
          ref={bubbleRef}
          className="companion-bubble"
          style={{ bottom: size + 6 }}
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
          {bubble.error && <p className="companion-error">{tc(bubble.error)}</p>}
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
      <img
        ref={imgRef}
        className="companion-character"
        src={imageFor(avatar, state)}
        alt={avatar.name}
        title={avatar.name}
        draggable={false}
        style={{ width: size, height: size, transform: flip ? "scaleX(-1)" : undefined }}
        onLoad={reportHitAreas}
        onMouseDown={(e) => {
          if (e.button === 0) press.current = { x: e.screenX, y: e.screenY };
        }}
        onMouseMove={(e) => {
          const start = press.current;
          if (!start || !(e.buttons & 1)) return;
          if (Math.abs(e.screenX - start.x) + Math.abs(e.screenY - start.y) < DRAG_THRESHOLD) return;
          press.current = null;
          setDragging(true);
          setMood((m) => ({ ...m, walking: 0, calm: 0 }));
          getCurrentWindow()
            .startDragging()
            .catch(() => setDragging(false));
        }}
        onMouseUp={() => {
          if (!press.current) return;
          press.current = null;
          // Un tocco: è contento e ti ascolta.
          setMoment({ state: "happy", until: Date.now() + 1600 });
          openBubble();
        }}
        onDoubleClick={() => companionApi.openApp().catch(() => {})}
        onContextMenu={(e) => {
          e.preventDefault();
          companionApi.menu().catch(() => {});
        }}
      />
    </div>
  );
}
