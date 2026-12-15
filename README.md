# JARVIS

### Assistente pessoal por voz para Windows — leve, local quando precisa e sem custo

Uma cápsula pequena no topo da tela com uma esfera que reage à voz. Chame com **"Ei, JARVIS"** ou **Ctrl+Alt+J**.
Parado, não abre janela web: cerca de 5 MB de memória e 0% de CPU (15 MB com a ativação por voz).

## O que ele faz

| | |
|---|---|
| **Conversa por voz** | Gemini Live (nível gratuito, sua chave), com interrupção e conversa contínua |
| **Modo offline** | whisper.cpp + Qwen + Piper no próprio PC quando falta internet ou cota |
| **Áudio** | volume, mudo, trocar saída e microfone, conectar Bluetooth, restaurar como estava |
| **Modo Prompt** | dite os requisitos e receba um prompt pronto para o Claude, com seus modelos e preferências |
| **Projetos e PC** | "onde parei no projeto…?" (git, só leitura), RAM, processador, disco e placa de vídeo |
| **Ver a tela** | só quando você pedir |
| **No dia a dia** | lembretes, teclas de mídia, aviso de download, histórico do que copiou |

## Instalar e usar

1. Gere o instalador: `npm ci` e `npm run tauri build` (Rust, Node e WebView2). Sai em
   `src-tauri/target/release/bundle/nsis/`. Instala só para o seu usuário, sem administrador.
2. Abra o JARVIS → **Configurações > Voz e IA** → cole uma chave gratuita de
   [Google AI Studio](https://aistudio.google.com/api-keys) (sem ativar cobrança). A chave fica no Gerenciador de
   Credenciais do Windows.
3. Opcional: **IA e cotas > Instalar** o modo offline (~5 GB; precisa de placa NVIDIA) e, em **Voz e IA**, baixar o
   modelo de "Ei, JARVIS".

## Privacidade

- O microfone só abre enquanto ele escuta (ou para reconhecer "Ei, JARVIS" no próprio PC). Modo privado desliga tudo.
- A tela só é capturada a pedido; nada é gravado; chaves nunca vão para arquivos ou logs. Detalhes em
  [SECURITY.md](SECURITY.md).

## Desenvolvimento

```powershell
npm test; npm run check
cd src-tauri; cargo test; cargo clippy --all-targets -- -D warnings
./scripts/smoke.ps1          # ponta a ponta no Windows real (há também smoke-audio/voz/prompt/local/instalador)
./scripts/medir.ps1          # memória e CPU
```

Arquitetura: [ARCHITECTURE.md](ARCHITECTURE.md) · Licenças de terceiros: [docs/LICENCAS.md](docs/LICENCAS.md)

O modelo "hey jarvis" do openWakeWord é CC BY-NC-SA 4.0 (uso pessoal) e não faz parte deste repositório.
Este projeto não é afiliado à Marvel, ao Google nem à Anthropic.
