pub mod audio;
pub mod voice;
pub mod local;
pub mod memory;
pub mod prompt;
pub mod projects;
#[cfg(windows)]
pub mod assist;
pub mod pc;
pub mod checkup;
pub mod weather;
pub mod downloads;
pub mod modes;
pub mod claude_usage;
pub mod cliphistory;
pub mod media;
pub mod reminders;
pub mod screen;
#[cfg(windows)]
pub mod daemons;
pub mod capsule;
pub mod debug;
pub mod diagnostics;
pub mod hotkey;
pub mod mic_level;
pub mod placement;
pub mod settings;
pub mod tray;

use settings::Settings;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use tauri::menu::CheckMenuItem;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;

pub struct AppState {
    pub settings: Mutex<Settings>,
    pub config_dir: PathBuf,
    pub capsule: Mutex<capsule::Capsule>,
    pub hotkey_error: Mutex<Option<String>>,
    pub mic_status: Mutex<String>,
    pub press: Mutex<Option<(Instant, bool)>>,
    pub private_item: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
    pub audio: audio::service::AudioService,
    pub voice: Mutex<voice::session::Voice>,
    pub local: Mutex<local::session::LocalVoice>,
    pub prompt: Mutex<prompt::service::PromptState>,
    timers: AtomicU64,
}

impl AppState {
    pub fn timer_gen(&self) -> u64 {
        self.timers.load(Ordering::SeqCst)
    }
    pub fn bump_timers(&self) {
        self.timers.fetch_add(1, Ordering::SeqCst);
    }
}

/// Argumento de linha de comando que abre as Configurações (atalho do menu Iniciar, segunda instância).
pub const ARG_SETTINGS: &str = "--configuracoes";

pub fn wants_settings(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| a == ARG_SETTINGS)
}

const SETTINGS_TABS: [&str; 10] =
    ["geral", "aparencia", "audio", "voz", "ia", "prompt", "projetos", "privacidade", "permissoes", "diagnostico"];

/// Abre (ou traz à frente) a janela de Configurações; ela é destruída ao fechar.
pub fn open_settings(app: &AppHandle, tab: &str) {
    let tab = if SETTINGS_TABS.contains(&tab) { tab } else { "geral" };
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.eval(format!("location.hash = '{tab}'"));
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App(format!("settings.html#{tab}").into()))
        .title("JARVIS — Configurações")
        .inner_size(720.0, 520.0)
        .min_inner_size(600.0, 420.0)
        .center()
        .build();
}

/// Liga/desliga o modo privado: microfone fechado na hora e persistência imediata.
pub fn set_private(app: &AppHandle, enabled: bool) {
    let state = app.state::<AppState>();
    let s = {
        let mut s = state.settings.lock().unwrap();
        s.private_mode = enabled;
        s.clone()
    };
    let _ = settings::save(&state.config_dir, &s);
    if enabled && capsule::current_state(app).is_active() {
        capsule::conclude(app);
    }
    // Modo privado desliga também a sessão de voz e o detector de ativação (seção 20).
    voice::session::stop(app);
    local::session::stop(app);
    voice::session::refresh_wake(app);
    if let Some(item) = state.private_item.lock().unwrap().as_ref() {
        let _ = item.set_checked(enabled);
    }
    let _ = app.emit("jarvis://settings", &s);
}

pub(crate) fn notify(app: &AppHandle, body: &str) {
    let _ = app.notification().builder().title("JARVIS").body(body).show();
}

fn apply_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let al = app.autolaunch();
    if al.is_enabled().unwrap_or(false) == enabled {
        return Ok(());
    }
    let r = if enabled { al.enable() } else { al.disable() };
    r.map_err(|e| format!("Não consegui alterar o início com o Windows: {e}"))
}

