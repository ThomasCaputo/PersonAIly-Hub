// Il disegno di un personaggio VRM (ADR 0033, fase 5) con three.js e
// three-vrm. Questo modulo si carica solo quando il personaggio scelto è un
// VRM: con un personaggio a immagini three.js non entra nella finestra.
//
// Il modello arriva come dati binari dal nucleo (niente rete). Sopra la posa
// di ogni stato (vrmPose.ts) si aggiungono, a ogni fotogramma: respiro,
// palpebre, sguardo verso il mouse, bocca che segue la voce, passi, e la
// fisica di capelli e vestiti di three-vrm, che sente anche gli spostamenti
// della finestra.

import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { VRMLoaderPlugin, VRMUtils, type VRM } from "@pixiv/three-vrm";
import {
  approach,
  BONES,
  headTurn,
  IDLE_GAZE_AFTER,
  mouthOpening,
  nextGlance,
  type Glance,
  MOUTH_EXPRESSIONS,
  pickVowel,
  poseFor,
  emotionExpression,
  gait,
  pointingArm,
  stride as strideFor,
  type BoneName,
  type Pose,
  type Vec3,
} from "./vrmPose";

/** Un rettangolo in pixel CSS dentro la tela. */
export type Rect = { x: number; y: number; width: number; height: number };

export type StageInput = {
  state: string;
  direction: number;
  /** Emozione → espressione scelta nel pacchetto. */
  emotions: Record<string, string>;
  /** Quanto veloce si sposta mentre cammina, in pixel CSS della tela al secondo. */
  walkSpeed?: number;
  /** Il punto da indicare, in pixel CSS rispetto alla tela (anche fuori). */
  point?: [number, number] | null;
};

const FPS = 30;
const SLEEP_FPS = 15;
/** Angolo verticale della camera: stretto, quasi senza prospettiva. */
const FOV = 22;
/** Uno spostamento della finestra più lungo di così è un salto, non un movimento. */
const JUMP_PX = 160;

export class VrmStage {
  private renderer: THREE.WebGLRenderer;
  private scene = new THREE.Scene();
  private camera = new THREE.PerspectiveCamera(FOV, 1, 0.05, 50);
  /** Camera e personaggio insieme: si spostano con la finestra. */
  private rig = new THREE.Group();
  private vrm: VRM | null = null;
  private v0 = false;
  private baseYaw = 0;
  private height = 1.6;
  private floor = 0;
  private hipsHeight = 0.8;
  private restHipsY = 0;
  private bones = new Map<BoneName, THREE.Object3D>();
  private current = new Map<BoneName, Vec3>();
  private drop = 0;
  private yaw = 0;
  private head: [number, number] = [0, 0];
  private expressions = new Map<string, number>();
  private known = new Set<string>();
  private lookTarget = new THREE.Object3D();
  private input: StageInput = { state: "idle", direction: 1, emotions: {} };
  private cursor: [number, number] | null = null;
  /** Quando il mouse si è mosso l'ultima volta (secondi dell'animazione). */
  private cursorMovedAt = 0;
  /** Lo sguardo di adesso con il mouse fermo, e fino a quando. */
  private glance: (Glance & { until: number }) | null = null;
  private time = 0;
  private walkPhase = 0;
  /** Quanto cammina (0–1): i passi entrano ed escono dolcemente. */
  private walkWeight = 0;
  private walkStride = 0.22;
  private restHipsX = 0;
  private blink = { next: 2, closing: -1 };
  private mouth = { level: 0, at: 0, open: 0, vowel: "aa", vowelAt: 0 };
  private window: { origin: [number, number]; last: [number, number] } | null = null;
  private size = { width: 1, height: 1 };
  private frame = 0;
  private last = 0;
  private boundsAt = 0;
  private disposed = false;
  onBounds: ((rect: Rect) => void) | null = null;

