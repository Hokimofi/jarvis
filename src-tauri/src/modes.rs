//! Modos e rotinas do usuário ("modo trabalho"): só combinam ferramentas que o JARVIS já tem. Nada de
//! rodar programas ou comandos quaisquer. Ficam em `modos.json` na pasta de dados (editável).

use crate::audio::resolve::fold;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "modos.json";
const MAX_STEPS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo", content = "valor", rename_all = "lowercase")]
pub enum Step {
    /// Comando de áudio em português ("usa o fone", "volume 40%").
    Audio(String),
    /// Abre a pasta de um projeto existente.
    Projeto(String),
    /// Abre um endereço http(s) no navegador.
    Site(String),
    /// "tocar_pausar" ou "proxima".
    Midia(String),
    Falar(String),
}

pub type Modes = BTreeMap<String, Vec<Step>>;

/// O nome do site ("claude" em `https://claude.ai`) foi falado?
pub fn site_mentioned(url: &str, said: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
    let name = host.trim_start_matches("www.").split('.').next().unwrap_or("");
    !name.is_empty() && fold(said).replace(' ', "").contains(&fold(name).replace(' ', ""))
}

fn valid(step: &Step) -> bool {
    match step {
        Step::Site(u) => {
            (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(|c: char| c.is_whitespace() || c == ',' || c == '"') && u.len() < 500
        }
        Step::Midia(m) => m == "tocar_pausar" || m == "proxima",
        Step::Audio(v) | Step::Projeto(v) | Step::Falar(v) => !v.trim().is_empty() && v.len() < 300,
    }
}

pub fn load(dir: &Path) -> Modes {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Cria ou substitui. Arquivo ilegível é guardado à parte antes de gravar por cima.
pub fn save(dir: &Path, name: &str, steps: Vec<Step>) -> Result<String, String> {
    let name = fold(name).trim_start_matches("modo ").trim().to_string();
    if name.is_empty() || name == "prompt" {
        return Err("Diga um nome para o modo (\"prompt\" já existe).".into());
    }
    if steps.is_empty() || steps.len() > MAX_STEPS || !steps.iter().all(valid) {
        return Err("Os passos do modo não são válidos; só áudio, projeto, site, mídia e fala.".into());
    }
    let path = dir.join(FILE);
    if path.is_file() && std::fs::read_to_string(&path).ok().is_none_or(|s| serde_json::from_str::<Modes>(&s).is_err()) {
        std::fs::rename(&path, path.with_extension("corrompido")).map_err(|e| e.to_string())?;
    }
    let mut all = load(dir);
    let summary = describe(&steps);
    all.insert(name.clone(), steps);
    crate::settings::save_json(dir, FILE, &all).map_err(|e| e.to_string())?;
    Ok(format!("Modo {name} salvo: {summary}."))
}

pub fn remove(dir: &Path, name: &str) -> String {
    let mut all = load(dir);
    let name = fold(name);
    if all.remove(name.trim_start_matches("modo ").trim()).is_some() && crate::settings::save_json(dir, FILE, &all).is_ok() {
        "Modo apagado.".into()
    } else {
        "Não achei esse modo.".into()
    }
}

pub fn describe(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| match s {
            Step::Audio(v) => format!("áudio \"{v}\""),
            Step::Projeto(v) => format!("abrir o projeto {v}"),
            Step::Site(v) => format!("abrir {v}"),
            Step::Midia(_) => "controlar a música".to_string(),
            Step::Falar(v) => format!("falar \"{v}\""),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// "modo trabalho" / "ativa o modo trabalho", só para modos que existem.
pub fn asks(text: &str, modes: &Modes) -> Option<String> {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    let t = t.strip_prefix("ativa o ").or_else(|| t.strip_prefix("ativar o ")).or_else(|| t.strip_prefix("liga o ")).unwrap_or(t);
    let name = t.strip_prefix("modo ")?;
    modes.contains_key(name).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salva_valida_e_reconhece() {
        let d = std::env::temp_dir().join(format!("jarvis-modos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let steps = vec![Step::Audio("usa o fone".into()), Step::Site("https://claude.ai".into())];
        assert!(save(&d, "Modo Trabalho", steps.clone()).unwrap().contains("trabalho"));
        assert_eq!(load(&d).get("trabalho"), Some(&steps));
        assert!(save(&d, "x", vec![Step::Site("file:///c:/x.exe".into())]).is_err());
        assert!(save(&d, "x", vec![Step::Site("http://a/,/root,c".into())]).is_err());
        assert!(site_mentioned("https://www.claude.ai/new", "abre o Claude") && site_mentioned("https://youtube.com", "abre o you tube"));
        assert!(!site_mentioned("https://exemplo.ru/x", "cria um modo trabalho"));
        assert!(save(&d, "x", vec![]).is_err());
        assert!(save(&d, "prompt", steps).is_err());
        let m = load(&d);
        assert_eq!(asks("Jarvis, ativa o modo trabalho.", &m), Some("trabalho".into()));
        assert_eq!(asks("modo jogo", &m), None);
        assert_eq!(serde_json::to_string(&Step::Projeto("A".into())).unwrap(), r#"{"tipo":"projeto","valor":"A"}"#);
        assert_eq!(remove(&d, "trabalho"), "Modo apagado.");
        std::fs::write(d.join(FILE), "lixo").unwrap();
        save(&d, "novo", vec![Step::Falar("oi".into())]).unwrap();
        assert!(d.join("modos.corrompido").is_file(), "o arquivo ruim não se perde");
        let _ = std::fs::remove_dir_all(&d);
    }
}
