import { describe, it, expect } from "vitest";
import { next, eyesOpacity, type SphereState } from "../src/lib/stateMachine";

describe("máquina de estados da esfera", () => {
  it("segue o fluxo principal", () => {
    expect(next("oculto", "mostrar")).toBe("mascote");
    expect(next("mascote", "ativar")).toBe("ouvindo");
    expect(next("ouvindo", "processar")).toBe("pensando");
    expect(next("pensando", "responder")).toBe("falando");
    expect(next("falando", "concluir")).toBe("mascote");
    expect(next("ouvindo", "concluir")).toBe("mascote");
  });
  it("ocultar vale de qualquer estado", () => {
    for (const s of ["oculto", "mascote", "ouvindo", "pensando", "falando"] as SphereState[]) {
      expect(next(s, "ocultar")).toBe("oculto");
    }
  });
  it("evento inválido mantém o estado", () => {
    expect(next("oculto", "responder")).toBe("oculto");
    expect(next("mascote", "concluir")).toBe("mascote");
  });
  it("ativar a partir de oculto já ouve", () => {
    expect(next("oculto", "ativar")).toBe("ouvindo");
  });
  it("olhos só no mascote", () => {
    expect(eyesOpacity("mascote")).toBe(1);
    expect(eyesOpacity("ouvindo")).toBe(0);
    expect(eyesOpacity("falando")).toBe(0);
  });
});
