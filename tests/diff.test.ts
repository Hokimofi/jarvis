import { describe, expect, it } from "vitest";
import { diffLines } from "../src/lib/diff";

describe("comparação de versões", () => {
  it("marca o que saiu e o que entrou, mantendo o resto", () => {
    expect(diffLines("a\nb\nc", "a\nc\nd")).toEqual([
      { kind: "same", text: "a" },
      { kind: "removed", text: "b" },
      { kind: "same", text: "c" },
      { kind: "added", text: "d" },
    ]);
  });
  it("textos iguais não têm mudanças", () => {
    expect(diffLines("x\ny", "x\r\ny").every((l) => l.kind === "same")).toBe(true);
  });
});
