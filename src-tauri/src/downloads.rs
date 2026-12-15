//! Pasta de Downloads, sem apagar nem mover nada: último arquivo, extrair o último ZIP numa pasta nova
//! e apontar arquivos repetidos.

use crate::audio::resolve::fold;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

const MAX_UNPACKED: u64 = 2 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 5000;
const MAX_HASH_FILE: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Latest,
    Open,
    Unzip,
    Duplicates,
}

/// Só frases claras sobre a pasta de downloads.
pub fn asks(text: &str) -> Option<Ask> {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    match t {
        "qual foi o ultimo download" | "qual o ultimo download" | "o que eu baixei por ultimo" => Some(Ask::Latest),
        "abre os downloads" | "abre a pasta de downloads" | "abre meus downloads" => Some(Ask::Open),
        "extrai o ultimo zip" | "extraia o ultimo zip" | "descompacta o ultimo zip" | "extrai o zip que eu baixei" => Some(Ask::Unzip),
        "tem arquivo repetido nos downloads" | "procura duplicados nos downloads" | "arquivos duplicados nos downloads" => Some(Ask::Duplicates),
        _ => None,
    }
}

fn files(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            Some((e.path(), m.len(), m.modified().ok()?))
        })
        .collect()
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn latest(dir: &Path, ext: Option<&str>) -> Option<PathBuf> {
    files(dir)
        .into_iter()
        .filter(|f| ext.is_none_or(|x| f.0.extension().is_some_and(|e| e.eq_ignore_ascii_case(x))))
        .max_by_key(|f| f.2)
        .map(|f| f.0)
}

fn tar() -> Command {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut c = Command::new(PathBuf::from(root).join(r"System32\tar.exe"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Entradas que sairiam da pasta de destino.
fn unsafe_entry(entry: &str) -> bool {
    let e = entry.replace('\\', "/");
    e.starts_with('/') || e.contains(':') || e.split('/').any(|p| p == "..")
}

/// Extrai numa pasta nova ao lado (nunca por cima). Recusa caminhos para fora e pacotes enormes.
pub fn unzip(zip: &Path) -> Result<PathBuf, String> {
    let list = tar().arg("-tvf").arg(zip).output().map_err(|e| e.to_string())?;
    if !list.status.success() {
        return Err("Não consegui ler esse ZIP.".into());
    }
    let mut total = 0u64;
    let mut count = 0usize;
    for line in String::from_utf8_lossy(&list.stdout).lines() {
        count += 1;
        // formato do bsdtar: permissões, links, dono, grupo, tamanho, mês, dia, hora, nome
        let size = line.split_whitespace().nth(4).and_then(|s| s.parse::<u64>().ok()).ok_or("Não consegui conferir o tamanho desse ZIP.")?;
        total = total.saturating_add(size);
    }
    let names = tar().arg("-tf").arg(zip).output().map_err(|e| e.to_string())?;
    if !names.status.success() {
        return Err("Não consegui listar esse ZIP.".into());
    }
    if String::from_utf8_lossy(&names.stdout).lines().any(unsafe_entry) {
        return Err("Esse ZIP tem caminhos que sairiam da pasta; não extraí.".into());
    }
    if total > MAX_UNPACKED || count > MAX_ENTRIES {
        return Err("Esse ZIP é grande demais para extrair sem você conferir.".into());
    }
    let parent = zip.parent().ok_or("Sem pasta.")?;
    let stem = zip.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "extraido".into());
    let target = (1..100)
        .map(|n| parent.join(if n == 1 { stem.clone() } else { format!("{stem} ({n})") }))
        .find(|p| !p.exists())
        .ok_or("Já há muitas pastas com esse nome.")?;
    std::fs::create_dir(&target).map_err(|e| e.to_string())?;
    let ok = tar().arg("-xf").arg(zip).arg("-C").arg(&target).status().map_err(|e| e.to_string())?.success();
    if !ok {
        return Err("A extração falhou.".into());
    }
    Ok(target)
}

fn hash(p: &Path) -> Option<[u8; 32]> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().into())
}

/// Grupos de arquivos idênticos (mesmo tamanho e mesmo conteúdo).
pub fn duplicates(dir: &Path) -> Vec<Vec<String>> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (p, size, _) in files(dir) {
        if size > 0 && size <= MAX_HASH_FILE {
            by_size.entry(size).or_default().push(p);
        }
    }
    let mut out = Vec::new();
    for group in by_size.into_values().filter(|g| g.len() > 1) {
        let mut by_hash: HashMap<[u8; 32], Vec<String>> = HashMap::new();
        for p in group {
            if let Some(h) = hash(&p) {
                by_hash.entry(h).or_default().push(name(&p));
            }
        }
        for mut g in by_hash.into_values().filter(|g| g.len() > 1) {
            g.sort();
            out.push(g);
        }
    }
    out.sort();
    out
}

pub fn answer(dir: &Path, ask: Ask) -> Result<String, String> {
    match ask {
        Ask::Latest => latest(dir, None).map(|p| format!("O último foi {}.", name(&p))).ok_or_else(|| "A pasta está vazia.".into()),
        Ask::Open => {
            Command::new("explorer.exe").arg(dir).spawn().map_err(|e| e.to_string())?;
            Ok("Abri a pasta de downloads.".into())
        }
        Ask::Unzip => {
            let zip = latest(dir, Some("zip")).ok_or("Não achei ZIP nos downloads.")?;
            let to = unzip(&zip)?;
            Ok(format!("Extraí {} na pasta {}.", name(&zip), name(&to)))
        }
        Ask::Duplicates => {
            let d = duplicates(dir);
            if d.is_empty() {
                Ok("Não achei arquivos repetidos.".into())
            } else {
                let first: Vec<String> = d.iter().take(3).map(|g| g.join(" e ")).collect();
                Ok(format!("Achei {} grupo(s) de repetidos: {}. Não apaguei nada.", d.len(), first.join("; ")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedidos_repetidos_e_caminhos() {
        assert_eq!(asks("Jarvis, extrai o último ZIP."), Some(Ask::Unzip));
        assert_eq!(asks("eu baixei um zip ontem"), None);
        assert!(unsafe_entry("../x") && unsafe_entry("a/../../b") && unsafe_entry("C:/x") && unsafe_entry("/etc"));
        assert!(!unsafe_entry("pasta/arquivo..txt"));
        let d = std::env::temp_dir().join(format!("jarvis-baixados-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, c) in [("a.txt", "igual"), ("b.txt", "igual"), ("c.txt", "outro")] {
            std::fs::write(d.join(n), c).unwrap();
        }
        assert_eq!(duplicates(&d), vec![vec!["a.txt".to_string(), "b.txt".to_string()]]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn extrai_sem_passar_por_cima() {
        let d = std::env::temp_dir().join(format!("jarvis-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("fonte")).unwrap();
        std::fs::write(d.join("fonte").join("x.txt"), "oi").unwrap();
        assert!(tar().arg("-a").arg("-cf").arg(d.join("p.zip")).arg("-C").arg(d.join("fonte")).arg("x.txt").status().unwrap().success());
        let a = unzip(&d.join("p.zip")).unwrap();
        let b = unzip(&d.join("p.zip")).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read_to_string(a.join("x.txt")).unwrap(), "oi");
        let _ = std::fs::remove_dir_all(&d);
    }
}
