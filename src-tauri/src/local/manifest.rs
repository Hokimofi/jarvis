//! O que o modo local instala, de onde vem, quanto pesa, licença e SHA-256 conferido em 14/12/2026.
//! A tela mostra tudo isto antes de baixar; nada é baixado sem o Davi pedir.

use std::path::{Path, PathBuf};

pub struct Component {
    pub id: &'static str,
    pub what: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    pub license: &'static str,
    /// Destino relativo a `%APPDATA%\JARVIS\local`; `.zip` é extraído nessa pasta.
    pub dest: &'static str,
}

pub const COMPONENTS: [Component; 7] = [
    Component {
        id: "whisper",
        what: "Reconhecimento de fala (whisper.cpp b5907, CUDA 12.4)",
        url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-win-cuda-12.4.0-x64.zip",
        sha256: "34f872ce724ca1ff0a4afca481853e5ee74250f8cb22153e499f953562846039",
        size: 701 * 1024 * 1024,
        license: "MIT (runtime CUDA: termos NVIDIA)",
        dest: "whisper",
    },
    Component {
        id: "whisper-model",
        what: "Modelo de fala large-v3-turbo q5_0 (melhor acerto medido em pt-BR)",
        url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        size: 574_041_195,
        license: "MIT",
        dest: "modelos/ggml-large-v3-turbo-q5_0.bin",
    },
    Component {
        id: "llama",
        what: "Modelo de linguagem local (llama.cpp b13269, CUDA 13.5)",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b13269/llama-b13269-bin-win-cuda-13.5-x64.zip",
        sha256: "7a5ccd3a7567f2d49ba5d9bc312e6a170e07185bf3ca5afd9001f863e8471772",
        size: 238 * 1024 * 1024,
        license: "MIT",
        dest: "llama",
    },
    Component {
        id: "llama-cudart",
        what: "Runtime CUDA para o llama.cpp",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b13269/cudart-llama-bin-win-cuda-13.5-x64.zip",
        sha256: "c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba",
        size: 407 * 1024 * 1024,
        license: "Termos NVIDIA (redistribuível)",
        dest: "llama",
    },
    Component {
        id: "qwen",
        what: "Qwen3.5-4B Q4_K_M (~89 tokens/s, 3,1 GB de VRAM medidos)",
        url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/main/Qwen3.5-4B-Q4_K_M.gguf",
        sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        size: 2_740_937_888,
        license: "Apache-2.0",
        dest: "modelos/Qwen3.5-4B-Q4_K_M.gguf",
    },
    Component {
        id: "piper",
        what: "Voz local Piper 2023.11.14-2",
        url: "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip",
        sha256: "f3c58906402b24f3a96d92145f58acba6d86c9b5db896d207f78dc80811efcea",
        size: 22_477_236,
        license: "MIT",
        dest: "piper",
    },
    Component {
        id: "voz",
        what: "Voz pt_BR \"faber\" (média) — revisão v1.0.0, compatível com o Piper acima",
        url: "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx",
        sha256: "858555e3a064209c57088fe6bd70c4c3dc54d03eaa00c45d5ecaf43a33f95aa7",
        size: 63_201_294,
        license: "MIT",
        dest: "voz/pt_BR-faber-medium.onnx",
    },
];

/// Configuração da voz (acompanha o `.onnx`).
pub const VOICE_JSON_URL: &str =
    "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0/pt/pt_BR/faber/medium/pt_BR-faber-medium.onnx.json";
pub const VOICE_JSON_SHA256: &str = "7e694de195ae3fc36dd732c445eb04fb49b649854893cb5506b978f0d50a1d6f";

pub fn local_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("local")
}

pub fn total_size() -> u64 {
    COMPONENTS.iter().map(|c| c.size).sum()
}

