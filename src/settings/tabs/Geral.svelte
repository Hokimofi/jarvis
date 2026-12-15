<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type { Settings } from "../../lib/ipc";
  import { hotkeyFromEvent } from "../form";
  let { settings, onsave }: { settings: Settings; onsave: (s: Settings) => Promise<void> } = $props();
  let capturing = $state(false);
  let conflict = $state<string | null>(null);

  const refresh = () => invoke<string | null>("hotkey_status").then((m) => (conflict = m));
  onMount(refresh);

  async function onKey(e: KeyboardEvent) {
    if (!capturing) return;
    e.preventDefault();
    if (e.key === "Escape") { capturing = false; return; }
    const hk = hotkeyFromEvent(e);
    if (!hk) return;
    capturing = false;
    await onsave({ ...settings, hotkey: hk });
    refresh();
  }
</script>

<svelte:window onkeydown={onKey} />

<h1>Geral</h1>
<div class="row">
  <label for="hk">Atalho para chamar o JARVIS</label>
  <button id="hk" onclick={() => (capturing = true)} aria-pressed={capturing} aria-live="polite">
    {capturing ? "Pressione o novo atalho… (Esc cancela)" : settings.hotkey}
  </button>
</div>
{#if conflict}<p class="muted" role="alert">{conflict}</p>{/if}
<div class="row">
  <label for="auto">Iniciar com o Windows</label>
  <input id="auto" type="checkbox" checked={settings.autostart} onchange={(e) => onsave({ ...settings, autostart: e.currentTarget.checked })} />
</div>
<div class="row">
  <label for="dl">Barulhinho quando um download terminar</label>
  <input id="dl" type="checkbox" checked={settings.downloadSound} onchange={(e) => onsave({ ...settings, downloadSound: e.currentTarget.checked })} />
</div>
<div class="row">
  <label for="city">Cidade (para a previsão do tempo)</label>
  <input id="city" value={settings.city} maxlength="80" onchange={(e) => onsave({ ...settings, city: e.currentTarget.value })} />
</div>
<p class="muted">Segure o atalho para falar e solte para encerrar; um toque abre e outro fecha.</p>
