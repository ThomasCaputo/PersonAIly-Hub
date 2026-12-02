import { describe, expect, it } from "vitest";
import type { AvatarImages, Ground } from "./api";
import {
  bubbleText,
  groundY,
  imageFor,
  isGreeting,
  mirrored,
  moodState,
  onGround,
  pickSeat,
  SEATS,
  START_MOOD,
  step,
  takeEmotion,
  takeGesture,
  tick,
  walkBounds,
  withoutOpenTag,
  type Context,
} from "./behavior";

const avatar: AvatarImages = {
  id: "neve",
  name: "Neve",
  walkFacing: "right",
  states: { idle: "fermo", sit: "seduto", happy: "felice" },
  emotions: { arrabbiato: "rosso" },
};

const ground: Ground = {
  workX: 0,
  workY: 0,
  workWidth: 1920,
  workHeight: 1040,
  windowX: 1500,
  windowY: 670,
  windowWidth: 320,
  windowHeight: 370,
  scaleFactor: 1,
};

const ctx: Context = { walk: true, grounded: true, idleSeconds: 0, sleepAfterMinutes: 5 };

describe("immagini degli stati", () => {
  it("ricadono su uno stato vicino fino a «idle»", () => {
    expect(imageFor(avatar, "happy")).toBe("felice");
    expect(imageFor(avatar, "bored")).toBe("seduto");
    expect(imageFor(avatar, "drag")).toBe("fermo");
    expect(imageFor(avatar, "walk")).toBe("fermo");
    expect(imageFor(avatar, "arrabbiato")).toBe("rosso");
    // I modi di sedersi nuovi ricadono su "sit", indicare su "talk" (poi "idle").
    expect(imageFor(avatar, "sitWatch")).toBe("seduto");
    expect(imageFor(avatar, "sitHug")).toBe("seduto");
    expect(imageFor(avatar, "point")).toBe("fermo");
    expect(imageFor({ ...avatar, states: { ...avatar.states, talk: "parla" } }, "point")).toBe("parla");
  });

  it("si specchiano quando cammina dalla parte opposta a dove guardano", () => {
    expect(mirrored("right", -1)).toBe(true);
    expect(mirrored("right", 1)).toBe(false);
    expect(mirrored("left", 1)).toBe(true);
    expect(mirrored("front", -1)).toBe(false);
  });
});

describe("il pavimento", () => {
  it("è il bordo basso dell'area di lavoro, con un po' di tolleranza", () => {
    expect(onGround(ground)).toBe(true);
    expect(onGround({ ...ground, windowY: 640 })).toBe(true);
    expect(onGround({ ...ground, windowY: 300 })).toBe(false);
    expect(groundY({ ...ground, windowY: 640 })).toBe(670);
    // Con lo schermo al 150% la tolleranza cresce con i pixel.
    expect(onGround({ ...ground, windowY: 610, scaleFactor: 1.5 })).toBe(true);
  });

  it("il personaggio cammina fino al bordo e torna indietro", () => {
    const bounds = walkBounds(ground, 180);
    expect(bounds).toEqual([-70, 1670]);
    expect(step(1660, 1, 20, bounds)).toEqual({ x: 1670, direction: -1 });
    expect(step(-60, -1, 20, bounds)).toEqual({ x: -70, direction: 1 });
    expect(step(500, -1, 20, bounds)).toEqual({ x: 480, direction: -1 });
  });
});

