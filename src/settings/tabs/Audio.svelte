<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import {
    actionsFor, cmd, EV_AUDIO, parseAliases, patchFrom, pct, setAliases, toggleFallback,
    type AudioCommand, type AudioView, type EndpointView, type Flow, type Outcome, type PrefsPatch,
  } from "../../lib/audio";

  let view = $state<AudioView | null>(null);
  let text = $state("");
  let busy = $state<string | null>(null);
  let outcome = $state<Outcome | null>(null);
  let showEmpty = $state(false);
  // Conector P2/HDMI vazio não é aparelho: fica escondido até pedir.
  const emptyJack = (e: EndpointView) => e.state === "unplugged" && !e.bus.startsWith("bluetooth");
  const visible = (list: EndpointView[]) => list.filter((e) => showEmpty || !emptyJack(e));
  const hidden = $derived(view ? [...view.outputs, ...view.inputs].filter(emptyJack).length : 0);

  async function load() {
    view = await invoke<AudioView>("audio_inventory");
  }

  async function run(c: AudioCommand, label: string) {
    busy = label;
    try {
      outcome = await invoke<Outcome>("audio_run", { command: c });
    } catch (e) {
      outcome = { ok: false, message: String(e), choices: [] };
    } finally {
      busy = null;
      await load();
    }
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    const t = text.trim();
    if (!t || busy) return;
    busy = "Executando…";
    try {
      outcome = await invoke<Outcome>("audio_command", { text: t });
      if (outcome.ok) text = "";
    } catch (err) {
      outcome = { ok: false, message: String(err), choices: [] };
    } finally {
      busy = null;
      await load();
    }
  }

  async function savePrefs(over: Partial<PrefsPatch>) {
    if (!view) return;
    await invoke("audio_set_prefs", { patch: patchFrom(view, over) });
    await load();
  }

  const fallbackKey = (f: Flow) => (f === "render" ? "fallbackRender" : "fallbackCapture");

  function setFallback(e: EndpointView, on: boolean) {
    if (!view) return;
    const key = fallbackKey(e.flow);
    savePrefs({ [key]: toggleFallback(view[key], e.id, on) });
  }

  function setAlias(e: EndpointView, value: string) {
    if (!view) return;
    savePrefs({ aliases: setAliases(view.aliases, e, parseAliases(value)) });
  }

  const LABEL = { use: "Usar no Windows", connect: "Conectar", disconnect: "Desconectar", jarvis: "", tone: "Testar som" } as const;
  function act(e: EndpointView, a: keyof typeof LABEL) {
    const name = e.device || e.name;
    if (a === "use") run(cmd.use(e), `Trocando para ${name}…`);
    else if (a === "connect") run(cmd.connect(e), `Conectando ${name} (até 15 s)…`);
    else if (a === "disconnect") run(cmd.disconnect(e), `Desconectando ${name}…`);
    else if (a === "jarvis") run(cmd.use(e, true), `Ajustando ${name}…`);
    else run(cmd.tone(e), `Tocando em ${name}…`);
  }

  onMount(() => {
    load();
    let t: ReturnType<typeof setTimeout> | undefined;
    // Dispositivo conectado/desconectado lá fora: atualiza a lista sozinha.
    const un = listen(EV_AUDIO, () => { clearTimeout(t); t = setTimeout(load, 250); });
    return () => { clearTimeout(t); un.then((f) => f()); };
  });
</script>

