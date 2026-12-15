import { describe, expect, it } from "vitest";
import { suggestThreshold } from "../src/settings/voice";
import { VOICES } from "../src/lib/ipc";

describe("calibração da ativação", () => {
  it("não sugere nada quando a frase não foi reconhecida", () => {
    expect(suggestThreshold(0.05)).toBeNull();
    expect(suggestThreshold(Number.NaN)).toBeNull();
  });
  it("fica abaixo do pico, dentro dos limites", () => {
    expect(suggestThreshold(0.99)).toBe(0.59);
    expect(suggestThreshold(0.2)).toBe(0.12);
    expect(suggestThreshold(5)).toBe(0.8);
  });
});

describe("vozes", () => {
  it("a padrão (Charon) está na lista e não há repetidas", () => {
    expect(VOICES[0]).toBe("Charon");
    expect(new Set(VOICES).size).toBe(VOICES.length);
  });
});

import { appendTranscript } from "../src/lib/ipc";
describe("transcrição na cápsula", () => {
  it("junta pedaços da mesma fala e recomeça ao trocar quem fala", () => {
    let t = appendTranscript(null, { role: "voce", text: " Que horas" });
    t = appendTranscript(t, { role: "voce", text: " são?" });
    expect(t).toEqual({ role: "voce", text: "Que horas são?" });
    t = appendTranscript(t, { role: "jarvis", text: "São três." });
    expect(t).toEqual({ role: "jarvis", text: "São três." });
  });
  it("mostra só o fim de falas longas", () => {
    const t = appendTranscript(null, { role: "jarvis", text: "a".repeat(200) }, 10);
    expect(t.text).toBe("…" + "a".repeat(10));
  });
});
