import {
  WebGLRenderer, Scene, PerspectiveCamera, SphereGeometry, ShaderMaterial, Mesh, Group,
  CircleGeometry, MeshBasicMaterial,
} from "three";
import { vertexShader, fragmentShader } from "./sphereShader";
import { FrameLimiter, ease, eyeOffset } from "../lib/motion";
import { eyesOpacity, type SphereState } from "../lib/stateMachine";

const GLASS_MS = 450;
/** Curso máximo dos olhos, proporcional ao tamanho da esfera (6 px numa esfera de 80 px). */
const EYE_RANGE = 0.075;
const MAX_TILT = (4 * Math.PI) / 180;

/** Esfera 3D do JARVIS. Renderiza só entre start() e stop(); dispose() libera a GPU. */
export class SphereRenderer {
  private renderer: WebGLRenderer;
  private scene = new Scene();
  private camera = new PerspectiveCamera(30, 1, 0.1, 10);
  private group = new Group();
  private material: ShaderMaterial;
  private eyes: Mesh[] = [];
  private eyeMat = new MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 1 });
  private limiter: FrameLimiter;
  private raf = 0;
  private running = false;
  private last = 0;
  private state: SphereState = "mascote";
  private level = 0;
  private levelShown = 0;
  private speed = 0.12;
  private eyeMax = 6;
  private glass = 0;
  private flow = 0;
  private eyesAlpha = 1;
  private eyeTarget = { x: 0, y: 0 };
  private eyePos = { x: 0, y: 0 };
  private nextBlink = 0;
  private blinkStart = -1;
  private pxPerUnit = 40;
  onContextLost: () => void = () => {};

  constructor(private canvas: HTMLCanvasElement, opts: { economy: boolean }) {
    this.renderer = new WebGLRenderer({ canvas, alpha: true, antialias: !opts.economy, powerPreference: "low-power" });
    this.renderer.setClearColor(0x000000, 0);
    this.renderer.setPixelRatio(opts.economy ? 1 : Math.min(window.devicePixelRatio || 1, 2));
    this.limiter = new FrameLimiter(opts.economy ? 30 : 60);
    this.camera.position.set(0, 0, 4.4);
    this.material = new ShaderMaterial({
      vertexShader, fragmentShader,
      uniforms: { uTime: { value: 0 }, uFlow: { value: 0 }, uLevel: { value: 0 }, uGlass: { value: 0 } },
    });
    this.group.add(new Mesh(new SphereGeometry(1, 64, 48), this.material));
    const eyeGeo = new CircleGeometry(0.105, 32);
    for (const x of [-0.3, 0.3]) {
      const e = new Mesh(eyeGeo, this.eyeMat);
      e.position.set(x, 0.12, 1.0);
      e.scale.y = 1.3;
      this.eyes.push(e);
      this.group.add(e);
    }
    this.scene.add(this.group);
    canvas.addEventListener("webglcontextlost", this.lost, false);
    this.resize();
    this.scheduleBlink(0);
  }

  private lost = (e: Event) => { e.preventDefault(); this.stop(); this.onContextLost(); };

  resize(): void {
    const w = this.canvas.clientWidth || 1;
    const h = this.canvas.clientHeight || 1;
    this.renderer.setSize(w, h, false);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    // Altura visível no plano z=0 em unidades → pixels por unidade.
    const visible = 2 * Math.tan((this.camera.fov * Math.PI) / 360) * this.camera.position.z;
    this.pxPerUnit = h / visible;
    this.eyeMax = h * EYE_RANGE;
  }

  setState(s: SphereState): void { this.state = s; }
  setLevel(v: number): void { this.level = Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0; }
  setEyes(dx: number, dy: number): void { this.eyeTarget = eyeOffset(dx, dy, this.eyeMax); }

  start(): void {
    if (this.running) return;
    this.running = true;
    this.last = performance.now();
    this.raf = requestAnimationFrame(this.frame);
  }

  stop(): void {
    this.running = false;
    cancelAnimationFrame(this.raf);
  }

  dispose(): void {
    this.stop();
    this.canvas.removeEventListener("webglcontextlost", this.lost);
    this.scene.traverse((o) => { if (o instanceof Mesh) o.geometry.dispose(); });
    this.material.dispose();
    this.eyeMat.dispose();
    this.renderer.dispose();
  }

  private scheduleBlink(now: number): void { this.nextBlink = now + 3000 + Math.random() * 4000; }

  private frame = (now: number) => {
    if (!this.running) return;
    this.raf = requestAnimationFrame(this.frame);
    if (!this.limiter.shouldRender(now)) return;
    const dt = Math.min(100, now - this.last);
    this.last = now;
    const t = now / 1000;

    const glassTarget = this.state === "mascote" || this.state === "oculto" ? 0 : 1;
    this.glass += Math.sign(glassTarget - this.glass) * Math.min(Math.abs(glassTarget - this.glass), dt / GLASS_MS);
    const eyesTarget = eyesOpacity(this.state);
    this.eyesAlpha += (eyesTarget - this.eyesAlpha) * Math.min(1, dt / 180);

    // Ritmo dos reflexos: escuta/fala seguem o nível real; pensando desliza devagar.
    // O nível chega em degraus (~30/s) e o ritmo muda com o estado: ambos são suavizados por quadro.
    this.levelShown += (this.level - this.levelShown) * ease(dt, 90);
    const speed = this.state === "pensando" ? 0.18 : 0.12 + 0.9 * this.levelShown;
    this.speed += (speed - this.speed) * ease(dt, 250);
    this.flow += (dt / 1000) * this.speed;

    const u = this.material.uniforms;
    u.uTime.value = t;
    u.uFlow.value = this.flow;
    u.uLevel.value = this.state === "pensando" ? 0 : this.levelShown;
    u.uGlass.value = this.glass;

    // Olhos: interpolação suave, piscadas ocasionais.
    this.eyePos.x += (this.eyeTarget.x - this.eyePos.x) * ease(dt, 90);
    this.eyePos.y += (this.eyeTarget.y - this.eyePos.y) * ease(dt, 90);
    if (this.blinkStart < 0 && now >= this.nextBlink) this.blinkStart = now;
    let blink = 1;
    if (this.blinkStart >= 0) {
      const p = (now - this.blinkStart) / 140;
      if (p >= 1) { this.blinkStart = -1; this.scheduleBlink(now); }
      else blink = 1 - 0.9 * Math.sin(p * Math.PI);
    }
    this.eyeMat.opacity = this.eyesAlpha;
    this.eyes.forEach((e, i) => {
      e.visible = this.eyesAlpha > 0.01;
      e.position.x = (i === 0 ? -0.3 : 0.3) + this.eyePos.x / this.pxPerUnit;
      e.position.y = 0.12 - this.eyePos.y / this.pxPerUnit;
      e.scale.y = 1.3 * blink;
    });

    // Flutuação ±1,5 px e inclinação contida (≤ 4°) na direção do olhar.
    this.group.position.y = (Math.sin(t * 0.9) * 1.5) / this.pxPerUnit;
    const tilt = (this.eyePos.x / this.eyeMax) * MAX_TILT * (1 - this.glass);
    this.group.rotation.z = -tilt * 0.6;
    this.group.rotation.y = tilt;

    this.renderer.render(this.scene, this.camera);
  };
}
