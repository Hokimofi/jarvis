//! Comandos da aba "Voz e IA". A chave entra pelo frontend uma única vez e vai direto para o
//! Gerenciador de Credenciais; nunca volta inteira para a interface.

use super::{gemini, secret, session, wake};
use crate::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStatus {
    pub key_masked: Option<String>,
    pub wake_installed: bool,
    pub wake_license: &'static str,
    pub tokens: u64,
}

pub fn status(app: &AppHandle) -> VoiceStatus {
    let st = app.state::<AppState>();
    VoiceStatus {
        key_masked: secret::get(secret::GEMINI_TARGET).map(|k| secret::masked(&k)),
        wake_installed: wake::installed(&wake::models_dir(&st.config_dir)),
        wake_license: wake::LICENSE_NOTE,
        tokens: st.voice.lock().unwrap().quota.tokens,
    }
}

pub fn set_key(key: &str) -> Result<String, String> {
    let k = key.trim();
    if k.len() < 20 || k.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Isso não parece uma chave da API do Gemini.".into());
    }
    secret::set(secret::GEMINI_TARGET, k)?;
    Ok(secret::masked(k))
}

pub fn list_models() -> Result<Vec<gemini::LiveModel>, String> {
    let key = secret::get(secret::GEMINI_TARGET).ok_or("Salve a chave do Gemini primeiro.")?;
    gemini::list_live_models(&key)
}

pub fn download_wake(app: &AppHandle) -> Result<(), String> {
    wake::download(&wake::models_dir(&app.state::<AppState>().config_dir))
}

/// Ouve por `seconds` e devolve o maior escore do detector (o áudio não sai da memória).
pub fn calibrate(app: &AppHandle, seconds: u64) -> Result<f32, String> {
    let st = app.state::<AppState>();
    if st.settings.lock().unwrap().private_mode {
        return Err("Modo privado ligado: o microfone está desligado.".into());
    }
    let dir = wake::models_dir(&st.config_dir);
    if !wake::installed(&dir) {
        return Err("Baixe o modelo de ativação primeiro.".into());
    }
    wake::verify(&dir)?;
    session::stop_wake(app);
    let peak = Arc::new(AtomicU32::new(0));
    let p2 = peak.clone();
    let device = crate::audio::service::effective_input(app);
    let listener = wake::WakeListener::start(
        &dir,
        device.as_deref(),
        0.99,
        move |s| {
            p2.fetch_max(s.to_bits(), Ordering::Relaxed);
        },
        || {},
        |_| {},
    )?;
    std::thread::sleep(Duration::from_secs(seconds.clamp(2, 15)));
    drop(listener);
    let a = app.clone();
    let _ = app.run_on_main_thread(move || session::refresh_wake(&a));
    Ok(f32::from_bits(peak.load(Ordering::Relaxed)))
}
