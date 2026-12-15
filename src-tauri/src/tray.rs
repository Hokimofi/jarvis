//! Ícone da bandeja e menu (seção 20 da especificação).

use crate::{capsule, open_settings, set_private, AppState};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let private = app.state::<AppState>().settings.lock().unwrap().private_mode;
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let open = item("open", "Abrir JARVIS")?;
    let settings = item("settings", "Configurações")?;
    let audio = item("audio", "Áudio")?;
    let perms = item("permissoes", "Permissões")?;
    let privacy = item("privacidade", "Privacidade")?;
    let modes = item("modos", "Modos")?;
    let diag = item("diagnostico", "Diagnóstico")?;
    let private_item = CheckMenuItem::with_id(app, "private", "Modo privado", true, private, None::<&str>)?;
    let quit = item("quit", "Sair")?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&open, &settings, &audio, &perms, &privacy, &modes, &diag, &sep1, &private_item, &sep2, &quit],
    )?;
    *app.state::<AppState>().private_item.lock().unwrap() = Some(private_item);

    TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().cloned().expect("ícone do app"))
        .tooltip("JARVIS")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "open" => capsule::activate(app),
            "settings" => open_settings(app, "geral"),
            "audio" | "permissoes" | "privacidade" | "modos" | "diagnostico" => open_settings(app, ev.id().as_ref()),
            "private" => {
                let now = !app.state::<AppState>().settings.lock().unwrap().private_mode;
                set_private(app, now);
            }
            "quit" => {
                capsule::stop_mic(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                capsule::activate(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}
