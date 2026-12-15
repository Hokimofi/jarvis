<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type { Diagnostics } from "../../lib/ipc";
  let d = $state<Diagnostics | null>(null);
  let busy = $state(false);
  async function refresh() {
    busy = true;
    try { d = await invoke<Diagnostics>("get_diagnostics"); } finally { busy = false; }
  }
  onMount(refresh);

  interface CheckItem { name: string; ok: boolean; detail: string }
  let checks = $state<CheckItem[]>([]);
  const check = () => invoke<CheckItem[]>("checkup_run").then((c) => (checks = c));
  check();
</script>

<h1>Está tudo certo?</h1>
<ul class="checks">
  {#each checks as c}
    <li><strong>{c.ok ? "✓" : "○"} {c.name}</strong> <span class="muted">{c.detail}</span></li>
  {/each}
</ul>
<p><button onclick={check}>Verificar de novo</button></p>

<h1>Diagnóstico</h1>
<p><button onclick={refresh} disabled={busy}>{busy ? "Medindo…" : "Atualizar"}</button></p>
{#if d}
  <div class="row"><span>Memória total (JARVIS + WebView2)</span><strong>{d.totalPrivateMb.toFixed(1)} MB</strong></div>
  <div class="row"><span>CPU (média de 1 s)</span><strong>{d.cpuPercent.toFixed(2)}%</strong></div>
  <div class="row"><span>Cápsula carregada</span><strong>{d.capsuleAlive ? "Sim" : "Não"}</strong></div>
  <div class="row"><span>Microfone</span><strong>{d.mic}</strong></div>
  <div class="row"><span>Atalho</span><strong>{d.hotkey}</strong></div>
  <table>
    <thead><tr><th>Processo</th><th>PID</th><th>MB</th></tr></thead>
    <tbody>
      {#each d.processes as p}<tr><td>{p.name}</td><td>{p.pid}</td><td>{p.privateMb.toFixed(1)}</td></tr>{/each}
    </tbody>
  </table>
  <p class="muted">Inclui esta janela de Configurações, que é fechada e liberada ao sair.</p>
{/if}

<style>
  .checks { list-style: none; padding: 0; }
  .checks li { padding: 4px 0; border-bottom: 1px solid #242424; }
  table { width: 100%; border-collapse: collapse; margin-top: 16px; }
  th, td { text-align: left; padding: 6px 4px; border-bottom: 1px solid #242424; }
  th { opacity: 0.6; font-weight: 500; }
</style>
