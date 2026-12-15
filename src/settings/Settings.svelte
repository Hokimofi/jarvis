<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import type { Settings } from "../lib/ipc";
  import { saveSettings } from "./form";
  import Geral from "./tabs/Geral.svelte";
  import Aparencia from "./tabs/Aparencia.svelte";
  import Privacidade from "./tabs/Privacidade.svelte";
  import Diagnostico from "./tabs/Diagnostico.svelte";
  import Audio from "./tabs/Audio.svelte";
  import Voz from "./tabs/Voz.svelte";
  import Ia from "./tabs/Ia.svelte";
  import Prompt from "./tabs/Prompt.svelte";
  import Projetos from "./tabs/Projetos.svelte";

  const TABS = [
    ["geral", "Geral"], ["aparencia", "Aparência"], ["audio", "Áudio"], ["voz", "Voz e IA"], ["ia", "IA e cotas"], ["prompt", "Modo Prompt"], ["projetos", "Projetos"], ["privacidade", "Privacidade"],
    ["permissoes", "Permissões"], ["diagnostico", "Diagnóstico"],
  ] as const;
  type Tab = (typeof TABS)[number][0];

  const fromHash = (): Tab => {
    const h = location.hash.slice(1);
    return (TABS.some(([id]) => id === h) ? h : "geral") as Tab;
  };
  let tab = $state<Tab>(fromHash());
  let settings = $state<Settings | null>(null);
  let error = $state<string | null>(null);

  async function save(next: Settings) {
    const r = await saveSettings(invoke as never, next);
    if (r.ok) { settings = r.settings; error = null; }
    else {
      error = r.error;
      // O núcleo pode ter revertido parte do pedido (atalho, início com o Windows): mostra o real.
      settings = await invoke<Settings>("get_settings");
    }
  }

  onMount(() => {
    invoke<Settings>("get_settings").then((s) => (settings = s));
    const onHash = () => (tab = fromHash());
    window.addEventListener("hashchange", onHash);
    // Mudanças feitas pela bandeja ou pelo atalho (ex.: modo privado) aparecem aqui na hora.
    const un = listen<Settings>("jarvis://settings", (e) => (settings = e.payload));
    return () => { window.removeEventListener("hashchange", onHash); un.then((f) => f()); };
  });
</script>

<div class="win">
  <nav aria-label="Seções">
    <div class="brand">JARVIS</div>
    {#each TABS as [id, name]}
      <button class:active={tab === id} aria-current={tab === id ? "page" : undefined} onclick={() => { tab = id; location.hash = id; }}>{name}</button>
    {/each}
  </nav>
  <main>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if !settings}
      <p class="muted">Carregando…</p>
    {:else if tab === "geral"}
      <Geral {settings} onsave={save} />
    {:else if tab === "aparencia"}
      <Aparencia {settings} onsave={save} />
    {:else if tab === "audio"}
      <Audio />
    {:else if tab === "voz"}
      <Voz {settings} onsave={save} />
    {:else if tab === "ia"}
      <Ia {settings} onsave={save} />
    {:else if tab === "prompt"}
      <Prompt />
    {:else if tab === "projetos"}
      <Projetos />
    {:else if tab === "privacidade"}
      <Privacidade {settings} onchange={(s) => (settings = s)} />
    {:else if tab === "permissoes"}
      <h1>Permissões</h1>
      <p class="muted">O que o JARVIS acessa hoje: microfone (só ouvindo ou para "Ei, JARVIS"), saídas de áudio, a pasta
      Documentos\JARVIS (grava) e a de projetos (só lê). Ele não controla o Windows nem apaga arquivos.</p>
    {:else}
      <Diagnostico />
    {/if}
  </main>
</div>

<style>
  :global(*) { box-sizing: border-box; }
  :global(body) { font: 14px/1.45 "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif; }
  :global(h1) { font-size: 18px; font-weight: 600; margin: 0 0 16px; color: #ffffff; }
  :global(.muted) { color: #eeeeee; opacity: 0.6; }
  :global(.row) { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding: 10px 0; border-bottom: 1px solid #242424; }
  :global(.row label) { flex: 1; }
  :global(input, select, button) { font: inherit; color: #eeeeee; background: #242424; border: 1px solid #242424; border-radius: 8px; padding: 6px 10px; }
  :global(input[type="checkbox"]) { width: 18px; height: 18px; accent-color: #eeeeee; }
  :global(input[type="range"]) { accent-color: #eeeeee; padding: 0; }
  :global(button) { cursor: pointer; }
  :global(button:hover) { border-color: #eeeeee; }
  :global(:focus-visible) { outline: 2px solid #ffffff; outline-offset: 2px; }
  .win { display: flex; height: 100vh; }
  nav { width: 180px; background: #080808; padding: 20px 10px; display: flex; flex-direction: column; gap: 2px; }
  .brand { font-weight: 600; letter-spacing: 0.18em; color: #ffffff; padding: 0 10px 18px; }
  nav button { text-align: left; background: transparent; border-color: transparent; }
  nav button.active { background: #141414; border-color: #242424; color: #ffffff; }
  main { flex: 1; padding: 24px 28px; overflow: auto; }
  .error { background: #242424; border: 1px solid #eeeeee; border-radius: 8px; padding: 8px 12px; }
</style>
