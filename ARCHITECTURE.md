# Arquitetura

## Visão geral

Tauri 2. Um único processo Rust residente (`jarvis.exe`) sem nenhuma janela web em repouso.
Janelas WebView2 só existem sob demanda:

| Janela | Arquivo | Criada | Destruída |
|---|---|---|---|
| `capsule` | `index.html` → `src/capsule` | ao ativar | `destroyAfterSeconds` depois de oculta (padrão 60 s) |
| `settings` | `settings.html` → `src/settings` | ao abrir pela bandeja | ao fechar |

## Núcleo (`src-tauri/src`)

| Módulo | Responsabilidade |
|---|---|
| `lib.rs` | `AppState`, comandos IPC, inicialização, plugins, impedir saída ao fechar janelas |
| `settings.rs` | `Settings` com faixas válidas, padrões, leitura tolerante (BOM, corrompido → backup) e gravação atômica em `%APPDATA%\JARVIS\settings.json` |
| `placement.rs` | posição da cápsula por monitor/canto/DPI, monitor ausente → principal |
| `capsule.rs` | estados, ciclo de vida da janela (sem foco: `focusable(false)`), timers com geração, cursor a 30 Hz via `GetCursorPos`, microfone só em `ouvindo` |
| `mic_level.rs` | `cpal` no microfone padrão, RMS → nível 0..1 (−60..0 dBFS) a ≤ 30 Hz, nada gravado |
| `hotkey.rs` | atalho global: toque alterna, segurar ≥ 400 ms = push-to-talk |
| `tray.rs` | ícone e menu da bandeja |
| `diagnostics.rs` | memória privada e CPU do JARVIS + descendentes (WebView2) |
| `debug.rs` | log opcional (`JARVIS_DEBUG=1`) |
| `audio/model.rs` | endpoint (ID persistente MMDevice, fluxo, estado, barramento pelo enumerador: BTHENUM estéreo, BTHHFENUM viva-voz, USB, HDAUDIO, virtual; forma: fone, caixa, HDMI…), rótulos pt-BR, risco de eco |
| `audio/prefs.rs` | `%APPDATA%\JARVIS\audio.json`: apelidos, rota só-JARVIS, pilha de padrões anteriores, alternativas autorizadas, volume máximo seguro, registro de volumes |
| `audio/command.rs` | comandos locais pt-BR → `AudioCommand` (sem rede, sem IA; a voz da Fase 3 usa o mesmo caminho) |
| `audio/resolve.rs` | nome falado/apelido/categoria → endpoint; duplicados → escolha; estéreo e viva-voz do mesmo aparelho contam como um |
| `audio/executor.rs` | executa sobre o trait `AudioBackend`; toda troca confirmada por releitura; testado com backend falso |
| `audio/journal.rs`, `fallback.rs` | restauração de volume sem sobrescrever mudança manual; alternativa autorizada quando o dispositivo cai |
| `audio/win.rs` | backend Windows: MMDevice, `IAudioEndpointVolume`, sessões por app (`IAudioSessionManager2`), Bluetooth por `IKsControl` + `KSPROPSETID_BtAudio` |
| `audio/policy_config.rs` | **adaptador não documentado** `IPolicyConfig` (só `SetDefaultEndpoint`), isolado |
| `audio/watch.rs`, `service.rs` | `IMMNotificationClient` numa thread ligada no primeiro uso; fallback, notificações, comandos Tauri |
| `audio/tone.rs` | som de teste (dois toques) num endpoint específico via cpal |
| `voice/secret.rs` | chave do Gemini no Gerenciador de Credenciais (`JARVIS/gemini`) |
| `voice/live_proto.rs` | mensagens do Gemini Live (setup, áudio, ferramenta, eventos do servidor), sem rede, testado com fixtures |
| `voice/gemini.rs` | `models.list` (REST, ureq) e sessão Live (WebSocket tokio-tungstenite + rustls); chave só no cabeçalho |
| `voice/resample.rs`, `player.rs` | reamostragem em streaming; reprodução com fila limitada, corte imediato e nível de saída |
| `voice/wake.rs` | "Ei, JARVIS" local (openWakeWord via tract), download voluntário com SHA-256 fixo, limiar e anti-repetição |
| `voice/session.rs` | microfone → Live → voz; estados reais; ferramenta `comando_audio` → executor da Fase 2; meio-duplex com caixa de som; detector entre conversas |
| `voice/commands.rs` | comandos da aba Voz e IA |
| `voice/turn.rs`, `quota.rs`, `route.rs`, `router.rs`, `net.rs` | tempos do turno; disjuntor de cota; escolha Gemini/local/comandos |
| `local/*` | modo offline: processos sob demanda (Job Object), manifesto e instalador, whisper, Qwen, Piper, conversa local |
| `memory/folder.rs` | pasta `Documentos\JARVIS`: preferências, referências, ideias, prompts; nunca sobrescreve |
| `prompt/*` | Modo Prompt: parser pt-BR, rascunho com desfazer, template determinístico, área de transferência |
| `projects.rs`, `pc.rs`, `assist.rs` | projetos reais (git/PROGRESS, só leitura) e estado do PC; atendem voz local e Gemini |
| `checkup.rs`, `weather.rs` | autodiagnóstico/passo a passo; previsão pelo Open-Meteo (só a cidade sai do PC) |
| `modes.rs`, `downloads.rs` | rotinas declarativas (só ferramentas existentes); downloads sem apagar nem mover |
| `screen.rs` | foto da tela/janela só a pedido (GDI → JPEG), analisada por `gemini::analyze_image` |
| `reminders.rs`, `daemons.rs` | lembretes (relógio local, persistentes), som de download e avisos de uso do Claude numa thread só |
| `media.rs`, `cliphistory.rs`, `claude_usage.rs` | teclas de mídia; histórico do Win+V; uso do Claude via barra de status |

