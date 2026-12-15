//! Comandos da aba "IA e cotas".

use super::{install, manifest, tts};
use crate::voice::player::Player;
use crate::AppState;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentInfo {
    pub what: &'static str,
    pub size_mb: u64,
    pub license: &'static str,
    pub installed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub online: bool,
    pub gemini_configured: bool,
    pub breaker: crate::voice::quota::Breaker,
    pub wait_minutes: Option<u64>,
    /// Estimativas locais desta execução (o Google não publica o saldo).
    pub sessions: u64,
    pub tokens: u64,
    pub local_installed: bool,
    pub components: Vec<ComponentInfo>,
}

pub fn status(app: &AppHandle) -> AiStatus {
    let state = app.state::<AppState>();
    let local = manifest::local_dir(&state.config_dir);
    let pending: Vec<&str> = install::pending(&local).iter().map(|c| c.id).collect();
    let (breaker, wait_minutes, sessions, tokens) = crate::voice::session::usage(app);
    AiStatus {
        online: crate::voice::net::is_online(),
        gemini_configured: state.settings.lock().unwrap().gemini_model.is_some()
            && crate::voice::secret::get(crate::voice::secret::GEMINI_TARGET).is_some(),
        breaker,
        wait_minutes,
        sessions,
        tokens,
        local_installed: pending.is_empty(),
        components: manifest::COMPONENTS
            .iter()
            .map(|c| ComponentInfo { what: c.what, size_mb: c.size / 1_048_576, license: c.license, installed: !pending.contains(&c.id) })
            .collect(),
    }
}

#[derive(Serialize, Clone)]
struct Progress {
    percent: u8,
    what: String,
}

pub fn install_local(app: &AppHandle) -> Result<(), String> {
    let local = manifest::local_dir(&app.state::<AppState>().config_dir);
    install::install(&local, |percent, what| {
        let _ = app.emit("jarvis://local-install", Progress { percent, what: what.to_string() });
    })
}

/// Fala uma frase com a voz offline na saída do JARVIS.
pub fn test_voice(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let p = manifest::paths(&manifest::local_dir(&state.config_dir));
    let name = state.settings.lock().unwrap().user_name.clone();
    let pcm = tts::speak(&p.piper, &p.voice, &format!("Modo local pronto, {name}. Esta é a minha voz sem internet."))?;
    let out = crate::audio::service::effective_output(app);
    let mut player = Player::open(out.as_deref(), |_| {}, |_| {})?;
    player.push_pcm16(&pcm);
    let t0 = std::time::Instant::now();
    while !player.is_idle() && t0.elapsed().as_secs() < 15 {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
    Ok(())
}