{#snippet device(e: EndpointView)}
  <li class="dev" class:off={e.state !== "active"}>
    <div class="head">
      <div>
        <div class="name">{e.device || e.name}</div>
        <div class="muted small">{e.kind} · {e.stateLabel}{e.device && e.device !== e.name ? ` · ${e.name}` : ""}</div>
      </div>
      <div class="badges">
        {#if e.defaultConsole}<span class="badge">Padrão do Windows</span>{/if}
        {#if e.defaultComms && !e.defaultConsole}<span class="badge">Comunicação</span>{/if}
        {#if e.jarvis}<span class="badge strong">{e.flow === "render" ? "Voz do JARVIS" : "Ouvido do JARVIS"}</span>{/if}
      </div>
    </div>
    <div class="actions">
      {#each actionsFor(e) as a}
        <button disabled={!!busy} onclick={() => act(e, a)}>
          {a === "jarvis" ? (e.flow === "render" ? "Só a voz do JARVIS" : "Só o JARVIS ouvir por aqui") : LABEL[a]}
        </button>
      {/each}
    </div>
    <div class="extra">
      <label>Apelidos
        <input value={e.aliases.join(", ")} placeholder="ex.: JBL, caixa da sala" aria-label={`Apelidos de ${e.device || e.name}`}
          onchange={(ev) => setAlias(e, ev.currentTarget.value)} />
      </label>
      <label class="check">
        <input type="checkbox" checked={e.fallback} onchange={(ev) => setFallback(e, ev.currentTarget.checked)} />
        Alternativa se o atual desconectar
      </label>
    </div>
  </li>
{/snippet}

<h1>Áudio</h1>

<form class="cmd" onsubmit={submit}>
  <input bind:value={text} aria-label="Comando de áudio" placeholder={'Ex.: "volume 40%", "usa a caixa", "volta pro fone", "silencia o Spotify"'} />
  <button type="submit" disabled={!!busy || !text.trim()}>Executar</button>
</form>
{#if busy}
  <p class="status" id="audio-status" role="status">{busy}</p>
{:else if outcome}
  <p class="status" id="audio-status" class:fail={!outcome.ok} role="status">{outcome.message}</p>
  {#if outcome.choices.length}
    <div class="actions">
      {#each outcome.choices as c}
        <button onclick={() => run(c.command, "Executando…")}>{c.label}</button>
      {/each}
    </div>
  {/if}
{/if}

{#if !view}
  <p class="muted">Lendo os dispositivos…</p>
{:else if view.error}
  <p class="error" role="alert">Não consegui ler o áudio do Windows: {view.error}</p>
{:else}
  <h2>Volume</h2>
  <div class="row">
    <label for="vol">Volume geral {view.volume == null ? "" : `(${pct(view.volume)}%)`}</label>
    <input id="vol" type="range" min="0" max="100" value={pct(view.volume)} disabled={view.volume == null || !!busy}
      onchange={(e) => run(cmd.volume(null, +e.currentTarget.value), "Ajustando volume…")} />
    <button disabled={!!busy} aria-pressed={view.muted} onclick={() => view && run(cmd.mute(null, !view.muted), "…")}>
      {view.muted ? "Tirar do mudo" : "Mudo"}
    </button>
  </div>
  <div class="row">
    <label for="mic">Volume do microfone {view.micVolume == null ? "" : `(${pct(view.micVolume)}%)`}</label>
    <input id="mic" type="range" min="0" max="100" value={pct(view.micVolume)} disabled={view.micVolume == null || !!busy}
      onchange={(e) => run(cmd.mic(+e.currentTarget.value), "Ajustando microfone…")} />
  </div>
  {#if view.echoWarning}
    <p class="muted">Saída em caixa de som com o microfone aberto: pode haver eco. Com fone, ou com o viva-voz do próprio aparelho, isso não acontece.</p>
  {/if}
  <div class="actions">
    <button disabled={!view.canRestore || !!busy} onclick={() => run(cmd.restore(), "Voltando…")}>Voltar aos dispositivos anteriores</button>
    <button disabled={!view.canRestoreVolume || !!busy} onclick={() => run(cmd.restoreVolumes(), "Restaurando…")}>Restaurar volume</button>
    <button disabled={!!busy} onclick={() => run(cmd.pair(), "Abrindo…")}>Parear dispositivo novo</button>
  </div>

  <h2>Saídas</h2>
  {#if view.outputs.some((e) => e.jarvis)}
    <button class="link" disabled={!!busy} onclick={() => run(cmd.follow("render"), "…")}>Voz do JARVIS: seguir o padrão do Windows</button>
  {/if}
  <ul>{#each visible(view.outputs) as e (e.id)}{@render device(e)}{/each}</ul>

  <h2>Entradas</h2>
  {#if view.inputs.some((e) => e.jarvis)}
    <button class="link" disabled={!!busy} onclick={() => run(cmd.follow("capture"), "…")}>Ouvido do JARVIS: seguir o padrão do Windows</button>
  {/if}
  <ul>{#each visible(view.inputs) as e (e.id)}{@render device(e)}{/each}</ul>
  {#if hidden > 0}
    <button class="link" onclick={() => (showEmpty = !showEmpty)}>
      {showEmpty ? "Esconder conectores sem nada plugado" : `Mostrar conectores sem nada plugado (${hidden})`}
    </button>
  {/if}

  <h2>Aplicativos com som</h2>
  {#if view.sessions.length === 0}
    <p class="muted">Nenhum aplicativo com som aberto agora.</p>
  {/if}
  {#each view.sessions as s (s.process)}
    <div class="row">
      <label for={`app-${s.process}`}>{s.display} ({pct(s.volume)}%)</label>
      <input id={`app-${s.process}`} type="range" min="0" max="100" value={pct(s.volume)} disabled={!!busy}
        onchange={(e) => run(cmd.volume(s.process, +e.currentTarget.value), "Ajustando…")} />
      <button disabled={!!busy} aria-pressed={s.muted} onclick={() => run(cmd.mute(s.process, !s.muted), "…")}>
        {s.muted ? "Tirar do mudo" : "Mudo"}
      </button>
    </div>
  {/each}

  <h2>Preferências</h2>
  <div class="row">
    <label for="maxv">Volume máximo seguro para comandos ({view.maxVolume}%)</label>
    <input id="maxv" type="range" min="10" max="100" value={view.maxVolume} onchange={(e) => savePrefs({ maxVolume: +e.currentTarget.value })} />
  </div>
  <div class="row">
    <label for="red">"Diminui o volume de tudo" leva a ({view.reduceTo}% do atual)</label>
    <input id="red" type="range" min="5" max="95" value={view.reduceTo} onchange={(e) => savePrefs({ reduceTo: +e.currentTarget.value })} />
  </div>
  <div class="row">
    <label for="comms">Ao trocar no Windows, trocar também o dispositivo de comunicação (chamadas)</label>
    <input id="comms" type="checkbox" checked={view.changeComms} onchange={(e) => savePrefs({ changeComms: e.currentTarget.checked })} />
  </div>
  <p class="muted small">
    A troca do dispositivo padrão do Windows usa uma interface interna do sistema (não documentada pela Microsoft);
    o JARVIS sempre confere o resultado antes de confirmar. Aparelhos Bluetooth novos são pareados pelas configurações do Windows.
  </p>
{/if}

<style>
  h2 { font-size: 14px; font-weight: 600; color: #ffffff; margin: 22px 0 6px; }
  .small { font-size: 12px; }
  .cmd { display: flex; gap: 8px; }
  .cmd input { flex: 1; }
  .status { background: #141414; border: 1px solid #242424; border-radius: 8px; padding: 8px 12px; margin: 10px 0; }
  .status.fail { border-color: #eeeeee; }
  .error { background: #242424; border: 1px solid #eeeeee; border-radius: 8px; padding: 8px 12px; }
  ul { list-style: none; padding: 0; margin: 0; display: flex; flex-direction: column; gap: 8px; }
  .dev { background: #141414; border: 1px solid #242424; border-radius: 10px; padding: 10px 12px; }
  .dev.off .name { opacity: 0.7; }
  .head { display: flex; justify-content: space-between; gap: 12px; }
  .name { color: #ffffff; font-weight: 600; }
  .badges { display: flex; gap: 6px; flex-wrap: wrap; justify-content: flex-end; align-items: flex-start; }
  .badge { font-size: 11px; border: 1px solid #242424; border-radius: 999px; padding: 2px 8px; white-space: nowrap; }
  .badge.strong { border-color: #eeeeee; color: #ffffff; }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 8px; }
  .extra { display: flex; gap: 16px; align-items: center; flex-wrap: wrap; margin-top: 8px; font-size: 12px; }
  .extra input:not([type="checkbox"]) { margin-left: 6px; width: 200px; }
  .check { display: flex; gap: 6px; align-items: center; }
  .link { background: transparent; border-color: transparent; text-decoration: underline; padding-left: 0; margin-bottom: 6px; }
  button:disabled { opacity: 0.45; cursor: default; }
</style>
