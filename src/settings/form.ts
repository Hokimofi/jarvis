import type { Settings } from "../lib/ipc";

type Invoke = (cmd: string, args: { settings: Settings }) => Promise<Settings>;
export type SaveResult = { ok: true; settings: Settings } | { ok: false; error: string };

/** Envia ao núcleo e devolve as configurações como ele as validou. */
export async function saveSettings(invoke: Invoke, draft: Settings): Promise<SaveResult> {
  try {
    return { ok: true, settings: await invoke("save_settings", { settings: draft }) };
  } catch (e) {
    return { ok: false, error: String(e) };
  }
}

interface KeyLike { code: string; key?: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean }

/** Converte `e.key` no equivalente de `e.code` quando a entrada não traz scan code. */
function codeFromKey(key: string | undefined): string {
  if (!key) return "";
  if (/^[a-z]$/i.test(key)) return `Key${key.toUpperCase()}`;
  if (/^[0-9]$/.test(key)) return `Digit${key}`;
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(key)) return key;
  if (key === " ") return "Space";
  if (key === "Enter") return "Enter";
  return "";
}

/** Converte uma tecla pressionada no formato de atalho aceito pelo núcleo. */
export function hotkeyFromEvent(e: KeyLike): string | null {
  const code = e.code || codeFromKey(e.key);
  let key: string | null = null;
  if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
  else if (/^Digit[0-9]$/.test(code)) key = code.slice(5);
  else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) key = code;
  else if (["Space", "Enter", "Backquote", "Minus", "Equal", "Comma", "Period", "Slash"].includes(code)) key = code;
  if (!key) return null;
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean) as string[];
  if (mods.length === 0 && !/^F\d+$/.test(key)) return null;
  return [...mods, key].join("+");
}
