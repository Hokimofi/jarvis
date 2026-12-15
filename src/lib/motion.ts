const FRAME_MS = 1000 / 60;
const clamp01 = (v: number) => (Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : 0);

/** Suavização exponencial com ataque/soltura independentes da taxa de quadros. */
export class Smoother {
  private v = 0;
  constructor(private attack: number, private release: number) {}
  push(target: number, dtMs: number): number {
    const t = clamp01(target);
    const k = t > this.v ? this.attack : this.release;
    const a = 1 - Math.pow(1 - k, Math.max(0, dtMs) / FRAME_MS);
    this.v = clamp01(this.v + (t - this.v) * a);
    return this.v;
  }
  get value(): number { return this.v; }
}

export class FrameLimiter {
  private last = -Infinity;
  private interval: number;
  constructor(fps: number) { this.interval = 1000 / fps; }
  setFps(fps: number): void { this.interval = 1000 / fps; }
  shouldRender(nowMs: number): boolean {
    // Folga de 4 ms: o rAF varia em torno do vsync; sem ela, quadros eram pulados ao acaso.
    if (nowMs - this.last < this.interval - 4) return false;
    this.last = nowMs;
    return true;
  }
}

/** Fração a aproximar do alvo neste quadro (independe da taxa de quadros). */
export function ease(dtMs: number, tauMs: number): number {
  return 1 - Math.exp(-Math.max(0, dtMs) / tauMs);
}

/** Deslocamento dos olhos em direção ao cursor, saturando suavemente em `maxPx`. */
export function eyeOffset(dx: number, dy: number, maxPx: number): { x: number; y: number } {
  const dist = Math.hypot(dx, dy);
  if (!Number.isFinite(dist) || dist === 0) return { x: 0, y: 0 };
  const mag = maxPx * Math.tanh(dist / 200);
  return { x: (dx / dist) * mag, y: (dy / dist) * mag };
}