  constructor(canvas: HTMLCanvasElement) {
    this.renderer = new THREE.WebGLRenderer({ canvas, alpha: true, antialias: true, premultipliedAlpha: true });
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    const light = new THREE.DirectionalLight(0xffffff, Math.PI);
    light.position.set(0.6, 1.2, 1.4).normalize();
    this.scene.add(light, new THREE.AmbientLight(0xffffff, 0.35 * Math.PI));
    this.rig.add(this.camera, this.lookTarget);
    this.scene.add(this.rig);
  }

  /** Legge il modello (un `.vrm` intero) e comincia a disegnarlo. */
  async load(data: ArrayBuffer): Promise<void> {
    const loader = new GLTFLoader();
    loader.register((parser) => new VRMLoaderPlugin(parser));
    const gltf = await loader.parseAsync(data, "");
    const vrm = gltf.userData.vrm as VRM | undefined;
    if (!vrm) throw new Error("not a VRM");
    if (this.disposed) {
      VRMUtils.deepDispose(gltf.scene);
      return;
    }
    VRMUtils.removeUnnecessaryVertices(gltf.scene);
    VRMUtils.combineSkeletons(gltf.scene);
    VRMUtils.combineMorphs(vrm);
    // VRM 0.x guarda verso -Z: si gira, e le rotazioni delle ossa vanno
    // specchiate su x e z (come negli esempi di three-vrm).
    this.v0 = vrm.meta?.metaVersion === "0";
    VRMUtils.rotateVRM0(vrm);
    this.baseYaw = vrm.scene.rotation.y;
    vrm.scene.traverse((o) => (o.frustumCulled = false));
    this.rig.add(vrm.scene);
    this.vrm = vrm;

    for (const name of BONES) {
      const node = vrm.humanoid.getNormalizedBoneNode(name);
      if (node) {
        this.bones.set(name, node);
        this.current.set(name, [0, 0, 0]);
      }
    }
    for (const expression of vrm.expressionManager?.expressions ?? []) {
      this.known.add(expression.expressionName);
    }
    if (vrm.lookAt) vrm.lookAt.target = this.lookTarget;

    // La misura del personaggio, in posa di riposo, per inquadrarlo.
    vrm.scene.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(vrm.scene);
    this.floor = box.min.y;
    this.height = Math.max(0.3, box.max.y - box.min.y);
    const hips = this.bones.get("hips");
    if (hips) {
      this.restHipsY = hips.position.y;
      this.restHipsX = hips.position.x;
      this.hipsHeight = Math.max(0.1, hips.getWorldPosition(new THREE.Vector3()).y - this.floor);
    }
    this.frameCamera();
    this.start();
  }

  /** La grandezza della tela, in pixel CSS. */
  setSize(width: number, height: number) {
    this.size = { width: Math.max(1, width), height: Math.max(1, height) };
    this.renderer.setSize(this.size.width, this.size.height, false);
    this.camera.aspect = this.size.width / this.size.height;
    this.frameCamera();
  }

  set(input: StageInput) {
    this.input = input;
  }

  /** Dove sta il mouse, in pixel CSS rispetto alla tela (`null`: non si sa). */
  setCursor(cursor: [number, number] | null) {
    const before = this.cursor;
    const moved = !before || !cursor || Math.abs(before[0] - cursor[0]) + Math.abs(before[1] - cursor[1]) > 3;
    if (moved) {
      this.cursorMovedAt = this.time;
      this.glance = null;
    }
    this.cursor = cursor;
  }

  /** Il volume della voce che sta parlando (0–1). */
  setMouthLevel(level: number) {
    this.mouth.level = level;
    this.mouth.at = performance.now();
  }

  /** La finestra si è spostata (pixel fisici): capelli e vestiti lo sentono. */
  setWindowPosition(x: number, y: number) {
    if (!this.window) {
      this.window = { origin: [x, y], last: [x, y] };
      return;
    }
    const [lx, ly] = this.window.last;
    if (Math.abs(x - lx) + Math.abs(y - ly) > JUMP_PX * (window.devicePixelRatio || 1)) {
      // Un salto (rimesso a terra, un altro schermo): niente scossone.
      this.window.origin = [this.window.origin[0] + x - lx, this.window.origin[1] + y - ly];
    }
    this.window.last = [x, y];
  }

