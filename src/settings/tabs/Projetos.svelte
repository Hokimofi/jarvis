<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  interface Status { branch: string | null; changes: number; commits: string[]; notes: string | null }
  let projects = $state<string[]>([]);
  let chosen = $state<{ name: string; status: Status } | null>(null);
  let msg = $state("");

  const fail = (e: unknown) => (msg = String(e));
  const view = (name: string) => { msg = ""; invoke<{ name: string; status: Status }>("project_status", { name }).then((v) => (chosen = v), fail); };
  const open = (name: string) => invoke("project_open", { name }).catch(fail);

  onMount(() => { invoke<string[]>("project_list").then((p) => (projects = p), fail); });
</script>

<h1>Projetos</h1>
<p class="muted">Só leitura. Por voz: "quais projetos eu tenho?", "abre o projeto…", "onde parei no…?".</p>
<p role="status">{msg}</p>
{#each projects as p}
  <div class="row">
    <span>{p}</span>
    <button aria-label={`Onde parei em ${p}`} onclick={() => view(p)}>Onde parei</button>
    <button aria-label={`Abrir a pasta de ${p}`} onclick={() => open(p)}>Abrir pasta</button>
  </div>
  {#if chosen?.name === p}
    <div class="detail">
      {#if chosen.status.branch}
        <p>Branch {chosen.status.branch} · {chosen.status.changes} arquivo(s) sem commit</p>
        <ul>{#each chosen.status.commits as c}<li>{c}</li>{/each}</ul>
      {/if}
      {#if chosen.status.notes}<pre>{chosen.status.notes}</pre>{/if}
      {#if !chosen.status.branch && !chosen.status.notes}<p>Sem git nem anotações.</p>{/if}
    </div>
  {/if}
{/each}

<style>
  .row span { flex: 1; }
  .detail { background: #141414; border-radius: 8px; padding: 8px 12px; margin: 4px 0 10px; }
  pre { white-space: pre-wrap; opacity: 0.8; }
</style>
