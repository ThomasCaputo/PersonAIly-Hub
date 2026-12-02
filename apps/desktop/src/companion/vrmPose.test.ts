import { describe, expect, it } from "vitest";
import { SEATS } from "./behavior";
import {
  approach,
  emotionExpression,
  gait,
  headTurn,
  mirror,
  mouthOpening,
  nextGlance,
  pickVowel,
  pointingArm,
  poseFor,
  stride,
} from "./vrmPose";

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

  it("ogni modo di sedersi abbassa il bacino; seduto a guardarti si gira verso lo schermo", () => {
    for (const seat of SEATS) expect(poseFor(seat, 1, none).drop, seat).toBeGreaterThan(0.5);
    expect(poseFor("sitWatch", -1, none).yaw).toBeLessThan(-0.5);
    expect(poseFor("sitWatch", 1, none).yaw).toBeGreaterThan(0.5);
    expect(poseFor("sitWatch", 1, none).look).toBe("cursor");
    // Su un fianco: le gambe dall'altra parte, a specchio.
    const left = poseFor("sitSide", -1, none).bones;
    const right = poseFor("sitSide", 1, none).bones;
    expect(right.rightUpperLeg).toEqual([left.leftUpperLeg![0], -left.leftUpperLeg![1], -left.leftUpperLeg![2]]);
  });

  it("lo specchio scambia destra e sinistra", () => {
    expect(mirror({ leftUpperArm: [0.1, 0.2, 0.3], spine: [0.4, 0.5, 0.6] })).toEqual({
      rightUpperArm: [0.1, -0.2, -0.3],
      spine: [0.4, -0.5, -0.6],
    });
  });

  it("indica con il braccio dalla parte del punto, l'indice teso e le altre dita chiuse", () => {
    const pose = poseFor("point", 1, none);
    expect(pose.pointing).toBe(1);
    expect(pose.look).toBe("point");
    const up = pointingArm(1, 0.5);
    expect(up.leftUpperArm![2]).toBeCloseTo(0.5);
    expect(Math.abs(up.leftIndexProximal![2])).toBe(0);
    expect(up.leftMiddleProximal![2]).toBeLessThan(-1);
    // Dall'altra parte il braccio destro, a specchio; l'angolo ha dei limiti.
    const down = pointingArm(-1, -3);
    expect(down.rightUpperArm![2]).toBeCloseTo(1.0);
    expect(down.leftUpperArm).toBeUndefined();
  });

  it("i passi: gambe opposte, ginocchio piegato in volo, bacino più basso tra un passo e l'altro", () => {
    const quarter = gait(Math.PI / 2, 0.3);
    // Sinistra avanti (coscia negativa), destra indietro.
    expect(quarter.bones.leftUpperLeg![0]).toBeCloseTo(-0.3);
    expect(quarter.bones.rightUpperLeg![0]).toBeCloseTo(0.3);
    // Le braccia al contrario.
    expect(quarter.bones.leftUpperArm![0]).toBeGreaterThan(0);
    const mid = gait(0, 0.3);
    // A metà passo la gamba in volo (sinistra) ha il ginocchio piegato, l'altra quasi tesa.
    expect(mid.bones.leftLowerLeg![0]).toBeGreaterThan(0.5);
    expect(mid.bones.rightLowerLeg![0]).toBeLessThan(0.2);
    expect(quarter.drop).toBeGreaterThan(mid.drop);
    for (let p = 0; p < 2 * Math.PI; p += 0.3) {
      const g = gait(p, 0.3);
      expect(g.bones.leftLowerLeg![0]).toBeGreaterThan(0);
      expect(g.bones.rightLowerLeg![0]).toBeGreaterThan(0);
    }
  });

  it("il passo segue la velocità: niente piedi che scivolano", () => {
    const leg = 130;
    const side = 0.87;
    for (const speed of [60, 120]) {
      const [a, c] = stride(speed, leg, side);
      // Strada fatta in un ciclo (due passi) per i cicli al secondo = la velocità.
      expect(2 * 2 * leg * side * Math.sin(a) * c).toBeCloseTo(speed);
    }
    expect(stride(120, leg, side)[0]).toBeGreaterThan(stride(60, leg, side)[0]);
    // Molto lento: passi corti ma non da formica, e il ritmo cala.
    const [slowA, slowC] = stride(5, leg, side);
    expect(slowA).toBe(0.14);
    expect(slowC).toBeLessThan(0.2);
    // Fermo: passi sul posto, al ritmo di sempre.
    expect(stride(0, leg, side)).toEqual([0.22, 0.8]);
  });

  it("con il mouse fermo guarda te o si guarda intorno, ma non alle spalle", () => {
    const seq = (values: number[]) => {
      let i = 0;
      return () => values[i++ % values.length];
    };
    expect(nextGlance(seq([0.1, 0.5])).target).toBe("camera");
    const around = nextGlance(seq([0.9, 0.2, 1 - 1e-9, 0.5, 0.5]));
    expect(Array.isArray(around.target)).toBe(true);
    const [yaw, pitch] = around.target as [number, number];
    expect(yaw).toBeLessThan(0);
    expect(Math.abs(yaw)).toBeLessThan(0.9);
    expect(Math.abs(pitch)).toBeLessThan(0.3);
    for (let i = 0; i < 50; i++) {
      const g = nextGlance(Math.random);
      expect(g.hold).toBeGreaterThan(1);
      expect(g.hold).toBeLessThan(5.1);
    }
  });
});