  dispose() {
    this.disposed = true;
    cancelAnimationFrame(this.frame);
    if (this.vrm) {
      this.vrm.scene.traverse((obj) => {
        const mesh = obj as THREE.Mesh;
        const materials = Array.isArray(mesh.material) ? mesh.material : mesh.material ? [mesh.material] : [];
        for (const mat of materials) {
          for (const value of Object.values(mat)) {
            if (value instanceof THREE.Texture) {
              const img = value.image as { close?: () => void } | null | undefined;
              if (img && typeof img.close === "function") {
                try {
                  img.close();
                } catch {
                  // Già chiuso.
                }
              }
            }
          }
        }
      });
      VRMUtils.deepDispose(this.vrm.scene);
    }
    this.renderer.dispose();
    this.renderer.forceContextLoss();
    this.vrm = null;
  }

  // ── Inquadratura ─────────────────────────────────────────────────────

  /** Quanta altezza del mondo si vede nella tela. */
  private visibleHeight() {
    return this.height * 1.1;
  }

  private frameCamera() {
    const visible = this.visibleHeight();
    const distance = visible / 2 / Math.tan(THREE.MathUtils.degToRad(FOV / 2));
    // I piedi appena sopra il bordo basso della tela.
    const centerY = this.floor - this.height * 0.02 + visible / 2;
    // Guarda dritto davanti a sé (-Z): `lookAt` userebbe il mondo, e la camera
    // sta in `rig`, che si sposta con la finestra.
    this.camera.position.set(0, centerY, distance);
    this.camera.rotation.set(0, 0, 0);
    this.camera.updateProjectionMatrix();
  }

  // ── Animazione ───────────────────────────────────────────────────────

  private start() {
    const loop = (now: number) => {
      if (this.disposed) return;
      this.frame = requestAnimationFrame(loop);
      const fps = this.input.state === "sleep" ? SLEEP_FPS : FPS;
      if (now - this.last < 1000 / fps - 2) return;
      const dt = this.last ? Math.min((now - this.last) / 1000, 0.1) : 1 / fps;
      this.last = now;
      this.update(dt, now);
      this.renderer.render(this.scene, this.camera);
      if (now - this.boundsAt > 200) {
        this.boundsAt = now;
        this.reportBounds();
      }
    };
    this.frame = requestAnimationFrame(loop);
  }

  private has = (name: string) => this.known.has(name);

  private update(dt: number, now: number) {
    const vrm = this.vrm;
    if (!vrm) return;
    this.time += dt;
    const { state, direction, emotions } = this.input;
    const pose = poseFor(state, direction, (e) => emotionExpression(e, emotions, this.has));
    if (pose.pointing && this.input.point) {
      pose.bones = { ...pose.bones, ...pointingArm(pose.pointing, this.pointElevation(pose.pointing, this.input.point)) };
    }

    this.moveRig();
    this.updateBones(pose, dt);
    this.updateLook(pose, dt);
    this.updateExpressions(pose, dt, now);
    // La fisica di capelli e vestiti con passi lunghi (finestra rallentata) esplode.
    vrm.update(Math.min(dt, 1 / 24));
  }

  /** Personaggio e camera seguono la finestra nel mondo: a schermo restano fermi. */
  private moveRig() {
    if (!this.window) return;
    const perPixel = this.visibleHeight() / (this.size.height * (window.devicePixelRatio || 1));
    const [ox, oy] = this.window.origin;
    const [x, y] = this.window.last;
    this.rig.position.set((x - ox) * perPixel, -(y - oy) * perPixel, 0);
  }

