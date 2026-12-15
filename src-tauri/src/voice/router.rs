//! Escolhe quem atende o microfone agora (Gemini, local ou só comandos) e informa o motivo da troca.

use super::route::{decide, Route, Situation};
use super::{net, secret, session};
use crate::local::session as local;
use crate::AppState;
use tauri::{AppHandle, Manager};

/// `false`: nenhuma conversa por voz disponível (a cápsula só mede o microfone).
pub fn start(app: &AppHandle) -> bool {
    let t0 = std::time::Instant::now();
    let r = start_inner(app);
    crate::debug::log(&format!("roteador: {} ms", t0.elapsed().as_millis()));
    r
}

fn start_inner(app: &AppHandle) -> bool {
    // Só para os testes automáticos de abrir/fechar a cápsula, sem conversa nenhuma.
    if std::env::var_os("JARVIS_SEM_VOZ").is_some() {
        return false;
    }
    let s = app.state::<AppState>().settings.lock().unwrap().clone();
    if s.private_mode {
        return false;
    }
    if session::test_pending(app) {
        return session::start(app);
    }
    let configured = s.gemini_model.is_some() && secret::get(secret::GEMINI_TARGET).is_some();
    let installed = local::installed(app);
    let situation = Situation {
        gemini_configured: configured,
        gemini_allowed: !session::quota_blocked(app),
        online: !session::net_failed_recently(app) && net::is_online(),
        local_installed: installed,
        auto_switch: s.auto_switch,
    };
    match decide(s.ai_preference, situation) {
        Route::Gemini => session::start(app),
        Route::Local { notice } => {
            local::start(app, true, notice);
            true
        }
        Route::CommandsOnly { notice } if installed => {
            local::start(app, false, notice.filter(|_| configured));
            true
        }
        Route::CommandsOnly { notice } => {
            if let Some(n) = notice.filter(|_| configured) {
                crate::notify(app, n);
            }
            false
        }
    }
}
