import { describe, expect, it } from "vitest";
import { actionsFor, cmd, parseAliases, patchFrom, setAliases, toggleFallback, type AudioView, type EndpointView } from "../src/lib/audio";

const ep = (over: Partial<EndpointView> = {}): EndpointView => ({
  id: "x", name: "Fone (JBL)", device: "JBL", flow: "render", state: "active", bus: "bluetoothStereo", form: "headphones",
  container: "c", defaultConsole: false, defaultComms: false, kind: "Bluetooth (estéreo)", stateLabel: "Disponível",
  aliases: [], jarvis: false, fallback: false, ...over,
});

describe("aba Áudio", () => {
  it("monta os comandos no formato do núcleo", () => {
    expect(cmd.use(ep(), true)).toEqual({ type: "setDevice", flow: "render", target: "id:x", scope: "jarvisOnly", profile: "any" });
    expect(cmd.volume(null, 40.4)).toEqual({ type: "volume", app: null, change: { kind: "set", value: 40 }, manual: true });
    expect(cmd.volume("spotify", 140)).toEqual({ type: "volume", app: "spotify", change: { kind: "set", value: 100 }, manual: true });
    expect(cmd.mic(-5)).toEqual({ type: "micVolume", change: { kind: "set", value: 0 } });
    expect(cmd.connect(ep())).toEqual({ type: "connect", target: "id:x", profile: "any", thenUse: false });
  });

  it("apelidos sem vazios nem repetidos e preservando os de outros aparelhos", () => {
    expect(parseAliases(" JBL , caixa  da sala,, jbl ")).toEqual(["JBL", "caixa da sala"]);
    const all = [{ name: "fone", endpointId: "p2", flow: "render" as const }, { name: "velho", endpointId: "x", flow: "render" as const }];
    expect(setAliases(all, ep(), ["JBL"])).toEqual([all[0], { name: "JBL", endpointId: "x", flow: "render" }]);
  });

  it("alternativas mantêm a ordem", () => {
    expect(toggleFallback(["a", "b"], "c", true)).toEqual(["a", "b", "c"]);
    expect(toggleFallback(["a", "b", "c"], "b", false)).toEqual(["a", "c"]);
    expect(toggleFallback(["a"], "a", true)).toEqual(["a"]);
  });

  it("botões por estado do dispositivo", () => {
    expect(actionsFor(ep({ state: "unplugged" }))).toEqual(["connect"]);
    expect(actionsFor(ep())).toEqual(["use", "jarvis", "tone", "disconnect"]);
    expect(actionsFor(ep({ bus: "internal", defaultConsole: true, jarvis: true }))).toEqual(["tone"]);
    expect(actionsFor(ep({ bus: "usb", flow: "capture" }))).toEqual(["use", "jarvis"]);
    expect(actionsFor(ep({ bus: "internal", state: "unplugged" }))).toEqual([]);
  });

  it("patch parte da visão atual", () => {
    const v = { aliases: [], fallbackRender: ["a"], fallbackCapture: [], maxVolume: 80, reduceTo: 50, changeComms: true } as unknown as AudioView;
    expect(patchFrom(v, { maxVolume: 60 })).toEqual({ aliases: [], fallbackRender: ["a"], fallbackCapture: [], maxVolume: 60, reduceTo: 50, changeComms: true });
  });
});