## Interface (`src`)

- `lib/ipc.ts`: contrato com o núcleo. `lib/stateMachine.ts`, `lib/motion.ts`: lógica pura testada.
- `capsule/sphere.ts` + `sphereShader.ts`: Three.js, uma esfera com shader próprio (mascote fosco ↔
  vidro com fresnel, reflexos por ruído simplex, cáustica e especular), olhos como discos, 30 FPS
  (20 no econômico), parada quando oculta, perda de contexto → SVG.
- `capsule/StaticSphere.svelte`: fallback SVG (redução de movimento ou sem WebGL).
- `settings/`: janela de Configurações e abas (aba Áudio: caixa de comando, saídas/entradas, apps, preferências).
- `lib/audio.ts`: contrato da aba Áudio e lógica pura testada (comandos dos botões, apelidos, alternativas).

## Contrato IPC

Eventos núcleo → cápsula: `jarvis://state {state}`, `jarvis://cursor {x,y}` (px lógicos relativos
à origem da janela; a interface subtrai o centro real da esfera), `jarvis://mic-level {level}`, `jarvis://out-level {level}`,
`jarvis://mic-status {ok, reason?}`, `jarvis://settings Settings`, `jarvis://transcript {role, text}` (só com transcrição ligada).

Comandos: `get_settings`, `save_settings`, `set_private_mode`, `capsule_dismiss`, `capsule_state`,
`show_capsule`, `list_monitors`, `hotkey_status`, `get_diagnostics`, `audio_inventory`, `audio_command {text}`,
`audio_run {command}`, `audio_set_prefs {patch}`, `voice_status`, `voice_set_key {key}`, `voice_delete_key`,
`voice_list_models`, `voice_test`, `wake_download`, `wake_calibrate {seconds}`. Evento `jarvis://audio-devices` avisa a aba Áudio de mudanças. `capsule_state` devolve
`{state, micReason}` para a página recém-criada recuperar o que perdeu.

Todas as transições de estado rodam na thread principal (atalho e timers despacham para ela);
`defer_main` adia criação de janela para fora de comandos síncronos.

## Estados da esfera

`oculto → mascote → ouvindo → pensando → falando → mascote → oculto`. Na Fase 1 só existem
`mascote` e `ouvindo` de fato; `pensando`/`falando` são usados a partir da Fase 3 (voz).
Escuta encerra por toque, soltura (push-to-talk), clique ou 20 s (segurança).
