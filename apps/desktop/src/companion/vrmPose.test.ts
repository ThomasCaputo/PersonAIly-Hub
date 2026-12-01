import { describe, expect, it } from "vitest";
import { approach, emotionExpression, headTurn, mouthOpening, pickVowel, poseFor } from "./vrmPose";

const none = () => ({});

describe("pose del personaggio VRM", () => {
  it("cammina girato verso dove va, ma non di profilo", () => {
    const right = poseFor("walk", 1, none);
    const left = poseFor("walk", -1, none);
    expect(right.walking).toBe(true);
    expect(right.yaw).toBeGreaterThan(0.5);
    expect(right.yaw).toBeLessThan(Math.PI / 2);
    expect(left.yaw).toBe(-right.yaw);
  });

  it("seduto, annoiato e addormentato abbassano il bacino; dorme a occhi chiusi", () => {
    for (const state of ["sit", "bored", "sleep"]) expect(poseFor(state, 1, none).drop).toBeGreaterThan(0.5);
    expect(poseFor("idle", 1, none).drop).toBe(0);
    expect(poseFor("sleep", 1, none).look).toBe("closed");
    expect(poseFor("noLook", 1, none).look).toBe("closed");
  });

  it("le braccia scendono in modo simmetrico", () => {
    const pose = poseFor("idle", 1, none);
    const [lx, ly, lz] = pose.bones.leftUpperArm!;
    const [rx, ry, rz] = pose.bones.rightUpperArm!;
    expect(rx).toBe(lx);
    expect(ry + ly).toBe(0);
    expect(rz).toBe(-lz);
    expect(lz).toBeLessThan(-1);
  });

  it("le emozioni usano l'espressione scelta, quella con lo stesso nome o una vicina", () => {
    const has = (names: string[]) => (n: string) => names.includes(n);
    expect(emotionExpression("happy", {}, has(["happy"]))).toEqual({ happy: 1 });
    expect(emotionExpression("happy", { happy: "Smile" }, has(["happy", "Smile"]))).toEqual({ Smile: 1 });
    // VRM 0.x non ha "surprised": la bocca a "oh".
    expect(emotionExpression("surprised", {}, has(["oh"]))).toEqual({ oh: 0.6 });
    expect(emotionExpression("arrabbiata", { arrabbiata: "angry" }, has(["angry"]))).toEqual({ angry: 1 });
    expect(emotionExpression("sad", {}, has([]))).toEqual({});
    // Un'emozione in più diventa una posa con la sua espressione.
    expect(poseFor("arrabbiata", 1, (e) => ({ [e]: 1 })).expressions).toEqual({ arrabbiata: 1 });
  });

  it("bocca, vocali, sguardo e movimento dolce", () => {
    expect(mouthOpening(0)).toBe(0);
    expect(mouthOpening(0.5)).toBe(1);
    expect(mouthOpening(0.05)).toBeGreaterThan(0.2);
    expect(pickVowel(0)).toBe("aa");
    expect(pickVowel(0.99)).toBe("ou");
    // Un punto in alto a destra: testa verso destra e in su (beccheggio negativo), con dei limiti.
    const [pitch, yaw] = headTurn(1, 1, 1);
    expect(yaw).toBeGreaterThan(0);
    expect(pitch).toBeLessThan(0);
    expect(headTurn(100, -100, 0.01)).toEqual([0.4, 0.7]);
    expect(approach(0, 1, 7, 1)).toBeGreaterThan(0.99);
    expect(approach(0, 1, 7, 1 / 30)).toBeLessThan(0.3);
  });
});
