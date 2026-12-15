// Contrato IPC compartilhado com o núcleo Rust (mesmos nomes em src-tauri).
export type SphereState = "oculto" | "mascote" | "ouvindo" | "pensando" | "falando";
export type Corner = "topCenter" | "topLeft" | "topRight" | "bottomLeft" | "bottomRight";

export interface Settings {
  version: number;
  hotkey: string;
  autostart: boolean;
  corner: Corner;
  monitor: string | null;
  width: number;
  height: number;
  opacity: number;
  displaySeconds: number;
  destroyAfterSeconds: number;
  mascotAlwaysVisible: boolean;
  eyesFollowCursor: boolean;
  economyMode: boolean;
  privateMode: boolean;
  wakeEnabled: boolean;
  wakeThreshold: number;
  geminiModel: string | null;
  voiceName: string;
  continuous: boolean;
  transcription: boolean;
  userName: string;
  aiPreference: "auto" | "gemini" | "local" | "commandsOnly";
  autoSwitch: boolean;
  dataDir: string | null;
  downloadSound: boolean;
  city: string;
  welcomed: boolean;
}

export interface VoiceStatus { keyMasked: string | null; wakeInstalled: boolean; wakeLicense: string; tokens: number }
export interface LiveModel { name: string; displayName: string; nativeAudio: boolean }

/** Vozes prontas do Gemini (documentação oficial); as masculinas primeiro. */
export const VOICES = [
  "Charon", "Orus", "Fenrir", "Iapetus", "Algieba", "Alnilam", "Rasalgethi", "Schedar", "Sadaltager", "Umbriel",
  "Enceladus", "Achird", "Zubenelgenubi", "Algenib", "Puck",
  "Kore", "Aoede", "Leda", "Zephyr", "Callirrhoe", "Autonoe", "Despina", "Erinome", "Laomedeia", "Achernar",
  "Gacrux", "Pulcherrima", "Vindemiatrix", "Sadachbia", "Sulafat",
] as const;

export interface ProcInfo { pid: number; name: string; privateMb: number }
export interface Diagnostics {
  processes: ProcInfo[];
  totalPrivateMb: number;
  cpuPercent: number;
  capsuleAlive: boolean;
  mic: string;
  hotkey: string;
}

export const EV = {
  state: "jarvis://state",
  cursor: "jarvis://cursor",
  micLevel: "jarvis://mic-level",
  outLevel: "jarvis://out-level",
  settings: "jarvis://settings",
  micStatus: "jarvis://mic-status",
  transcript: "jarvis://transcript",
} as const;

/** Trecho da transcrição (chega em pedaços; só com "Mostrar o texto da conversa" ligado). */
export interface TranscriptPayload { role: "voce" | "jarvis"; text: string }

/** Junta pedaços da mesma fala; troca de quem fala recomeça. Mantém só o fim visível. */
export function appendTranscript(prev: TranscriptPayload | null, next: TranscriptPayload, max = 90): TranscriptPayload {
  const text = prev && prev.role === next.role ? prev.text + next.text : next.text.trimStart();
  return { role: next.role, text: text.length > max ? "…" + text.slice(-max).trimStart() : text };
}

export interface StatePayload { state: SphereState }
/** Cursor relativo à origem da janela da cápsula, em pixels lógicos. */
export interface CursorPayload { x: number; y: number }
export interface CapsuleSnapshot { state: SphereState; micReason: string | null }
export interface LevelPayload { level: number }
export interface MicStatusPayload { ok: boolean; reason?: string }
