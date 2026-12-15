//! Atalho global: toque abre/fecha; segurar ≥ 400 ms funciona como push-to-talk.

use crate::{capsule, AppState};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const HOLD_MS: u64 = 400;

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        // A soltura chega por uma thread própria do plugin: toda transição vai para a thread principal.
        .with_handler(|app, _shortcut, event| {
            let a = app.clone();
            let pressed = event.state() == ShortcutState::Pressed;
            let _ = app.run_on_main_thread(move || if pressed { on_press(&a) } else { on_release(&a) });
        })
        .build()
}

fn on_press(app: &AppHandle) {
    crate::debug::log("atalho: pressionado");
    let state = app.state::<AppState>();
    let mut press = state.press.lock().unwrap();
    if press.is_some() {
        return; // repetição automática do teclado
    }
    let state_now = capsule::current_state(app);
    let was_active = state_now.is_active();
    *press = Some((Instant::now(), was_active));
    drop(press);
    let private = state.settings.lock().unwrap().private_mode;
    if private && state_now == capsule::SphereState::Mascote {
        // Seção 20: o modo privado é desligado pela bandeja ou pelo atalho (segundo toque).
        crate::set_private(app, false);
        capsule::conclude(app);
    } else if !was_active {
        capsule::activate(app);
    }
    // Abrir a conversa leva uns 400 ms nesta mesma thread e a soltura espera na fila: o tempo de
    // "segurar" só conta a partir de agora, senão todo toque rápido parecia push-to-talk e fechava a escuta.
    if let Some(p) = state.press.lock().unwrap().as_mut() {
        p.0 = Instant::now();
    }
}

fn on_release(app: &AppHandle) {
    crate::debug::log("atalho: solto");
    let Some((at, was_active)) = app.state::<AppState>().press.lock().unwrap().take() else { return };
    let held = at.elapsed() >= Duration::from_millis(HOLD_MS);
    if was_active || held {
        capsule::user_end(app);
    }
}

pub fn is_valid(hotkey: &str) -> bool {
    hotkey.parse::<Shortcut>().is_ok()
}

/// Registra o atalho (substituindo o anterior). Erro → mensagem pronta para o usuário.
pub fn register(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    let sc: Shortcut = hotkey.parse().map_err(|_| format!("Atalho inválido: {hotkey}"))?;
    let _ = gs.unregister_all();
    gs.register(sc).map_err(|_| {
        format!("Não consegui registrar o atalho {hotkey}: outro programa já usa. Troque em Configurações > Geral.")
    })
}
