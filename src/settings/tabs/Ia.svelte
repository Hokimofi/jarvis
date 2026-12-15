<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import type { Settings } from "../../lib/ipc";
  let { settings, onsave }: { settings: Settings; onsave: (s: Settings) => Promise<void> } = $props();

  interface AiStatus {
    online: boolean; geminiConfigured: boolean; breaker: "closed" | "open" | "halfOpen"; waitMinutes: number | null;
    sessions: number; tokens: number; localInstalled: boolean;
    components: { what: string; sizeMb: number; license: string; installed: boolean }[];
  }
  let status = $state<AiStatus | null>(null);
  let busy = $state("");
  let msg = $state("");
  let progress = $state<{ percent: number; what: string } | null>(null);

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => onsave({ ...settings, [k]: v });
  const refresh = async () => (status = await invoke<AiStatus>("ai_status"));
  const missingMb = $derived(status?.components.filter((c) => !c.installed).reduce((a, c) => a + c.sizeMb, 0) ?? 0);

  async function run(label: string, cmd: string, ok: string) {
    busy = label;
    msg = "";
    try { await invoke(cmd); msg = ok; } catch (e) { msg = String(e); } finally { busy = ""; progress = null; await refresh(); }
  }

  let claude = $state("");
  const prepareClaude = () =>
    invoke("claude_usage_prepare").then(() => (msg = "Copiado."), (e) => (msg = String(e)));

  onMount(() => {
    refresh();
    invoke<string>("claude_usage_status").then((s) => (claude = s));
    const un = listen<{ percent: number; what: string }>("jarvis://local-install", (e) => (progress = e.payload));
    return () => { un.then((f) => f()); };
  });
</script>

<h1>IA e cotas</h1>
<div class="row">
  <label for="pref">Quem responde</label>
  <select id="pref" value={settings.aiPreference} onchange={(e) => set("aiPreference", e.currentTarget.value as Settings["aiPreference"])}>
    <option value="auto">Automático (Gemini; local se faltar cota ou internet)</option>
    <option value="gemini">Só Gemini</option>
    <option value="local">Só local (nada sai do PC)</option>
    <option value="commandsOnly">Só comandos de áudio</option>
  </select>
</div>
<div class="row">
  <label for="auto">Trocar sozinho para o modo local quando o Gemini não puder responder</label>
  <input id="auto" type="checkbox" checked={settings.autoSwitch} onchange={(e) => set("autoSwitch", e.currentTarget.checked)} />
</div>

{#if status}
  <h2>Gemini</h2>
  <p>
    {status.online ? "Com internet" : "Sem internet"} · {status.geminiConfigured ? "chave configurada" : "sem chave"} ·
    {status.breaker === "open" ? `cota pausada por ${status.waitMinutes} min` : "liberado"}
  </p>
  <p class="muted">
    Uso desde que o JARVIS abriu (estimativa local; o Google não informa o saldo): {status.sessions} conversa(s),
    {status.tokens} tokens. Sem cobrança: no limite, as chamadas param.
  </p>

  <h2>Modo local (offline)</h2>
  <ul class="muted">
    {#each status.components as c}
      <li>{c.installed ? "✓" : "○"} {c.what} — {c.sizeMb} MB, {c.license}</li>
    {/each}
  </ul>
  <p>
    {#if !status.localInstalled}
      <button disabled={!!busy} onclick={() => run("install", "local_install", "Modo local instalado e conferido.")}>
        {busy === "install" ? "Baixando…" : `Instalar (${(missingMb / 1024).toFixed(1)} GB)`}
      </button>
    {:else}
      <button disabled={!!busy} onclick={() => run("test", "local_test_voice", "Voz local tocada.")}>Testar voz local</button>
    {/if}
  </p>
  {#if progress}<p role="status">{progress.percent}% — {progress.what}</p>{/if}
{/if}
<h2>Aviso de uso do Claude</h2>
<p class="muted">{claude}</p>
<p><button onclick={prepareClaude}>Copiar o pedido para ligar o monitor</button></p>
<p class="muted">Cole o texto copiado numa conversa do Claude Code. O JARVIS avisa em 70, 85, 90, 95 e 100%.
Só funciona quando o Claude Code informa o uso (confirmado no terminal; no aplicativo pode não atualizar).</p>
<p role="status" aria-live="polite">{msg}</p>

<style>
  h2 { font-size: 15px; font-weight: 600; color: #ffffff; margin: 22px 0 4px; }
  ul { list-style: none; padding: 0; }
</style>
