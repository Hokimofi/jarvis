//! Instala o modo local a partir do manifesto: baixa, confere o SHA-256 e só então grava/extrai.
//! Só roda quando o usuário clica (a tela mostra tamanho e licença antes).

use super::manifest::{self, Component, COMPONENTS};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static INSTALLING: AtomicBool = AtomicBool::new(false);
/// Teto de um arquivo: um download travado não fica para sempre.
const BODY_TIMEOUT: Duration = Duration::from_secs(2 * 3600);

/// Baixa para `dest`; em qualquer erro o arquivo parcial é apagado.
fn fetch(url: &str, sha256: &str, dest: &Path, on_bytes: impl FnMut(u64)) -> Result<(), String> {
    let tmp = dest.with_extension("baixando");
    let out = fetch_into(url, sha256, &tmp, on_bytes).and_then(|()| std::fs::rename(&tmp, dest).map_err(|e| e.to_string()));
    if out.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    out
}

/// Baixa calculando o hash no caminho; falha se não conferir.
fn fetch_into(url: &str, sha256: &str, tmp: &Path, mut on_bytes: impl FnMut(u64)) -> Result<(), String> {
    let resp = ureq::get(url)
        .config()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(Some(BODY_TIMEOUT))
        .build()
        .call()
        .map_err(|e| format!("Não consegui baixar: {e}"))?;
    let mut body = resp.into_body().into_reader();
    let mut file = std::fs::File::create(tmp).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("Download interrompido: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        on_bytes(n as u64);
    }
    drop(file);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != sha256 {
        return Err("O arquivo baixado é diferente do oficial; não instalei.".into());
    }
    Ok(())
}

/// Extrai com o `tar.exe` do Windows e sobe o conteúdo de `Release\` (layout do whisper.cpp).
fn extract(zip: &Path, into: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
    let st = Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(into).creation_flags(0x0800_0000).status().map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("Não consegui extrair o pacote.".into());
    }
    let release = into.join("Release");
    if release.is_dir() {
        for e in std::fs::read_dir(&release).map_err(|e| e.to_string())?.flatten() {
            std::fs::rename(e.path(), into.join(e.file_name())).map_err(|e| e.to_string())?;
        }
        let _ = std::fs::remove_dir(release);
    }
    Ok(())
}

/// Componentes que faltam (o runtime CUDA acompanha o llama).
pub fn pending(local: &Path) -> Vec<&'static Component> {
    let missing = manifest::missing(local);
    COMPONENTS
        .iter()
        .filter(|c| missing.contains(&c.id) || (c.id == "llama-cudart" && missing.contains(&"llama")))
        .collect()
}

/// Instala o que falta; `on_progress(0..=100, descrição)`.
pub fn install(local: &Path, on_progress: impl Fn(u8, &str)) -> Result<(), String> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("A instalação já está em andamento.".into());
    }
    let out = install_pending(local, on_progress);
    INSTALLING.store(false, Ordering::SeqCst);
    out
}

fn install_pending(local: &Path, on_progress: impl Fn(u8, &str)) -> Result<(), String> {
    manifest_ascii(local)?;
    let todo = pending(local);
    let total: u64 = todo.iter().map(|c| c.size).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut last = u8::MAX;
    for c in todo {
        let is_zip = c.url.ends_with(".zip");
        let dest = if is_zip { local.join(format!("{}.zip", c.id)) } else { local.join(c.dest.replace('/', "\\")) };
        std::fs::create_dir_all(dest.parent().ok_or("destino inválido")?).map_err(|e| e.to_string())?;
        fetch(c.url, c.sha256, &dest, |n| {
            done += n;
            let p = (done * 100 / total).min(99) as u8;
            if p != last {
                last = p;
                on_progress(p, c.what);
            }
        })?;
        if is_zip {
            extract(&dest, &local.join(c.dest))?;
            let _ = std::fs::remove_file(&dest);
        }
    }
    let voice_json = manifest::paths(local).voice.with_extension("onnx.json");
    if !voice_json.is_file() {
        fetch(manifest::VOICE_JSON_URL, manifest::VOICE_JSON_SHA256, &voice_json, |_| {})?;
    }
    on_progress(100, "Pronto");
    Ok(())
}

fn manifest_ascii(local: &Path) -> Result<(), String> {
    super::runtime::ascii_path(local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasta_vazia_pede_tudo_e_leva_o_runtime_cuda() {
        let d = std::env::temp_dir().join(format!("jarvis-inst-{}", std::process::id()));
        let ids: Vec<_> = pending(&d).iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), COMPONENTS.len());
        assert!(ids.contains(&"llama-cudart"));
    }
}