  private updateBones(pose: Pose, dt: number) {
    const breath = Math.sin((this.time * 2 * Math.PI) / pose.breath);
    const sway = Math.sin(this.time * 0.7);
    const dynamic = new Map<BoneName, Vec3>();
    const add = (bone: BoneName, x: number, y: number, z: number) => {
      const d = dynamic.get(bone) ?? [0, 0, 0];
      dynamic.set(bone, [d[0] + x, d[1] + y, d[2] + z]);
    };
    // Respiro e un leggero ondeggiare: non sta mai fermo come una statua.
    add("chest", breath * 0.025, 0, 0);
    add("spine", breath * 0.01, sway * 0.02, sway * 0.012);
    add("leftUpperArm", 0, 0, -breath * 0.02);
    add("rightUpperArm", 0, 0, breath * 0.02);
    let bob = 0;
    let shift = 0;
    // I passi entrano e escono in un attimo, non di colpo; il ritmo segue la velocità.
    this.walkWeight = approach(this.walkWeight, pose.walking ? 1 : 0, 5, dt);
    if (this.walkWeight > 0.01) {
      if (pose.walking) {
        const legPx = this.hipsHeight / (this.visibleHeight() / this.size.height);
        const [amplitude, cadence] = strideFor(this.input.walkSpeed ?? 0, legPx, Math.abs(Math.sin(this.yaw)));
        this.walkStride = approach(this.walkStride, amplitude, 4, dt);
        this.walkPhase += dt * 2 * Math.PI * cadence;
      } else {
        // Finisce il passo che stava facendo.
        this.walkPhase += dt * 2 * Math.PI * 0.8;
      }
      const w = this.walkWeight;
      const step = gait(this.walkPhase, this.walkStride);
      for (const [name, [x, y, z]] of Object.entries(step.bones) as [BoneName, Vec3][]) add(name, x * w, y * w, z * w);
      bob -= step.drop * this.hipsHeight * w;
      shift = step.shift * this.hipsHeight * w;
    } else {
      this.walkPhase = 0;
    }
    if (pose.dangling) {
      const swing = Math.sin(this.time * 3.2);
      add("leftUpperLeg", swing * 0.18, 0, 0);
      add("rightUpperLeg", -swing * 0.18, 0, 0);
      add("hips", 0, 0, swing * 0.05);
    }
    if (pose.bouncing) bob += Math.abs(Math.sin(this.time * 5)) * this.height * 0.015;
    if (pose.waving) {
      // L'avambraccio va avanti e indietro: la mano saluta.
      const w = Math.sin(this.time * 9);
      add("rightLowerArm", 0, 0, w * 0.35);
      add("rightHand", 0, 0, w * 0.2);
    }
    if (pose.stretching) {
      // Ogni mezzo minuto circa alza le braccia e si stiracchia per un paio di secondi.
      const s = Math.max(0, Math.sin(this.time * 0.21) - 0.93) / 0.07;
      add("leftUpperArm", -s * 0.4, 0, s * 2.2);
      add("rightUpperArm", -s * 0.4, 0, -s * 2.2);
      add("spine", -s * 0.12, 0, 0);
      add("head", -s * 0.2, 0, 0);
    }
    // Mentre parla annuisce appena, a tempo con la voce.
    add("head", this.mouth.open * 0.06, 0, 0);

    const rate = 7;
    for (const [name, node] of this.bones) {
      const target = pose.bones[name] ?? [0, 0, 0];
      const cur = this.current.get(name) ?? [0, 0, 0];
      const next: Vec3 = [approach(cur[0], target[0], rate, dt), approach(cur[1], target[1], rate, dt), approach(cur[2], target[2], rate, dt)];
      this.current.set(name, next);
      const d = dynamic.get(name) ?? [0, 0, 0];
      let [x, y, z] = [next[0] + d[0], next[1] + d[1], next[2] + d[2]];
      if (name === "neck") {
        x += this.head[0] * 0.4;
        y += this.head[1] * 0.4;
      } else if (name === "head") {
        x += this.head[0] * 0.6;
        y += this.head[1] * 0.6;
      }
      node.rotation.set(this.v0 ? -x : x, y, this.v0 ? -z : z);
    }
    // Più lento delle ossa: una discesa brusca farebbe volare capelli e vestiti.
    this.drop = approach(this.drop, pose.drop, 3, dt);
    const hips = this.bones.get("hips");
    if (hips) {
      hips.position.y = this.restHipsY - this.drop * this.hipsHeight + bob;
      hips.position.x = this.restHipsX + (this.v0 ? -shift : shift);
    }
    this.yaw = approach(this.yaw, pose.yaw, 5, dt);
    if (this.vrm) this.vrm.scene.rotation.y = this.baseYaw + this.yaw;
  }