#[tauri::command]
fn get_settings(state: tauri::State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(app: AppHandle, state: tauri::State<'_, AppState>, settings: Settings) -> Result<Settings, String> {
    debug::log(&format!("save_settings: atalho {}", settings.hotkey));
    let mut next = settings.sanitized();
    let prev = state.settings.lock().unwrap().clone();
    // O modo privado só muda pelo comando próprio, nunca por um salvamento genérico.
    next.private_mode = prev.private_mode;
    let mut error = None;
    // Também tenta de novo o mesmo atalho se ele estava em conflito (o outro programa pode ter fechado).
    let hotkey_failed = state.hotkey_error.lock().unwrap().is_some();
    if next.hotkey != prev.hotkey || hotkey_failed {
        if let Err(e) = hotkey::register(&app, &next.hotkey) {
            if !hotkey_failed {
                let _ = hotkey::register(&app, &prev.hotkey);
            }
            next.hotkey = prev.hotkey.clone();
            error = Some(e);
        } else {
            *state.hotkey_error.lock().unwrap() = None;
        }
    }
    if next.autostart != prev.autostart
        && let Err(e) = apply_autostart(&app, next.autostart)
    {
        next.autostart = prev.autostart;
        error = Some(e);
    }
    settings::save(&state.config_dir, &next).map_err(|e| format!("Não consegui salvar as configurações: {e}"))?;
    *state.settings.lock().unwrap() = next.clone();
    capsule::reposition(&app);
    let (p, n) = (prev.clone(), next.clone());
    capsule::defer_main(&app, move |a| capsule::apply_settings_change(a, &p, &n));
    let _ = app.emit("jarvis://settings", &next);
    match error {
        Some(e) => Err(e),
        None => Ok(next),
    }
}

#[tauri::command]
fn set_private_mode(app: AppHandle, enabled: bool) {
    set_private(&app, enabled);
}

#[tauri::command]
fn capsule_dismiss(app: AppHandle) {
    capsule::dismiss(&app);
}

#[tauri::command]
fn capsule_state(app: AppHandle) -> capsule::Snapshot {
    capsule::snapshot(&app)
}

/// Criar a janela dentro de um comando síncrono trava o app no Windows: adia para a thread principal.
#[tauri::command]
fn show_capsule(app: AppHandle) {
    capsule::defer_main(&app, capsule::show_mascot);
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<String> {
    capsule::monitor_names(&app)
}

#[tauri::command]
fn hotkey_status(state: tauri::State<'_, AppState>) -> Option<String> {
    state.hotkey_error.lock().unwrap().clone()
}

#[tauri::command]
async fn audio_inventory(app: AppHandle) -> Result<audio::service::AudioView, String> {
    tauri::async_runtime::spawn_blocking(move || audio::service::inventory(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn audio_command(app: AppHandle, text: String) -> Result<audio::executor::Outcome, String> {
    tauri::async_runtime::spawn_blocking(move || audio::service::run_text(&app, &text)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn audio_run(app: AppHandle, command: audio::command::AudioCommand) -> Result<audio::executor::Outcome, String> {
    tauri::async_runtime::spawn_blocking(move || audio::service::run(&app, &command)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn audio_set_prefs(app: AppHandle, patch: audio::service::PrefsPatch) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || audio::service::set_prefs(&app, patch)).await.map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct ProjectView {
    name: String,
    status: projects::Status,
}

#[tauri::command]
async fn checkup_run(app: AppHandle) -> Result<Vec<checkup::Item>, String> {
    tauri::async_runtime::spawn_blocking(move || checkup::run(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn claude_usage_status(app: AppHandle) -> String {
    let dir = app.state::<AppState>().config_dir.clone();
    claude_usage::describe(claude_usage::read(&dir), claude_usage::now_epoch())
}

/// Cria o script e copia o pedido que o Davi cola no Claude para ligar o monitor.
#[tauri::command]
fn claude_usage_prepare(app: AppHandle) -> Result<(), String> {
    let dir = app.state::<AppState>().config_dir.clone();
    prompt::clipboard::set_text(&claude_usage::prepare(&dir)?)
}

#[tauri::command]
fn project_list(app: AppHandle) -> Result<Vec<String>, String> {
    Ok(projects::list(&assist::projects_root(&app)?))
}

fn project_path(app: &AppHandle, name: &str) -> Result<std::path::PathBuf, String> {
    let root = assist::projects_root(app)?;
    if !projects::list(&root).iter().any(|n| n == name) {
        return Err("Projeto não encontrado.".into());
    }
    Ok(root.join(name))
}

#[tauri::command]
async fn project_status(app: AppHandle, name: String) -> Result<ProjectView, String> {
    let dir = project_path(&app, &name)?;
    let status = tauri::async_runtime::spawn_blocking(move || projects::status(&dir)).await.map_err(|e| e.to_string())?;
    Ok(ProjectView { name, status })
}

#[tauri::command]
fn project_open(app: AppHandle, name: String) -> Result<(), String> {
    assist::open_dir(&project_path(&app, &name)?)
}

#[tauri::command]
async fn prompt_view(app: AppHandle) -> Result<prompt::service::View, String> {
    tauri::async_runtime::spawn_blocking(move || prompt::service::view(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn prompt_action(app: AppHandle, action: String, text: String) -> Result<String, String> {
    let r = tauri::async_runtime::spawn_blocking(move || prompt::service::tool(&app, &action, &text, ""))
        .await
        .map_err(|e| e.to_string())?;
    if r.ok { Ok(r.message) } else { Err(r.message) }
}

#[tauri::command]
fn prompt_set_output(app: AppHandle, text: String) {
    prompt::service::set_output(&app, &text)
}

#[tauri::command]
fn prompt_read(app: AppHandle, name: String) -> Result<String, String> {
    prompt::service::folder(&app)?.read_prompt(&name)
}

#[tauri::command]
fn prompt_save_text(app: AppHandle, title: String, text: String) -> Result<(), String> {
    prompt::service::folder(&app)?.write_new("Prompts", &title, "md", &text).map(|_| ())
}

#[tauri::command]
fn prompt_copy_text(text: String) -> Result<(), String> {
    prompt::clipboard::set_text(&text)
}

#[tauri::command]
fn prompt_open_folder(app: AppHandle) -> Result<(), String> {
    let f = prompt::service::folder(&app)?;
    std::process::Command::new("explorer.exe").arg(f.root()).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ai_status(app: AppHandle) -> Result<local::commands::AiStatus, String> {
    tauri::async_runtime::spawn_blocking(move || local::commands::status(&app)).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_install(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || local::commands::install_local(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn local_test_voice(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || local::commands::test_voice(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn voice_status(app: AppHandle) -> voice::commands::VoiceStatus {
    voice::commands::status(&app)
}

#[tauri::command]
fn voice_set_key(key: String) -> Result<String, String> {
    voice::commands::set_key(&key)
}

#[tauri::command]
fn voice_delete_key() -> Result<(), String> {
    voice::secret::delete(voice::secret::GEMINI_TARGET)
}

#[tauri::command]
async fn voice_list_models() -> Result<Vec<voice::gemini::LiveModel>, String> {
    tauri::async_runtime::spawn_blocking(voice::commands::list_models).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn voice_test(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || voice_test_blocking(&app)).await.map_err(|e| e.to_string())?
}

fn voice_test_blocking(app: &AppHandle) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let a = app.clone();
    // A cápsula é criada na thread principal, fora deste comando síncrono.
    std::thread::spawn(move || {
        let b = a.clone();
        let _ = a.run_on_main_thread(move || {
            let _ = tx.send(voice::session::start_test(&b));
        });
    });
    rx.recv_timeout(std::time::Duration::from_secs(10)).map_err(|_| "A cápsula não respondeu.".to_string())?
}

#[tauri::command]
async fn wake_download(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || voice::commands::download_wake(&app)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn wake_calibrate(app: AppHandle, seconds: u64) -> Result<f32, String> {
    tauri::async_runtime::spawn_blocking(move || voice::commands::calibrate(&app, seconds)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_diagnostics(app: AppHandle) -> Result<diagnostics::Diagnostics, String> {
    let (processes, total, cpu) =
        tauri::async_runtime::spawn_blocking(|| diagnostics::measure(std::time::Duration::from_secs(1)))
            .await
            .map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let hotkey = match state.hotkey_error.lock().unwrap().as_ref() {
        Some(e) => e.clone(),
        None => format!("{} (ativo)", s.hotkey),
    };
    let mic = if s.private_mode { "Desligado (modo privado)".into() } else { state.mic_status.lock().unwrap().clone() };
    Ok(diagnostics::Diagnostics {
        processes,
        total_private_mb: total,
        cpu_percent: cpu,
        capsule_alive: capsule::is_alive(&app),
        mic,
        hotkey,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if wants_settings(&argv) {
                open_settings(app, "geral");
            } else {
                capsule::activate(app);
            }
        }))
        .plugin(hotkey::plugin())
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dir = app.path().config_dir()?.join("JARVIS");
            let (mut s, bad) = settings::load_report(&dir);
            let (audio_prefs, audio_bad) = audio::prefs::load_report(&dir);
            let watch_now = audio_prefs.needs_watch();
            app.manage(AppState {
                audio: audio::service::AudioService::new(dir.clone(), audio_prefs),
                voice: Mutex::new(voice::session::Voice::default()),
                local: Mutex::new(local::session::LocalVoice::default()),
                prompt: Mutex::new(prompt::service::PromptState::default()),
                settings: Mutex::new(s.clone()),
                config_dir: dir,
                capsule: Mutex::new(capsule::Capsule::default()),
                hotkey_error: Mutex::new(None),
                mic_status: Mutex::new("Ainda não verificado".into()),
                press: Mutex::new(None),
                private_item: Mutex::new(None),
                timers: AtomicU64::new(0),
            });
            let handle = app.handle().clone();
            if bad {
                notify(&handle, "Configurações inválidas: os campos com problema voltaram ao padrão (cópia em settings.corrompido.json).");
            }
            if audio_bad {
                notify(&handle, "Preferências de áudio inválidas: os campos com problema voltaram ao padrão (cópia em audio.corrompido.json).");
            }
            if watch_now {
                // Rota só-JARVIS ou padrão definido por ele: vigiar desconexões desde o início.
                let h = handle.clone();
                std::thread::spawn(move || audio::service::ensure_watch(&h));
            }
            if !hotkey::is_valid(&s.hotkey) {
                s.hotkey = settings::DEFAULT_HOTKEY.into();
                *handle.state::<AppState>().settings.lock().unwrap() = s.clone();
                let _ = settings::save(&handle.state::<AppState>().config_dir, &s);
                notify(&handle, "Atalho inválido nas configurações; voltei para Ctrl+Alt+J.");
            }
            tray::build(&handle)?;
            voice::session::refresh_wake(&handle);
            daemons::start(&handle);
            // Primeira vez: abre o diagnóstico, que serve de passo a passo inicial.
            let first = {
                let state = handle.state::<AppState>();
                let mut s = state.settings.lock().unwrap();
                let first = !s.welcomed && voice::secret::get(voice::secret::GEMINI_TARGET).is_none();
                if !s.welcomed {
                    s.welcomed = true;
                    let _ = settings::save(&state.config_dir, &s);
                }
                first
            };
            if first {
                open_settings(&handle, "diagnostico");
            }
            if let Err(e) = hotkey::register(&handle, &s.hotkey) {
                *handle.state::<AppState>().hotkey_error.lock().unwrap() = Some(e.clone());
                notify(&handle, &e);
            }
            let _ = apply_autostart(&handle, s.autostart);
            if s.mascot_always_visible {
                capsule::show_mascot(&handle);
            }
            if wants_settings(&std::env::args().collect::<Vec<_>>()) {
                open_settings(&handle, "geral");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            set_private_mode,
            capsule_dismiss,
            capsule_state,
            show_capsule,
            list_monitors,
            hotkey_status,
            get_diagnostics,
            audio_inventory,
            audio_command,
            audio_run,
            audio_set_prefs,
            voice_status,
            voice_set_key,
            voice_delete_key,
            voice_list_models,
            voice_test,
            wake_download,
            wake_calibrate,
            ai_status,
            local_install,
            local_test_voice,
            prompt_view,
            prompt_action,
            prompt_set_output,
            prompt_read,
            prompt_save_text,
            prompt_copy_text,
            prompt_open_folder,
            checkup_run,
            claude_usage_status,
            claude_usage_prepare,
            project_list,
            project_status,
            project_open
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o JARVIS");

    app.run(|app, event| {
        if let RunEvent::ExitRequested { code, api, .. } = event {
            // Fechar janelas não encerra o JARVIS; só "Sair" na bandeja.
            if code.is_none() {
                api.prevent_exit();
            } else {
                capsule::stop_mic(app);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_argument() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wants_settings(&a(&["jarvis.exe", "--configuracoes"])));
        assert!(!wants_settings(&a(&["jarvis.exe"])));
        assert!(!wants_settings(&a(&["--configuracoes"])), "argv[0] é o executável, não um argumento");
    }
}

#[cfg(test)]
mod tab_tests {
    /// Toda aba da interface precisa estar na lista, senão abrir por código cai em "Geral".
    #[test]
    fn abas_da_interface_podem_ser_abertas() {
        let ui = include_str!("../../src/settings/Settings.svelte");
        let start = ui.find("const TABS = [").expect("TABS");
        let block = &ui[start..start + ui[start..].find("] as const").expect("fim")];
        let ids: Vec<&str> = block.split("[\"").skip(1).filter_map(|p| p.split('"').next()).collect();
        assert!(ids.len() >= 10, "{ids:?}");
        for id in ids {
            assert!(super::SETTINGS_TABS.contains(&id), "aba {id} fora da lista");
        }
    }
}
