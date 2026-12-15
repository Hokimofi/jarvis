import { describe, it, expect } from "vitest";
import { saveSettings, hotkeyFromEvent } from "../src/settings/form";
import type { Settings } from "../src/lib/ipc";

const base: Settings = {
  version: 1, hotkey: "Ctrl+Alt+J", autostart: false, corner: "topCenter", monitor: null,
  width: 200, height: 64, opacity: 0.96, displaySeconds: 8, destroyAfterSeconds: 60,
  mascotAlwaysVisible: false, eyesFollowCursor: true, economyMode: false, privateMode: false,
  wakeEnabled: false, wakeThreshold: 0.5, geminiModel: null, voiceName: "Charon", continuous: false,
  transcription: false, userName: "Davi", aiPreference: "auto", autoSwitch: true, dataDir: null, downloadSound: true, city: "", welcomed: true,
};

describe("saveSettings", () => {
  it("mostra o que o núcleo devolveu (valores limitados)", async () => {
    const invoke = async (_c: string, a: { settings: Settings }) => ({ ...a.settings, width: 480 });
    const r = await saveSettings(invoke, { ...base, width: 9999 });
    expect(r).toEqual({ ok: true, settings: { ...base, width: 480 } });
  });
  it("devolve o erro do núcleo sem perder o rascunho", async () => {
    const invoke = async () => { throw "Atalho inválido"; };
    const r = await saveSettings(invoke, base);
    expect(r).toEqual({ ok: false, error: "Atalho inválido" });
  });
});

describe("hotkeyFromEvent", () => {
  const ev = (code: string, m: Partial<KeyboardEvent> = {}) => ({ code, key: "", ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...m });
  it("monta modificadores + tecla", () => {
    expect(hotkeyFromEvent(ev("KeyK", { ctrlKey: true, altKey: true }))).toBe("Ctrl+Alt+K");
    expect(hotkeyFromEvent(ev("Digit1", { shiftKey: true, ctrlKey: true }))).toBe("Ctrl+Shift+1");
    expect(hotkeyFromEvent(ev("F9", { altKey: true }))).toBe("Alt+F9");
    expect(hotkeyFromEvent(ev("Space", { metaKey: true }))).toBe("Super+Space");
  });
  it("exige modificador e ignora tecla só de modificador", () => {
    expect(hotkeyFromEvent(ev("KeyK"))).toBeNull();
    expect(hotkeyFromEvent(ev("ControlLeft", { ctrlKey: true }))).toBeNull();
  });
  it("usa e.key quando e.code vem vazio (entrada sem scan code)", () => {
    expect(hotkeyFromEvent(ev("", { key: "k", ctrlKey: true, altKey: true }))).toBe("Ctrl+Alt+K");
    expect(hotkeyFromEvent(ev("", { key: "F8" }))).toBe("F8");
    expect(hotkeyFromEvent(ev("", { key: "7", ctrlKey: true }))).toBe("Ctrl+7");
    expect(hotkeyFromEvent(ev("", { key: " ", metaKey: true }))).toBe("Super+Space");
    expect(hotkeyFromEvent(ev("", { key: "Control", ctrlKey: true }))).toBeNull();
  });
  it("aceita F-keys sozinhas", () => {
    expect(hotkeyFromEvent(ev("F8"))).toBe("F8");
  });
});