  /** Testa e occhi: verso il mouse, verso chi guarda, in alto o davanti. */
  private updateLook(pose: Pose, dt: number) {
    const head = this.bones.get("head");
    if (!head) return;
    const headPos = head.getWorldPosition(new THREE.Vector3());
    const target = new THREE.Vector3();
    const cameraPos = this.camera.getWorldPosition(new THREE.Vector3());
    const facing = new THREE.Vector3(Math.sin(this.yaw), 0, Math.cos(this.yaw));
    switch (pose.look) {
      case "cursor":
      case "point": {
        const spot = pose.look === "point" ? (this.input.point ?? null) : this.cursor;
        // Mouse fermo da un po': smette di seguirlo, guarda te o si guarda intorno.
        if (pose.look === "cursor" && spot && this.time - this.cursorMovedAt > IDLE_GAZE_AFTER) {
          if (!this.glance || this.time > this.glance.until) {
            const next = nextGlance(Math.random);
            this.glance = { ...next, until: this.time + next.hold };
          }
          const { target: where } = this.glance;
          if (where === "camera") {
            target.copy(cameraPos);
          } else {
            const [yaw, pitch] = where;
            const dir = new THREE.Vector3(Math.sin(this.yaw + yaw), -Math.sin(pitch), Math.cos(this.yaw + yaw));
            target.copy(headPos).addScaledVector(dir, 1);
          }
          break;
        }
        if (spot) {
          // Il mouse su un piano davanti al personaggio, a un quarto della strada
          // verso la camera: più è vicino al viso, più gira la testa.
          const ndc = new THREE.Vector3((spot[0] / this.size.width) * 2 - 1, -(spot[1] / this.size.height) * 2 + 1, 0.5);
          const ray = ndc.unproject(this.camera).sub(cameraPos).normalize();
          const depth = (headPos.z + (cameraPos.z - headPos.z) * 0.25 - cameraPos.z) / ray.z;
          target.copy(cameraPos).addScaledVector(ray, depth);
        } else {
          target.copy(cameraPos);
        }
        break;
      }
      case "camera":
        target.copy(cameraPos);
        break;
      case "up":
        target.copy(headPos).add(new THREE.Vector3(-0.3, 0.45, 1));
        break;
      default:
        target.copy(headPos).addScaledVector(facing, 1).add(new THREE.Vector3(0, -0.1, 0));
    }
    this.lookTarget.position.copy(this.rig.worldToLocal(target.clone()));
    // La testa segue solo in parte: il resto lo fanno gli occhi.
    const local = target.clone().sub(headPos);
    const cos = Math.cos(-this.yaw);
    const sin = Math.sin(-this.yaw);
    const dx = local.x * cos + local.z * sin;
    const dz = -local.x * sin + local.z * cos;
    const [pitch, yaw] = pose.look === "closed" ? [0, 0] : headTurn(dx, local.y, dz);
    this.head = [approach(this.head[0], pitch * 0.7, 4, dt), approach(this.head[1], yaw * 0.7, 4, dt)];
  }

