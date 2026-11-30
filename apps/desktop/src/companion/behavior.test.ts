import { describe, expect, it } from "vitest";
import type { AvatarImages, Ground } from "./api";
import { bubbleText, groundY, imageFor, mirrored, moodState, onGround, START_MOOD, step, takeEmotion, tick, walkBounds, type Context } from "./behavior";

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

  it("diventano testo semplice", () => {
    expect(bubbleText("## Titolo\n**forte** e `codice` e [link](https://x.it)")).toBe("Titolo\nforte e codice e link");
    expect(bubbleText("prima\n```js\nlet a = 1;\n```\ndopo")).toBe("prima\n…\ndopo");
  });
});
