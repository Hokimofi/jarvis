import { describe, it, expect } from "vitest";
import { chooseRenderer } from "../src/capsule/chooseRenderer";

const win = (reduce: boolean) => ({ matchMedia: (q: string) => ({ matches: reduce && q.includes("prefers-reduced-motion: reduce") }) });

describe("chooseRenderer", () => {
  it("usa SVG com redução de movimento", () => expect(chooseRenderer(win(true), true)).toBe("svg"));
  it("usa SVG sem WebGL", () => expect(chooseRenderer(win(false), false)).toBe("svg"));
  it("usa WebGL no caso normal", () => expect(chooseRenderer(win(false), true)).toBe("webgl"));
});
