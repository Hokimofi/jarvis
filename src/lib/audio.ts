// Contrato da aba Áudio com o núcleo Rust (src-tauri/src/audio). Formatos conferidos
// pelo teste `formato_json_do_contrato_com_a_interface` em command.rs.

export type Flow = "render" | "capture";

export interface EndpointView {
  id: string;
  name: string;
  device: string;
  flow: Flow;
  state: "active" | "disabled" | "notPresent" | "unplugged";
  bus: "bluetoothStereo" | "bluetoothHandsFree" | "bluetoothLe" | "usb" | "internal" | "virtual" | "unknown";
  form: string;
  container: string | null;
  defaultConsole: boolean;
  defaultComms: boolean;
  kind: string;
  stateLabel: string;
  aliases: string[];
  jarvis: boolean;
  fallback: boolean;
}

export interface AppSession { process: string; display: string; volume: number; muted: boolean }
export interface Alias { name: string; endpointId: string; flow: Flow }

export interface AudioView {
  outputs: EndpointView[];
  inputs: EndpointView[];
  sessions: AppSession[];
  volume: number | null;
  muted: boolean;
  micVolume: number | null;
  maxVolume: number;
  reduceTo: number;
  changeComms: boolean;
  aliases: Alias[];
  fallbackRender: string[];
  fallbackCapture: string[];
  canRestore: boolean;
  canRestoreVolume: boolean;
  echoWarning: boolean;
  error: string | null;
}

export type VolumeChange = { kind: "set" | "up" | "down"; value: number };
export type AudioCommand =
  | { type: "setDevice"; flow: Flow; target: string; scope: "global" | "jarvisOnly"; profile: "any" | "stereo" | "handsFree" }
  | { type: "followSystem"; flow: Flow }
  | { type: "connect"; target: string; profile: "any" | "stereo" | "handsFree"; thenUse: boolean }
  | { type: "disconnect"; target: string }
  | { type: "restore" }
  | { type: "volume"; app: string | null; change: VolumeChange; manual: boolean }
  | { type: "mute"; app: string | null; mute: boolean }
  | { type: "micVolume"; change: VolumeChange }
  | { type: "reduceAll" }
  | { type: "restoreVolumes" }
  | { type: "testTone"; target: string }
  | { type: "openPairing" };

export interface Outcome { ok: boolean; message: string; choices: { label: string; command: AudioCommand }[] }

export interface PrefsPatch {
  aliases: Alias[];
  fallbackRender: string[];
  fallbackCapture: string[];
  maxVolume: number;
  reduceTo: number;
  changeComms: boolean;
}

export const EV_AUDIO = "jarvis://audio-devices";

const byId = (id: string) => `id:${id}`;
const clampPct = (n: number) => Math.max(0, Math.min(100, Math.round(n)));

export const cmd = {
  use: (e: EndpointView, jarvisOnly = false): AudioCommand =>
    ({ type: "setDevice", flow: e.flow, target: byId(e.id), scope: jarvisOnly ? "jarvisOnly" : "global", profile: "any" }),
  follow: (flow: Flow): AudioCommand => ({ type: "followSystem", flow }),
  connect: (e: EndpointView): AudioCommand => ({ type: "connect", target: byId(e.id), profile: "any", thenUse: false }),
  disconnect: (e: EndpointView): AudioCommand => ({ type: "disconnect", target: byId(e.id) }),
  tone: (e: EndpointView): AudioCommand => ({ type: "testTone", target: byId(e.id) }),
  volume: (app: string | null, pct: number): AudioCommand =>
    ({ type: "volume", app, change: { kind: "set", value: clampPct(pct) }, manual: true }),
  mute: (app: string | null, mute: boolean): AudioCommand => ({ type: "mute", app, mute }),
  mic: (pct: number): AudioCommand => ({ type: "micVolume", change: { kind: "set", value: clampPct(pct) } }),
  restore: (): AudioCommand => ({ type: "restore" }),
  restoreVolumes: (): AudioCommand => ({ type: "restoreVolumes" }),
  pair: (): AudioCommand => ({ type: "openPairing" }),
};

export const pct = (v: number | null | undefined) => (v == null ? 0 : Math.round(v * 100));

/** "JBL, caixa da sala, jbl" → ["JBL", "caixa da sala"] (sem vazios nem repetidos). */
export function parseAliases(text: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of text.split(",")) {
    const name = raw.trim().replace(/\s+/g, " ");
    const k = name.toLocaleLowerCase("pt-BR");
    if (name && !seen.has(k)) {
      seen.add(k);
      out.push(name);
    }
  }
  return out;
}

/** Substitui os apelidos de um endpoint, preservando os dos demais (inclusive desconectados). */
export function setAliases(all: Alias[], e: EndpointView, names: string[]): Alias[] {
  return [...all.filter((a) => a.endpointId !== e.id), ...names.map((name) => ({ name, endpointId: e.id, flow: e.flow }))];
}

/** Liga/desliga a alternativa autorizada mantendo a ordem de preferência (novas vão para o fim). */
export function toggleFallback(list: string[], id: string, on: boolean): string[] {
  const rest = list.filter((x) => x !== id);
  return on ? [...rest, id] : rest;
}

/** Botões que fazem sentido para cada dispositivo. */
export function actionsFor(e: EndpointView): ("use" | "connect" | "disconnect" | "jarvis" | "tone")[] {
  const bt = e.bus.startsWith("bluetooth");
  const active = e.state === "active";
  const out: ("use" | "connect" | "disconnect" | "jarvis" | "tone")[] = [];
  if (!active && bt) out.push("connect");
  if (active && !e.defaultConsole) out.push("use");
  if (active && !e.jarvis) out.push("jarvis");
  if (active && e.flow === "render") out.push("tone");
  if (active && bt) out.push("disconnect");
  return out;
}

export function patchFrom(v: AudioView, over: Partial<PrefsPatch> = {}): PrefsPatch {
  return {
    aliases: v.aliases,
    fallbackRender: v.fallbackRender,
    fallbackCapture: v.fallbackCapture,
    maxVolume: v.maxVolume,
    reduceTo: v.reduceTo,
    changeComms: v.changeComms,
    ...over,
  };
}
