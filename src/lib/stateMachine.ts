import type { SphereState } from "./ipc";
export type { SphereState } from "./ipc";
export type SphereEvent = "mostrar" | "ativar" | "processar" | "responder" | "concluir" | "ocultar";

const T: Record<SphereState, Partial<Record<SphereEvent, SphereState>>> = {
  oculto: { mostrar: "mascote", ativar: "ouvindo" },
  mascote: { ativar: "ouvindo" },
  ouvindo: { processar: "pensando", concluir: "mascote" },
  pensando: { responder: "falando", concluir: "mascote" },
  falando: { concluir: "mascote", ativar: "ouvindo" },
};

export function next(s: SphereState, e: SphereEvent): SphereState {
  if (e === "ocultar") return "oculto";
  return T[s][e] ?? s;
}

export function eyesOpacity(s: SphereState): number {
  return s === "mascote" ? 1 : 0;
}
