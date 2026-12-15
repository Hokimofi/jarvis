# Segurança e privacidade — Fases 1 e 2

- **Microfone**: aberto somente no estado `ouvindo`, para calcular o volume que anima a esfera.
  Nenhuma amostra é gravada, guardada ou enviada. Fecha ao encerrar, em 20 s no máximo, ao entrar no
  modo privado e ao sair. Verificado pelo registro de uso de microfone do Windows (`scripts/smoke.ps1`).
- **Modo privado**: impede qualquer abertura do microfone. Desligado só por ação física local: bandeja,
  Configurações ou dois toques no atalho (seção 20). Sair dele não abre o microfone sozinho.
- **Transições de estado** rodam todas na thread principal; se o estado mudar enquanto o microfone abre,
  ele é descartado na hora.
- **Tela**: nenhuma captura. Os olhos usam apenas a posição do cursor (`GetCursorPos`), só com a
  cápsula visível e a opção ligada.
- **Rede**: nenhuma comunicação externa na Fase 1. CSP restrita (`default-src 'self'`).
- **Privilégios**: sem administrador. Configurações em `%APPDATA%\JARVIS`.
- **IPC**: permissões mínimas (`core:event:default`) só para as janelas `capsule` e `settings`.
  O modo privado não pode ser alterado por `save_settings`, só pelo comando próprio.
- **Configurações**: validadas e limitadas a faixas seguras; campos inválidos voltam ao padrão um a um
  (um campo ruim não desliga o modo privado), cópia em `settings.corrompido.json` e notificação.
- **Log de depuração**: desligado por padrão; registra apenas eventos (sem áudio, sem conteúdo).

## Fase 2 — áudio

- **Sem utilitários de terceiros**: só APIs do Windows (Core Audio, Kernel Streaming) pela crate `windows`.
- **Interface não documentada**: a troca do padrão do sistema usa `IPolicyConfig`, isolada em
  `audio/policy_config.rs`; só `SetDefaultEndpoint` é chamada e o resultado é sempre relido antes de
  anunciar sucesso. Falha → mensagem de falha, padrões intactos.
- **Bluetooth**: apenas reconecta/desconecta aparelhos já pareados (`KSPROPSETID_BtAudio`). Pareamento
  novo abre as configurações do Windows; o JARVIS não pareia sozinho.
- **Microfone**: a escolha de entrada do JARVIS não muda a regra — abre só ao ouvir e nunca no modo
  privado; se o dispositivo cai, reabre na alternativa autorizada (no máximo 2 vezes por escuta).
- **Volume**: comandos falados/escritos respeitam o volume máximo seguro (80% por padrão); o controle
  deslizante manual não tem teto. Restaurar volume não sobrescreve mudança manual feita depois.
- **Nada sai do PC**: comandos interpretados localmente; nenhum áudio gravado. `audio.json` guarda só
  IDs de dispositivo, apelidos e preferências; inválido → padrões + `audio.corrompido.json` + aviso.

## Fase 3 — voz e ativação

- Chave do Gemini só no Gerenciador de Credenciais do Windows (protegido por DPAPI do usuário); a interface envia
  a chave uma vez e só recebe de volta `••••` + 4 últimos caracteres. A chave vai no cabeçalho `x-goog-api-key`,
  nunca na URL, em log ou em mensagem de erro.
- Áudio só sai do PC durante a conversa (esfera ouvindo); o detector de "Ei, JARVIS" roda local, em memória
  (fila de ~2 s), e não envia nada. Modo privado desliga sessão e detector.
- Ferramentas da IA: só `comando_audio`, que passa pelo mesmo analisador e executor da Fase 2; o resultado
  devolvido ao modelo é o resultado real. Nenhuma ação fora dessa lista.
- Cota: sem cobrança; 429/RESOURCE_EXHAUSTED encerra a sessão e avisa, sem novas tentativas automáticas.
- Modelos de ativação baixados de URL fixa (openWakeWord v0.5.1) e conferidos por tamanho e SHA-256 antes de gravar.

## Fase 4 — modo local e cotas

- Programas locais só em 127.0.0.1, em Job Object (morrem com o JARVIS) e fechados após ociosidade.
- Downloads apenas quando o usuário clica em instalar, de URLs fixas, conferidos por SHA-256.
- Contexto da conversa fica só em memória (10 turnos, 10 min) e vai ao Gemini apenas na conversa seguinte com ele.
- `--features teste-wav` troca o microfone local por um arquivo; só para o smoke, nunca no build normal.

## Fase 5 — Modo Prompt e memória

- Grava só dentro da pasta de dados (nomes higienizados, reservados do Windows recusados, junções para fora
  recusadas); arquivos novos com `create_new`; `Preferencias.txt` só recebe acréscimos.
- "Abrir no Claude" copia e abre o navegador; nada é enviado sozinho. Busca devolve ao Gemini só nomes de arquivo.

## Fase 6 — projetos e monitor

- Só leitura. `git` roda com `--no-optional-locks`, sem hooks nem fsmonitor do repositório. Nomes de projeto só
  os que existem na pasta. Ao Gemini vai o resumo pedido (nomes, último commit, contagem), nunca arquivos.

## Fase 7 — tela, área de transferência e integrações

- A tela só é fotografada quando pedida, com aviso; não vai para disco; janelas com senhas/banco no título são
  recusadas. O texto na imagem é tratado como informação, nunca como ordem.
- Histórico do Win+V: lido só a pedido; o conteúdo não vai ao Gemini (ele recebe apenas "está pronto para colar").
- Uso do Claude: só o script do próprio JARVIS; as configurações do Claude são alteradas apenas por você.

## Fase 8 — endurecimento final

- Reconhecimento de fala local sem servidor nem porta: `whisper-cli` por uso, áudio pela entrada padrão.
- `llama-server` exige chave aleatória por execução (variável de ambiente), sem interface web.
- Histórico da área de transferência só quando a própria fala pede algo copiado (também no caminho do Gemini).
- Instalador por usuário (sem administrador). `npm audit` sem falhas.

## Modos, downloads e tempo

- Modos só executam áudio, abrir pasta de projeto, abrir URL http(s), teclas de mídia e fala; criar ou apagar exige
  o pedido falado. Nada de programas ou comandos arbitrários.
- ZIP: extraído em pasta nova, recusando caminhos para fora, mais de 5000 entradas ou mais de 2 GB.
- Previsão do tempo: só o nome da cidade configurada vai ao Open-Meteo.
