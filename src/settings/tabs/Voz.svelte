<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { VOICES, type LiveModel, type Settings, type VoiceStatus } from "../../lib/ipc";
  import { suggestThreshold } from "../voice";
  let { settings, onsave }: { settings: Settings; onsave: (s: Settings) => Promise<void> } = $props();

  let status = $state<VoiceStatus | null>(null);
  let keyInput = $state("");
  let models = $state<LiveModel[]>([]);
  let msg = $state("");
  let busy = $state("");

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => onsave({ ...settings, [k]: v });
  const refresh = async () => (status = await invoke<VoiceStatus>("voice_status"));
  const err = (e: unknown) => (msg = String(e));

  async function run(label: string, f: () => Promise<void>) {
    busy = label;
    msg = "";
    try { await f(); } catch (e) { err(e); } finally { busy = ""; }
  }

  const saveKey = () => run("key", async () => {
    await invoke<string>("voice_set_key", { key: keyInput });
    keyInput = "";
    await refresh();
    msg = "Chave guardada no Gerenciador de Credenciais do Windows.";
    await loadModels();
  });
  const deleteKey = () => run("key", async () => {
    await invoke("voice_delete_key");
    models = [];
    await refresh();
    msg = "Chave removida.";
  });
  async function loadModels() {
    models = await invoke<LiveModel[]>("voice_list_models");
    if (!models.length) msg = "Sua chave não tem nenhum modelo de voz ao vivo disponível agora.";
    else if (!settings.geminiModel || !models.some((m) => m.name === settings.geminiModel)) {
      await set("geminiModel", models[0].name);
    }
  }
  const testVoice = () => run("test", async () => {
    await invoke("voice_test");
    msg = "Ouça a cápsula.";
  });
  const download = () => run("download", async () => {
    await invoke("wake_download");
    await refresh();
    msg = "Modelo de ativação instalado e conferido.";
  });
  const calibrate = () => run("calibrate", async () => {
    msg = "Diga \"Ei, JARVIS\" duas ou três vezes, normalmente, nos próximos 6 segundos…";
    const peak = await invoke<number>("wake_calibrate", { seconds: 6 });
    const t = suggestThreshold(peak);
    if (t === null) {
      msg = `Não reconheci a frase (escore máximo ${peak.toFixed(2)}). Tente "Ei, JARVIS" mais perto do microfone.`;
      return;
    }
    await set("wakeThreshold", t);
    msg = `Reconheci (escore máximo ${peak.toFixed(2)}). Sensibilidade ajustada para ${t.toFixed(2)}.`;
  });

  onMount(() => {
    refresh().then(() => { if (status?.keyMasked) loadModels().catch(err); });
  });
</script>

<h1>Voz e IA</h1>

<h2>Gemini</h2>
<div class="row">
  <label for="key">Chave da API {status?.keyMasked ? `(salva: ${status.keyMasked})` : "(nenhuma)"}</label>
  <input id="key" type="password" autocomplete="off" spellcheck="false" placeholder="Cole a chave aqui" bind:value={keyInput} />
  <button disabled={!keyInput.trim() || busy === "key"} onclick={saveKey}>Salvar</button>
  {#if status?.keyMasked}<button disabled={busy === "key"} onclick={deleteKey}>Remover</button>{/if}
</div>
<p class="muted">
  Chave gratuita em aistudio.google.com/api-keys, sem ativar cobrança. Fica só no Gerenciador de Credenciais do
  Windows; não vai para arquivos, logs ou para esta tela. Se a cota gratuita acabar, o JARVIS avisa e para.
</p>
<div class="row">
  <label for="model">Modelo de voz ao vivo</label>
  <select id="model" value={settings.geminiModel ?? ""} disabled={!models.length}
    onchange={(e) => set("geminiModel", e.currentTarget.value || null)}>
    {#if !models.length}<option value="">{status?.keyMasked ? "—" : "Salve a chave primeiro"}</option>{/if}
    {#each models as m}<option value={m.name}>{m.displayName}{m.nativeAudio ? "" : " (voz sintetizada)"}</option>{/each}
  </select>
  <button disabled={!status?.keyMasked} onclick={() => run("models", loadModels)}>Atualizar lista</button>
</div>
<div class="row">
  <label for="voice">Voz do JARVIS</label>
  <select id="voice" value={settings.voiceName} onchange={(e) => set("voiceName", e.currentTarget.value)}>
    {#each VOICES as v}<option value={v}>{v}</option>{/each}
  </select>
  <button disabled={!settings.geminiModel || !status?.keyMasked || busy === "test"} onclick={testVoice}>Testar voz</button>
</div>
<div class="row">
  <label for="uname">Como o JARVIS te chama</label>
  <input id="uname" value={settings.userName} maxlength="40" onchange={(e) => set("userName", e.currentTarget.value)} />
</div>
<div class="row">
  <label for="cont">Conversa contínua (depois de responder, volta a ouvir até você ficar em silêncio)</label>
  <input id="cont" type="checkbox" checked={settings.continuous} onchange={(e) => set("continuous", e.currentTarget.checked)} />
</div>
<div class="row">
  <label for="tr">Mostrar o texto da conversa na cápsula</label>
  <input id="tr" type="checkbox" checked={settings.transcription} onchange={(e) => set("transcription", e.currentTarget.checked)} />
</div>

<h2>Ativação por voz ("Ei, JARVIS")</h2>
{#if status && !status.wakeInstalled}
  <p class="muted">{status.wakeLicense}</p>
  <p><button disabled={busy === "download"} onclick={download}>{busy === "download" ? "Baixando…" : "Baixar modelo de ativação"}</button></p>
{:else if status}
  <div class="row">
    <label for="wake">Ativar por voz (o reconhecimento da frase roda só neste PC; nada é enviado antes dela)</label>
    <input id="wake" type="checkbox" checked={settings.wakeEnabled} disabled={settings.privateMode}
      onchange={(e) => set("wakeEnabled", e.currentTarget.checked)} />
  </div>
  <div class="row">
    <label for="thr">Sensibilidade (menor = reconhece mais fácil, mais ativações por engano): {settings.wakeThreshold.toFixed(2)}</label>
    <input id="thr" type="range" min="0.05" max="0.95" step="0.01" value={settings.wakeThreshold}
      onchange={(e) => set("wakeThreshold", Number(e.currentTarget.value))} />
    <button disabled={busy === "calibrate" || settings.privateMode} onclick={calibrate}>Calibrar com a minha voz</button>
  </div>
  <p class="muted">
    Funciona melhor com "Ei, JARVIS". Com o modo privado ligado, o detector fica desligado. {status.wakeLicense}
  </p>
{/if}

<p id="voice-status" role="status" aria-live="polite">{msg}</p>

<style>
  h2 { font-size: 15px; font-weight: 600; color: #ffffff; margin: 22px 0 4px; }
  .row input:not([type]), .row input[type="password"] { flex: 1; max-width: 280px; }
</style>
