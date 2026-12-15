//! `llama-server` sob demanda (127.0.0.1, porta livre, chave aleatória) e `whisper-cli` por uso.

use super::runtime::{ascii_path, free_port, Running};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn wait_ready(r: &mut Running, path: &str, timeout: Duration, cancel: &AtomicBool) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{}{}", r.port, path);
    let t0 = Instant::now();
    while t0.elapsed() < timeout {
        if cancel.load(Ordering::SeqCst) {
            return Err("Conversa encerrada.".into());
        }
        if !r.alive() {
            return Err("O programa local fechou ao iniciar (memória de vídeo cheia?).".into());
        }
        if let Ok(resp) = ureq::get(&url).config().timeout_global(Some(Duration::from_secs(2))).http_status_as_error(false).build().call()
            && resp.status().as_u16() == 200
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("O programa local não ficou pronto a tempo.".into())
}

/// 128 bits do gerador do Windows, em hexadecimal.
fn random_key() -> Result<String, String> {
    use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    let mut bytes = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|_| "Não consegui gerar a chave do modelo local.".to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn start_llama(exe: &Path, model: &Path, cancel: &AtomicBool) -> Result<Running, String> {
    ascii_path(exe)?;
    ascii_path(model)?;
    let port = free_port().map_err(|e| e.to_string())?;
    let mut c = Command::new(exe);
    c.arg("-m")
        .arg(model)
        .args(["-ngl", "99", "-c", "4096", "--jinja", "--no-webui", "--host", "127.0.0.1", "--port", &port.to_string()]);
    // Sem a chave, nenhuma página ou programa usa o modelo. Vai pelo ambiente, não pela linha de comando.
    let key = random_key()?;
    c.env("LLAMA_API_KEY", &key);
    let mut r = Running::start(c, port)?;
    r.key = key;
    wait_ready(&mut r, "/health", Duration::from_secs(120), cancel)?;
    Ok(r)
}

/// Transcreve com o `whisper-cli` (sem servidor nem porta): o WAV vai pela entrada padrão, o texto sai
/// pela saída padrão e nada é gravado em disco.
pub fn transcribe(exe: &Path, model: &Path, pcm16: &[u8], cancel: &AtomicBool) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    ascii_path(exe)?;
    ascii_path(model)?;
    let fail = |e: std::io::Error| format!("Reconhecimento de fala local indisponível: {e}");
    let mut child = Command::new(exe)
        .arg("-m")
        .arg(model)
        .args(["-f", "-", "-l", "pt", "-nt", "-np", "-otxt"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(fail)?;
    let wav = super::stt::wav16k(pcm16);
    let mut stdin = child.stdin.take().ok_or("Reconhecimento de fala sem entrada.")?;
    let writer = std::thread::spawn(move || stdin.write_all(&wav));
    let t0 = Instant::now();
    loop {
        if cancel.load(Ordering::SeqCst) || t0.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Conversa encerrada.".into());
        }
        if child.try_wait().map_err(fail)?.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = writer.join();
    let mut out = String::new();
    child.stdout.take().ok_or("Reconhecimento de fala sem saída.")?.read_to_string(&mut out).map_err(fail)?;
    if !child.wait().map_err(fail)?.success() {
        return Err("O reconhecimento de fala local falhou.".into());
    }
    Ok(super::stt::clean(&out))
}

pub fn chat(r: &mut Running, request: &serde_json::Value) -> Result<super::llm::Reply, String> {
    r.touch();
    let resp = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", r.port))
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {}", r.key))
        .config()
        .timeout_global(Some(Duration::from_secs(90)))
        .http_status_as_error(false)
        .build()
        .send(request.to_string())
        .map_err(|e| format!("Modelo local indisponível: {e}"))?;
    super::llm::parse(&resp.into_body().read_to_string().map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::super::{llm, manifest};
    use super::*;

    /// Com a instalação em %APPDATA%\JARVIS\local: transcreve um WAV pt-BR e pede um comando ao Qwen.
    /// `JARVIS_STT_WAV` = WAV 16 kHz mono (ex.: frase "Coloca o volume em trinta por cento").
    #[test]
    #[ignore]
    fn servidores_locais_reais() {
        let base = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join("JARVIS");
        let p = manifest::paths(&manifest::local_dir(&base));
        let wav = std::fs::read(std::env::var("JARVIS_STT_WAV").expect("JARVIS_STT_WAV")).unwrap();
        let no = AtomicBool::new(false);
        let t0 = Instant::now();
        let text = transcribe(&p.whisper_cli, &p.whisper_model, &wav[44..], &no).unwrap();
        println!("whisper transcreveu em {:?}: {text}", t0.elapsed());
        assert!(text.to_lowercase().contains("volume"), "{text}");
        let t1 = Instant::now();
        let mut l = start_llama(&p.llama_server, &p.llm_model, &no).unwrap();
        let req = llm::request("Você é o JARVIS. Para áudio do PC use comando_audio.", &[llm::Turn { role: "user", content: text }], 120);
        let reply = chat(&mut l, &req).unwrap();
        println!("llama pronto+resposta em {:?}: {reply:?}", t1.elapsed());
        assert!(matches!(reply, llm::Reply::Tool(_, ref c) if c.contains("volume")), "{reply:?}");
        // Sem a chave o servidor recusa.
        let anon = ureq::post(&format!("http://127.0.0.1:{}/v1/chat/completions", l.port))
            .config()
            .http_status_as_error(false)
            .build()
            .send(req.to_string())
            .unwrap();
        assert_eq!(anon.status().as_u16(), 401);
    }
}