describe("la vita del companion", () => {
  const never = () => 0.99;

  it("si siede, poi si annoia, se resta calmo", () => {
    let mood = START_MOOD;
    for (let i = 0; i < 100; i++) mood = tick(mood, ctx, never).mood;
    expect(moodState(mood)).toBe("sit");
    for (let i = 0; i < 200; i++) mood = tick(mood, ctx, never).mood;
    expect(["sit", "bored"]).toContain(moodState(mood));
    expect(moodState({ ...mood, calm: 240 })).toBe("bored");
  });

  it("si siede in modi diversi e ogni tanto si risistema", () => {
    expect(pickSeat(0)).toBe("sitWatch");
    expect(pickSeat(0.99)).toBe("sit");
    const seen = new Set<string>();
    for (let r = 0; r < 1; r += 0.01) seen.add(pickSeat(r));
    expect([...seen].sort()).toEqual([...SEATS].sort());
    // A 90 secondi calmi si siede nel modo estratto, e dopo un po' cambia.
    let mood = { ...START_MOOD, calm: 89 };
    mood = tick(mood, { ...ctx, walk: false }, () => 0).mood;
    expect(moodState(mood)).toBe("sitWatch");
    mood = { ...mood, calm: 189 };
    mood = tick(mood, { ...ctx, walk: false }, () => 0.6).mood;
    expect(moodState(mood)).toBe("sitCross");
  });

  it("ogni camminata ha un passo un po' diverso", () => {
    const slow = tick(START_MOOD, ctx, () => 0).mood;
    expect(slow.pace).toBeCloseTo(0.85);
  });

  it("cammina solo a terra e con il cammino acceso", () => {
    const always = () => 0;
    expect(tick(START_MOOD, ctx, always).mood.walking).toBeGreaterThan(0);
    expect(tick(START_MOOD, { ...ctx, grounded: false }, always).mood.walking).toBe(0);
    expect(tick(START_MOOD, { ...ctx, walk: false }, always).mood.walking).toBe(0);
    // Sollevato da terra mentre cammina: si ferma.
    const walking = { ...START_MOOD, walking: 5 };
    expect(tick(walking, { ...ctx, grounded: false }, never).mood.walking).toBe(0);
  });

  it("dorme con il PC inattivo e si sveglia quando l'utente torna", () => {
    const asleep = tick({ ...START_MOOD, walking: 3 }, { ...ctx, idleSeconds: 300 }, never);
    expect(asleep.mood.sleeping).toBe(true);
    expect(asleep.mood.walking).toBe(0);
    expect(moodState(asleep.mood)).toBe("sleep");
    const back = tick(asleep.mood, { ...ctx, idleSeconds: 1 }, never);
    expect(back.wokeUp).toBe(true);
    expect(back.mood.sleeping).toBe(false);
    // Con «mai» non dorme.
    expect(tick(START_MOOD, { ...ctx, idleSeconds: 99999, sleepAfterMinutes: 0 }, never).mood.sleeping).toBe(false);
  });
});

describe("le risposte nel fumetto", () => {
  it("tolgono i segni delle emozioni e dicono quale disegnare", () => {
    expect(takeEmotion("[felice] Ciao!", [])).toEqual({ text: "Ciao!", emotion: "happy" });
    expect(takeEmotion("[Sad] oh no", [])).toEqual({ text: "oh no", emotion: "sad" });
    expect(takeEmotion("Uff [arrabbiato]", ["arrabbiato"])).toEqual({ text: "Uff ", emotion: "arrabbiato" });
    // Le parentesi che non sono emozioni restano.
    expect(takeEmotion("vedi [1] e [nota]", [])).toEqual({ text: "vedi [1] e [nota]", emotion: null });
  });

  it("tolgono i segni dei gesti: salutare e indicare, con o senza il punto", () => {
    expect(takeGesture("[saluta] Ciao!")).toEqual({ text: "Ciao!", gesture: { kind: "wave" } });
    expect(takeGesture("[Wave] hi")).toEqual({ text: "hi", gesture: { kind: "wave" } });
    expect(takeGesture("[indica:30,60] Lì c'è l'errore")).toEqual({
      text: "Lì c'è l'errore",
      gesture: { kind: "point", at: [30, 60] },
    });
    expect(takeGesture("[point: 12.5 ; 140%] here").gesture).toEqual({ kind: "point", at: [12.5, 100] });
    expect(takeGesture("[indica] guarda").gesture).toEqual({ kind: "point", at: null });
    // Con emozione e gesto insieme si tolgono tutti e due.
    const both = takeGesture("[felice] [saluta] Ciao");
    expect(takeEmotion(both.text, []).text).toBe("Ciao");
    expect(takeGesture("vedi [1] e [nota]")).toEqual({ text: "vedi [1] e [nota]", gesture: null });
  });

  it("mentre arrivano, i segni non ancora chiusi non si vedono", () => {
    expect(withoutOpenTag("[indica:3")).toBe("");
    expect(withoutOpenTag("Ciao [fel")).toBe("Ciao ");
    expect(withoutOpenTag("Ciao [felice] a")).toBe("Ciao [felice] a");
  });

  it("riconoscono un saluto all'inizio del messaggio", () => {
    for (const yes of ["Ciao!", "ciaooo Pino", "Buongiorno", "buona sera a te", "Hey there", "hi", "Bentornata!", "Good morning :)", "ehilà"]) {
      expect(isGreeting(yes), yes).toBe(true);
    }
    for (const no of ["", "Mi aiuti con questo?", "hint: guarda qui", "yoga stasera?", "chi sei?", "dimmi ciao"]) {
      expect(isGreeting(no), no).toBe(false);
    }
  });

  it("diventano testo semplice", () => {
    expect(bubbleText("## Titolo\n**forte** e `codice` e [link](https://x.it)")).toBe("Titolo\nforte e codice e link");
    expect(bubbleText("prima\n```js\nlet a = 1;\n```\ndopo")).toBe("prima\n…\ndopo");
  });
});
