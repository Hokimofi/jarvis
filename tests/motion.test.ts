import { describe, it, expect } from "vitest";
import { Smoother, FrameLimiter, eyeOffset } from "../src/lib/motion";

describe("Smoother", () => {
  it("sobe mais rápido do que desce e fica em [0,1]", () => {
    const s = new Smoother(0.5, 0.1);
    const up = s.push(1, 16);
    const s2 = new Smoother(0.5, 0.1);
    for (let i = 0; i < 200; i++) s2.push(1, 16);
    const down = 1 - s2.push(0, 16);
    expect(up).toBeGreaterThan(down);
    expect(new Smoother(0.5, 0.1).push(5, 16)).toBeLessThanOrEqual(1);
    expect(new Smoother(0.5, 0.1).push(-1, 16)).toBeGreaterThanOrEqual(0);
  });
});

describe("FrameLimiter", () => {
  it("limita a 30 FPS", () => {
    const f = new FrameLimiter(30);
    expect(f.shouldRender(0)).toBe(true);
    expect(f.shouldRender(20)).toBe(false);
    expect(f.shouldRender(34)).toBe(true);
  });
});

describe("eyeOffset", () => {
  it("satura e preserva direção", () => {
    const far = eyeOffset(1000, 0, 6);
    expect(far.x).toBeCloseTo(6, 1);
    expect(far.y).toBeCloseTo(0, 5);
    expect(eyeOffset(0, 0, 6)).toEqual({ x: 0, y: 0 });
    const d = eyeOffset(30, 40, 6);
    const m = Math.hypot(d.x, d.y);
    expect(m).toBeLessThanOrEqual(6);
    expect(d.x / m).toBeCloseTo(0.6, 5);
    expect(d.y / m).toBeCloseTo(0.8, 5);
  });
});

describe("FrameLimiter com vsync real (60 Hz com variação)", () => {
  // Marcas de rAF a 60 Hz com ±0,4 ms de variação, como no WebView2.
  const stamps = Array.from({ length: 600 }, (_, i) => i * (1000 / 60) + (i % 2 ? 0.4 : -0.4));
  const gaps = (fps: number) => {
    const f = new FrameLimiter(fps);
    const out = stamps.filter((t) => f.shouldRender(t));
    return out.slice(1).map((t, i) => t - out[i]);
  };
  it("a 60 quadros desenha todos, sem pular", () => {
    expect(Math.max(...gaps(60))).toBeLessThan(18);
  });
  it("a 30 quadros mantém o ritmo (nunca cai para 20 num quadro)", () => {
    expect(Math.max(...gaps(30))).toBeLessThan(35);
    expect(gaps(30).length).toBeGreaterThan(290);
  });
});
