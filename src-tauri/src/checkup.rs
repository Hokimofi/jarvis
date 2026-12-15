//! Autodiagnóstico sob demanda (também é o assistente inicial): só verifica o que existe de fato e diz
//! o que fazer. Não inventa resultado.

use crate::AppState;
use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub name: &'static str,
    pub ok: bool,
    /// O que foi visto e, se não estiver certo, o que fazer.
    pub detail: String,
}

fn item(name: &'static str, ok: bool, good: impl Into<String>, fix: impl Into<String>) -> Item {
    Item { name, ok, detail: if ok { good.into() } else { fix.into() } }
}

/// Frase falada: só o que precisa de atenção.
pub fn summary(items: &[Item]) -> String {
    let bad: Vec<&Item> = items.iter().filter(|i| !i.ok).collect();
    if bad.is_empty() {
        return "Está tudo funcionando.".into();
    }
    let list: Vec<String> = bad.iter().map(|i| format!("{}: {}", i.name, i.detail)).collect();
    format!("Encontrei {} ponto(s) de atenção. {}", bad.len(), list.join(" "))
}

/// "faz um diagnóstico", "está tudo funcionando?"
pub fn asks(text: &str) -> bool {
    let t = crate::audio::resolve::fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    ["faz um diagnostico", "faca um diagnostico", "diagnostico", "esta tudo funcionando", "ta tudo funcionando", "se verifica"].contains(&t)
}

#[cfg(windows)]
pub fn run(app: &AppHandle) -> Vec<Item> {
    use cpal::traits::HostTrait;
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let mic = cpal::default_host().default_input_device().is_some() && !crate::mic_level::consent_denied();
    let key = crate::voice::secret::get(crate::voice::secret::GEMINI_TARGET).is_some();
    let online = crate::voice::net::is_online();
    let local = crate::local::session::installed(app);
    let wake_dir = crate::voice::wake::models_dir(&state.config_dir);
    let wake = crate::voice::wake::installed(&wake_dir);
    let hotkey = state.hotkey_error.lock().unwrap().clone();
    let folder = crate::prompt::service::folder(app);
    vec![
        item("Microfone", mic, "disponível", "nenhum microfone liberado; confira em Configurações do Windows > Privacidade > Microfone"),
        item("Atalho", hotkey.is_none(), s.hotkey.clone(), hotkey.unwrap_or_default()),
        item("Internet", online, "conectado", "sem internet; só o modo local e os comandos funcionam"),
        item("Chave do Gemini", key, "guardada no Windows", "cole a chave em Voz e IA"),
        item("Modelo de voz", s.gemini_model.is_some(), "escolhido", "escolha o modelo em Voz e IA"),
        item("Modo offline", local, "instalado", "instale em IA e cotas (cerca de 5 GB)"),
        item(
            "Ativação por voz",
            wake && s.wake_enabled && !s.private_mode,
            "\"Ei, JARVIS\" ligado",
            if s.private_mode { "modo privado ligado" } else if !wake { "baixe o modelo em Voz e IA" } else { "desligada em Voz e IA" },
        ),
        item("Pasta de dados", folder.is_ok(), crate::prompt::service::data_dir(app).display().to_string(), folder.err().unwrap_or_default()),
        item("Iniciar com o Windows", s.autostart, "ligado", "desligado; ligue em Geral se quiser que ele suba sozinho"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_so_os_problemas() {
        let ok = item("A", true, "bem", "mal");
        let bad = item("B", false, "bem", "faça isso");
        assert_eq!(summary(std::slice::from_ref(&ok)), "Está tudo funcionando.");
        assert_eq!(summary(&[ok, bad]), "Encontrei 1 ponto(s) de atenção. B: faça isso");
        assert!(asks("Jarvis, faz um diagnóstico.") && asks("está tudo funcionando?"));
        assert!(!asks("o diagnóstico do carro saiu"));
    }
}
