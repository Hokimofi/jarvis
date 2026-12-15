<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import type { Settings } from "../../lib/ipc";
  let { settings, onchange }: { settings: Settings; onchange: (s: Settings) => void } = $props();
  async function toggle(enabled: boolean) {
    await invoke("set_private_mode", { enabled });
    onchange({ ...settings, privateMode: enabled });
  }
</script>

<h1>Privacidade</h1>
<div class="row">
  <label for="pm">Modo privado (microfone totalmente desligado)</label>
  <input id="pm" type="checkbox" checked={settings.privateMode} onchange={(e) => toggle(e.currentTarget.checked)} />
</div>
<p class="muted">
  O microfone só é aberto enquanto a esfera está ouvindo. Com o Gemini configurado (Voz e IA), o que você fala
  nesse momento é enviado ao Google para a resposta; nada é gravado ou guardado no PC. A ativação por voz, se ligada,
  ouve só para reconhecer "Ei, JARVIS" aqui mesmo e não envia nada antes disso. Nenhuma captura de tela é feita.
  Para sair do modo privado: bandeja, esta tela ou dois toques no atalho.
</p>
