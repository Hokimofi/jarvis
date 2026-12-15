<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import type { Settings, Corner } from "../../lib/ipc";
  let { settings, onsave }: { settings: Settings; onsave: (s: Settings) => Promise<void> } = $props();
  let monitors = $state<string[]>([]);
  onMount(() => { invoke<string[]>("list_monitors").then((m) => (monitors = m)); });
  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => onsave({ ...settings, [k]: v });
  const CORNERS: [Corner, string][] = [["topCenter", "Superior no meio"], ["topLeft", "Superior esquerdo"], ["topRight", "Superior direito"], ["bottomLeft", "Inferior esquerdo"], ["bottomRight", "Inferior direito"]];
</script>

<h1>Aparência</h1>
<div class="row">
  <label for="corner">Posição</label>
  <select id="corner" value={settings.corner} onchange={(e) => set("corner", e.currentTarget.value as Corner)}>
    {#each CORNERS as [v, n]}<option value={v}>{n}</option>{/each}
  </select>
</div>
<div class="row">
  <label for="mon">Monitor</label>
  <select id="mon" value={settings.monitor ?? ""} onchange={(e) => set("monitor", e.currentTarget.value || null)}>
    <option value="">Principal</option>
    {#each monitors as m}<option value={m}>{m}</option>{/each}
  </select>
</div>
<div class="row">
  <label for="w">Largura ({settings.width} px)</label>
  <input id="w" type="range" min="150" max="480" step="2" value={settings.width} onchange={(e) => set("width", +e.currentTarget.value)} />
</div>
<div class="row">
  <label for="h">Altura ({settings.height} px)</label>
  <input id="h" type="range" min="48" max="160" step="2" value={settings.height} onchange={(e) => set("height", +e.currentTarget.value)} />
</div>
<div class="row">
  <label for="op">Opacidade ({Math.round(settings.opacity * 100)}%)</label>
  <input id="op" type="range" min="0.5" max="1" step="0.01" value={settings.opacity} onchange={(e) => set("opacity", +e.currentTarget.value)} />
</div>
<div class="row">
  <label for="ds">Some após ({settings.displaySeconds} s sem atividade)</label>
  <input id="ds" type="range" min="2" max="60" value={settings.displaySeconds} onchange={(e) => set("displaySeconds", +e.currentTarget.value)} />
</div>
<div class="row">
  <label for="da">Liberar memória após oculta ({settings.destroyAfterSeconds} s)</label>
  <input id="da" type="range" min="0" max="600" step="5" value={settings.destroyAfterSeconds} onchange={(e) => set("destroyAfterSeconds", +e.currentTarget.value)} />
</div>
<div class="row">
  <label for="mav">Mascote sempre visível</label>
  <input id="mav" type="checkbox" checked={settings.mascotAlwaysVisible} onchange={(e) => set("mascotAlwaysVisible", e.currentTarget.checked)} />
</div>
<div class="row">
  <label for="eyes">Olhos seguem o cursor</label>
  <input id="eyes" type="checkbox" checked={settings.eyesFollowCursor} onchange={(e) => set("eyesFollowCursor", e.currentTarget.checked)} />
</div>
<div class="row">
  <label for="eco">Modo econômico (menos quadros e resolução)</label>
  <input id="eco" type="checkbox" checked={settings.economyMode} onchange={(e) => set("economyMode", e.currentTarget.checked)} />
</div>
<p><button onclick={() => invoke("show_capsule")}>Testar cápsula</button></p>