/// Executáveis e modelos esperados depois da instalação.
pub struct Paths {
    pub whisper_cli: PathBuf,
    pub whisper_model: PathBuf,
    pub llama_server: PathBuf,
    pub llm_model: PathBuf,
    pub piper: PathBuf,
    pub voice: PathBuf,
}

pub fn paths(local: &Path) -> Paths {
    Paths {
        whisper_cli: local.join(r"whisper\whisper-cli.exe"),
        whisper_model: local.join(r"modelos\ggml-large-v3-turbo-q5_0.bin"),
        llama_server: local.join(r"llama\llama-server.exe"),
        llm_model: local.join(r"modelos\Qwen3.5-4B-Q4_K_M.gguf"),
        piper: local.join(r"piper\piper\piper.exe"),
        voice: local.join(r"voz\pt_BR-faber-medium.onnx"),
    }
}

/// O que falta instalar (por arquivo principal presente).
pub fn missing(local: &Path) -> Vec<&'static str> {
    let p = paths(local);
    let voice_json = p.voice.with_extension("onnx.json");
    let cuda = local.join(r"llama\cudart64_13.dll");
    let checks = [
        ("whisper", &p.whisper_cli),
        ("whisper-model", &p.whisper_model),
        ("llama", &p.llama_server),
        ("llama", &cuda),
        ("qwen", &p.llm_model),
        ("piper", &p.piper),
        ("voz", &p.voice),
        ("voz", &voice_json),
    ];
    let mut out: Vec<&'static str> = checks.iter().filter(|(_, f)| !f.is_file()).map(|(id, _)| *id).collect();
    // O .zip só é apagado depois de extrair tudo: se sobrou, a extração parou no meio.
    for (zip, id) in [("whisper.zip", "whisper"), ("llama.zip", "llama"), ("llama-cudart.zip", "llama"), ("piper.zip", "piper")] {
        if local.join(zip).is_file() {
            out.push(id);
        }
    }
    out.dedup();
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifesto_consistente() {
        let mut ids: Vec<_> = COMPONENTS.iter().map(|c| c.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), COMPONENTS.len());
        for c in &COMPONENTS {
            assert!(c.url.starts_with("https://"), "{}", c.id);
            assert_eq!(c.sha256.len(), 64, "{}", c.id);
            assert!(c.sha256.chars().all(|h| h.is_ascii_hexdigit()));
            assert!(!c.license.is_empty() && c.size > 0);
            assert!(c.dest.is_ascii(), "destino com acento quebra o whisper.cpp");
        }
        let gb = total_size() as f64 / 1e9;
        assert!((4.0..6.0).contains(&gb), "{gb}");
    }

    #[test]
    fn pasta_vazia_falta_tudo() {
        let d = std::env::temp_dir().join(format!("jarvis-manifesto-{}", std::process::id()));
        assert_eq!(missing(&d).len(), 6);
    }

    #[test]
    fn extracao_interrompida_nao_conta_como_instalada() {
        let d = std::env::temp_dir().join(format!("jarvis-meio-{}", std::process::id()));
        let p = paths(&d);
        for f in [&p.whisper_cli, &p.whisper_model, &p.llama_server, &p.llm_model, &p.piper, &p.voice] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        }
        assert_eq!(missing(&d), vec!["llama", "voz"], "faltam runtime CUDA e configuração da voz");
        std::fs::write(d.join(r"llama\cudart64_13.dll"), b"x").unwrap();
        std::fs::write(p.voice.with_extension("onnx.json"), b"x").unwrap();
        assert!(missing(&d).is_empty());
        std::fs::write(d.join("whisper.zip"), b"x").unwrap();
        assert_eq!(missing(&d), vec!["whisper"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Com a instalação feita em %APPDATA%\JARVIS\local: nada falta.
    #[test]
    #[ignore]
    fn instalacao_real_completa() {
        let base = PathBuf::from(std::env::var("APPDATA").unwrap()).join("JARVIS");
        assert_eq!(missing(&local_dir(&base)), Vec::<&str>::new());
    }
}
