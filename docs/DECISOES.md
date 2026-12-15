# Registro de decisões

| Data | Decisão | Motivo |
|---|---|---|
| 2026-12-14 | Tauri 2 + Rust + Svelte 5 | Núcleo leve; WebView2 já presente; Three.js viabiliza a esfera da seção 37. Rust nativo puro seria mais leve, mas muito mais caro para a esfera e as configurações; Electron vetado (seção 15). |
| 2026-12-14 | Nenhuma janela web em repouso | WebView2 custa dezenas de MB; cápsula criada sob demanda e destruída após 60 s oculta. Abertura a frio medida em ~230 ms (< 700 ms), então não há opção de pré-carregamento. |
| 2026-12-14 | Vite multipágina em vez de SvelteKit | Cada janela carrega só o próprio código; sem roteador. |
| 2026-12-14 | Cápsula `focusable(false)` | Garante que nunca rouba foco (jogo, editor). Consequência: Esc não chega à cápsula; encerrar por atalho, clique ou tempo. |
| 2026-12-14 | Escuta encerra em 20 s sem ação | Microfone nunca fica aberto esquecido enquanto não há voz (Fase 3). |
| 2026-12-14 | Cápsula compacta sem texto | Mascote vira círculo junto à borda; expande quando há estado (referência Dynamic Island). |
| 2026-12-14 | Transições da cápsula só na thread principal | O plugin de atalho entrega a soltura em outra thread; centralizar evita microfone aberto com o mascote. Janelas criadas fora de comandos síncronos (`defer_main`). |
| 2026-12-14 | Modo privado sai por dois toques no atalho | Seção 20: reativar por bandeja/atalho. O primeiro toque só mostra "Modo privado"; o segundo desliga. |
| 2026-12-14 | Leitura de settings tolera BOM | Bloco de Notas e PowerShell 5 gravam UTF-8 com BOM. |
| 2026-12-14 | Core Audio direto pela crate `windows` | Spec §7 proíbe utilitários sem licença; APIs nativas são gratuitas e não precisam de processo extra. |
| 2026-12-14 | `IPolicyConfig` isolado para o padrão do sistema | Não existe API pública; alternativa seria automatizar a tela de Som (lenta, frágil). Toda troca é relida antes de confirmar. |
| 2026-12-14 | Bluetooth por `KSPROPSETID_BtAudio` | Propriedade documentada (ksmedia.h) que reconecta/desconecta aparelho de áudio pareado; sem pareamento automático. |
| 2026-12-14 | Comandos locais por regras pt-BR | Fase 2 sem IA; o mesmo `AudioCommand` será alimentado pela voz na Fase 3. |
| 2026-12-14 | Volume máximo seguro 80% só para comandos | Protege de comando mal entendido; o controle manual continua livre. |
| 2026-12-14 | Vigilância de dispositivos sob demanda | `IMMNotificationClient` só liga no primeiro uso de áudio ou se há rota/padrão do JARVIS salvo; repouso continua mínimo. |
| 2026-12-14 | Fallback só do que é do JARVIS | Ao cair um dispositivo, o JARVIS só troca o padrão se foi ele quem o definiu; senão apenas avisa. |
| 2026-12-14 | Conectores vazios escondidos | P2/HDMI sem nada plugado aparecem como "desconectados" no Windows; listados à parte para não confundir. |
| 2026-12-14 | Modelo Live descoberto em tempo real | IDs do Gemini Live mudam e as fontes divergem; a lista vem de `models.list` com a chave do usuário (só `bidiGenerateContent`). |
| 2026-12-14 | WebSocket nativo em Rust | Sessão Live no núcleo (tokio-tungstenite + rustls), chave no cabeçalho; nenhuma janela web nem chave no frontend. |
| 2026-12-14 | "Ei, JARVIS" com openWakeWord via tract | Medido: frase em pt-BR 0,99, "Jarvis" sozinho 0,01–0,37, negativos ≤ 0,007, ~5 ms por bloco de 80 ms. Download voluntário (CC BY-NC-SA, uso pessoal), SHA-256 fixo. |
| 2026-12-14 | Meio-duplex com caixa de som | Sem cancelamento de eco gratuito confiável: com caixa + microfone aberto, o JARVIS para de ouvir enquanto fala; com fone, conversa por cima. |
| 2026-12-14 | Vigia único do turno | Silêncio 20 s, teto de fala 45 s, setup 15 s, resposta 20 s, ferramenta 90 s, fim de fala 8 s: nenhuma sessão fica presa com o microfone aberto. |
| 2026-12-14 | Pausa de 15 min na cota | Cota gratuita esgotada encerra e bloqueia novas conexões por 15 min (sem repetir a falha a cada ativação; nunca ativa cobrança). |
