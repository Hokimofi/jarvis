<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { diffLines, type DiffLine } from "../../lib/diff";

  interface View { active: boolean; items: string[]; output: string | null; versions: string[]; dataDir: string }
  let view = $state<View | null>(null);
  let text = $state("");
  let edited = false;
  let add = $state("");
  let msg = $state("");
  let chosen = $state("");
  let diff = $state<DiffLine[] | null>(null);

  async function refresh() {
    view = await invoke<View>("prompt_view");
    if (view.output && !edited) text = view.output;
  }
  async function call(cmd: string, args: Record<string, unknown>, ok = "") {
    msg = "";
    try { const r = await invoke<string | null>(cmd, args); msg = typeof r === "string" ? r : ok; } catch (e) { msg = String(e); }
    await refresh();
  }
  const act = (action: string, t = "") => { if (action === "finalizar") edited = false; return call("prompt_action", { action, text: t }); };
  async function addItem() {
    if (!add.trim()) return;
    await act(view?.active ? "anotar" : "iniciar", add);
    add = "";
  }
  async function open(name: string) {
    chosen = name;
    diff = null;
    if (!name) return;
    text = await invoke<string>("prompt_read", { name });
    edited = true;
  }
  async function compare(name: string) {
    if (!name) { diff = null; return; }
    diff = diffLines(await invoke<string>("prompt_read", { name }), text);
  }

  onMount(() => {
    refresh();
    const un = listen("jarvis://prompt", () => refresh());
    return () => { un.then((f) => f()); };
  });
</script>

<h1>Modo Prompt</h1>
<p class="muted">Por voz: "modo prompt", fale os pedidos, "finaliza", depois "copia", "salva" ou "abre no Claude".</p>

{#if view}
  <h2>Pedidos anotados {view.active ? "(anotando)" : ""}</h2>
  <ol>{#each view.items as it}<li>{it}</li>{/each}</ol>
  <div class="row">
    <input aria-label="Novo pedido" placeholder="Acrescentar um pedido" bind:value={add} onkeydown={(e) => e.key === "Enter" && addItem()} />
    <button onclick={addItem}>Acrescentar</button>
    <button disabled={!view.items.length} onclick={() => act("desfazer")}>Desfazer</button>
    <button disabled={!view.items.length} onclick={() => act("retirar_ultimo")}>Retirar último</button>
    <button disabled={!view.items.length} onclick={() => act("finalizar")}>Finalizar</button>
    <button disabled={!view.items.length} onclick={() => act("cancelar")}>Cancelar</button>
  </div>

  <h2>Prompt</h2>
  <textarea aria-label="Texto do prompt" rows="16" bind:value={text} oninput={() => { edited = true; invoke("prompt_set_output", { text }); }}></textarea>
  <div class="row">
    <button disabled={!text.trim()} onclick={() => call("prompt_copy_text", { text }, "Copiado.")}>Copiar</button>
    <button disabled={!text.trim()} onclick={() => call("prompt_save_text", { title: view?.items[0] ?? "prompt", text }, "Salvo na pasta Prompts.")}>Salvar versão</button>
    <button disabled={!view.output} onclick={() => act("abrir_claude")}>Abrir no Claude</button>
    <button onclick={() => call("prompt_open_folder", {})}>Abrir pasta</button>
  </div>

  <div class="row">
    <label for="ver">Versões salvas</label>
    <select id="ver" value={chosen} onchange={(e) => open(e.currentTarget.value)}>
      <option value="">—</option>
      {#each view.versions as v}<option value={v}>{v}</option>{/each}
    </select>
    <label for="cmp">Comparar com</label>
    <select id="cmp" onchange={(e) => compare(e.currentTarget.value)}>
      <option value="">—</option>
      {#each view.versions as v}<option value={v}>{v}</option>{/each}
    </select>
  </div>
  {#if diff}
    <pre aria-label="Comparação">{#each diff as l}<span class={l.kind}>{l.kind === "added" ? "+ " : l.kind === "removed" ? "− " : "  "}{l.text}{"\n"}</span>{/each}</pre>
  {/if}
  <p class="muted">Pasta: {view.dataDir} (Preferencias.txt, Referencias, Prompts, Ideias, Anotacoes).</p>
{/if}
<p id="prompt-status" role="status" aria-live="polite">{msg}</p>

<style>
  h2 { font-size: 15px; font-weight: 600; color: #ffffff; margin: 18px 0 6px; }
  textarea { width: 100%; background: #141414; color: #eeeeee; border: 1px solid #242424; border-radius: 8px; padding: 10px; font: 13px/1.5 Consolas, monospace; resize: vertical; }
  .row { justify-content: flex-start; flex-wrap: wrap; }
  .row input { flex: 1; min-width: 220px; }
  pre { background: #141414; border-radius: 8px; padding: 10px; overflow: auto; max-height: 320px; white-space: pre-wrap; }
  pre .same { opacity: 0.55; }
  pre .added { color: #ffffff; font-weight: 600; }
  pre .removed { text-decoration: line-through; opacity: 0.55; }
</style>