  private updateExpressions(pose: Pose, dt: number, now: number) {
    const manager = this.vrm?.expressionManager;
    if (!manager) return;
    const target = new Map<string, number>(Object.entries(pose.expressions));

    // Palpebre: chiuse se dorme o non guarda, altrimenti un battito ogni tanto.
    let blink = 0;
    if (pose.look === "closed") {
      blink = 1;
    } else {
      this.blink.next -= dt;
      if (this.blink.next <= 0 && this.blink.closing < 0) this.blink.closing = 0;
      if (this.blink.closing >= 0) {
        this.blink.closing += dt;
        blink = Math.sin(Math.min(1, this.blink.closing / 0.16) * Math.PI);
        if (this.blink.closing >= 0.16) {
          this.blink.closing = -1;
          this.blink.next = 2 + Math.random() * 4;
        }
      }
    }
    target.set("blink", Math.max(target.get("blink") ?? 0, blink));

    // Bocca: segue il volume della voce; senza voce (risposta solo scritta) si muove da sola.
    const speaking = now - this.mouth.at < 250;
    let open = speaking ? mouthOpening(this.mouth.level) : 0;
    if (!speaking && (this.input.state === "talk" || this.input.state === "mouthOpen")) {
      open = 0.35 + 0.3 * Math.sin(this.time * 14) * Math.sin(this.time * 5.3);
    }
    if (this.input.state === "bored" && Math.sin(this.time * 0.5) > 0.985) open = 1; // uno sbadiglio
    this.mouth.open = approach(this.mouth.open, open, 22, dt);
    if (now - this.mouth.vowelAt > 120) {
      this.mouth.vowelAt = now;
      this.mouth.vowel = pickVowel(Math.random());
    }
    for (const vowel of MOUTH_EXPRESSIONS) {
      target.set(vowel, Math.max(target.get(vowel) ?? 0, vowel === this.mouth.vowel ? this.mouth.open : 0));
    }

    for (const name of new Set([...this.expressions.keys(), ...target.keys()])) {
      const fast = name === "blink" || MOUTH_EXPRESSIONS.includes(name);
      const value = fast ? (target.get(name) ?? 0) : approach(this.expressions.get(name) ?? 0, target.get(name) ?? 0, 6, dt);
      this.expressions.set(name, value);
      if (this.known.has(name)) manager.setValue(name, value);
    }
  }

  /** L'angolo sopra l'orizzonte dalla spalla al punto da indicare (pixel della tela). */
  private pointElevation(side: number, point: [number, number]): number {
    const shoulder = this.bones.get(side >= 0 ? "leftUpperArm" : "rightUpperArm");
    if (!shoulder) return 0;
    const s = shoulder.getWorldPosition(new THREE.Vector3()).project(this.camera);
    const sx = ((s.x + 1) / 2) * this.size.width;
    const sy = ((1 - s.y) / 2) * this.size.height;
    return Math.atan2(sy - point[1], Math.max(8, Math.abs(point[0] - sx)));
  }

  /** Il rettangolo del personaggio nella tela, per i clic (il resto è trasparente). */
  private reportBounds() {
    if (!this.onBounds || this.bones.size === 0) return;
    const points: THREE.Vector3[] = [];
    const up = new THREE.Vector3(0, this.height * 0.1, 0);
    for (const [name, node] of this.bones) {
      const p = node.getWorldPosition(new THREE.Vector3());
      points.push(p);
      if (name === "head") points.push(p.clone().add(up));
    }
    let [minX, minY, maxX, maxY] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const p of points) {
      const s = p.project(this.camera);
      const x = ((s.x + 1) / 2) * this.size.width;
      const y = ((1 - s.y) / 2) * this.size.height;
      minX = Math.min(minX, x);
      maxX = Math.max(maxX, x);
      minY = Math.min(minY, y);
      maxY = Math.max(maxY, y);
    }
    if (!Number.isFinite(minX)) return;
    // Un margine per spalle, capelli e piedi, che non sono ossa.
    const pad = this.size.width * 0.08;
    const x = Math.max(0, minX - pad);
    const y = Math.max(0, minY - pad);
    this.onBounds({
      x,
      y,
      width: Math.min(this.size.width, maxX + pad) - x,
      height: Math.min(this.size.height, maxY + pad * 1.5) - y,
    });
  }
}
