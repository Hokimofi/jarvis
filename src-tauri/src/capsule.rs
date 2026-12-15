//! Ciclo de vida da cápsula: criada ao mostrar, destruída depois de oculta, sem roubar foco.

use crate::mic_level::MicMonitor;
use crate::placement::{self, MonitorInfo};
use crate::AppState;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "capsule";
/// Tempo máximo ouvindo sem encerramento explícito (segurança: o microfone nunca fica aberto esquecido).
pub const LISTEN_TIMEOUT_S: u64 = 20;
/// Duração do fade de saída antes de esconder a janela.
const FADE_MS: u64 = 200;
const CURSOR_MS: u64 = 16; // um quadro a 60 Hz; só emite quando o cursor muda
const MIC_RETRIES: u8 = 3;
const MIC_RETRY_DELAY_MS: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SphereState {
    Oculto,
    Mascote,
    Ouvindo,
    Pensando,
    Falando,
}

impl SphereState {
    pub fn is_active(self) -> bool {
        matches!(self, SphereState::Ouvindo | SphereState::Pensando | SphereState::Falando)
    }
}

/// O microfone só pode continuar aberto ouvindo e fora do modo privado.
pub fn keep_mic(state: SphereState, private: bool) -> bool {
    state == SphereState::Ouvindo && !private
}

pub struct Capsule {
    pub state: SphereState,
    mic: Option<MicMonitor>,
    cursor_run: Option<Arc<AtomicBool>>,
    /// Origem da janela em pixels físicos e escala do monitor.
    origin: (i32, i32, f64),
    /// Motivo curto da última falha do microfone (mostrado na cápsula).
    pub mic_reason: Option<String>,
    /// Reaberturas automáticas do microfone nesta escuta (dispositivo caiu).
    mic_retries: u8,
    /// Identifica o stream atual: erro atrasado de um microfone antigo não fecha o novo.
    mic_gen: u64,
}

impl Default for Capsule {
    fn default() -> Self {
        Capsule { state: SphereState::Oculto, mic: None, cursor_run: None, origin: (0, 0, 1.0), mic_reason: None, mic_retries: 0, mic_gen: 0 }
    }
}

#[derive(Clone, Serialize)]
struct StatePayload {
    state: SphereState,
}
#[derive(Clone, Serialize)]
struct LevelPayload {
    level: f32,
}
/// Cursor relativo à origem da janela da cápsula, em pixels lógicos.
#[derive(Clone, Serialize)]
struct CursorPayload {
    x: f64,
    y: f64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub state: SphereState,
    pub mic_reason: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct MicStatusPayload {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn st(app: &AppHandle) -> tauri::State<'_, AppState> {
    app.state::<AppState>()
}

/// Muda o estado, invalida timers pendentes e avisa a cápsula.
pub(crate) fn set_state(app: &AppHandle, s: SphereState) {
    crate::debug::log(&format!("estado: {s:?}"));
    st(app).capsule.lock().unwrap().state = s;
    st(app).bump_timers();
    let _ = app.emit_to(LABEL, "jarvis://state", StatePayload { state: s });
}

pub fn current_state(app: &AppHandle) -> SphereState {
    st(app).capsule.lock().unwrap().state
}

pub fn snapshot(app: &AppHandle) -> Snapshot {
    let state = st(app);
    let c = state.capsule.lock().unwrap();
    Snapshot { state: c.state, mic_reason: c.mic_reason.clone() }
}

/// Agenda `f` na thread principal **depois** do comando atual. Dentro de um comando síncrono
/// (que já roda na thread principal) `run_on_main_thread` executaria na hora, e criar uma janela
/// ali trava o app no Windows; despachar a partir de outra thread garante o adiamento.
pub fn defer_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        let main = app.clone();
        let _ = app.run_on_main_thread(move || f(&main));
    });
}

/// Executa `f` na thread principal depois de `delay`, só se nenhum outro evento de estado ocorreu nesse meio-tempo.
fn after(app: &AppHandle, delay: Duration, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let generation = st(app).timer_gen();
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        // A geração é conferida já na thread principal, onde todas as transições rodam.
        let main = app.clone();
        let _ = app.run_on_main_thread(move || {
            if st(&main).timer_gen() == generation {
                f(&main);
            }
        });
    });
}

fn monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let primary = app.primary_monitor().ok().flatten().and_then(|m| m.name().cloned());
    app.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m.name().cloned().unwrap_or_else(|| format!("Monitor {}", i + 1));
            let wa = m.work_area();
            MonitorInfo {
                primary: primary.as_deref() == Some(name.as_str()),
                name,
                work_x: wa.position.x,
                work_y: wa.position.y,
                work_w: wa.size.width,
                work_h: wa.size.height,
                scale: m.scale_factor(),
            }
        })
        .collect()
}

pub fn monitor_names(app: &AppHandle) -> Vec<String> {
    monitors(app).into_iter().map(|m| m.name).collect()
}

/// Posiciona e dimensiona a cápsula conforme as configurações (monitor ausente → principal).
pub fn reposition(app: &AppHandle) {
    let Some(win) = app.get_webview_window(LABEL) else { return };
    let s = st(app).settings.lock().unwrap().clone();
    let ms = monitors(app);
    let Some(m) = placement::pick_monitor(&ms, s.monitor.as_deref()) else { return };
    let (x, y) = placement::capsule_position(m, s.corner, s.width, s.height);
    let w = (s.width as f64 * m.scale).round() as u32;
    let h = (s.height as f64 * m.scale).round() as u32;
    let _ = win.set_size(PhysicalSize::new(w, h));
    let _ = win.set_position(PhysicalPosition::new(x, y));
    st(app).capsule.lock().unwrap().origin = (x, y, m.scale);
}

fn ensure_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    let s = st(app).settings.lock().unwrap().clone();
    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("JARVIS")
        .inner_size(s.width as f64, s.height as f64)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()
        .ok()?;
    reposition(app);
    Some(win)
}

pub fn start_cursor(app: &AppHandle) {
    let state = st(app);
    let enabled = state.settings.lock().unwrap().eyes_follow_cursor;
    let mut cap = state.capsule.lock().unwrap();
    if !enabled || cap.cursor_run.is_some() {
        return;
    }
    let run = Arc::new(AtomicBool::new(true));
    cap.cursor_run = Some(run.clone());
    drop(cap);
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last = (i32::MIN, i32::MIN);
        while run.load(Ordering::Relaxed) {
            if let Some((cx, cy)) = cursor_pos()
                && (cx, cy) != last
            {
                last = (cx, cy);
                let (ox, oy, scale) = st(&app).capsule.lock().unwrap().origin;
                let p = CursorPayload { x: (cx - ox) as f64 / scale, y: (cy - oy) as f64 / scale };
                let _ = app.emit_to(LABEL, "jarvis://cursor", p);
            }
            std::thread::sleep(Duration::from_millis(CURSOR_MS));
        }
    });
}

#[cfg(windows)]
fn cursor_pos() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

#[cfg(not(windows))]
fn cursor_pos() -> Option<(i32, i32)> {
    None
}

pub fn stop_cursor(app: &AppHandle) {
    if let Some(run) = st(app).capsule.lock().unwrap().cursor_run.take() {
        run.store(false, Ordering::Relaxed);
    }
}

/// Guarda o estado do microfone: texto completo para o Diagnóstico, curto para a cápsula.
fn set_mic_status(app: &AppHandle, err: Option<&crate::mic_level::MicError>) {
    *st(app).mic_status.lock().unwrap() = err.map(|e| e.to_string()).unwrap_or_else(|| "Funcionando".into());
    let short = err.map(|e| e.short().to_string());
    st(app).capsule.lock().unwrap().mic_reason = short.clone();
    let _ = app.emit_to(LABEL, "jarvis://mic-status", MicStatusPayload { ok: err.is_none(), reason: short });
}

fn start_mic(app: &AppHandle) {
    let private = st(app).settings.lock().unwrap().private_mode;
    if !keep_mic(current_state(app), private) || st(app).capsule.lock().unwrap().mic.is_some() {
        return;
    }
    let a1 = app.clone();
    let a2 = app.clone();
    let generation = {
        let state = st(app);
        let mut c = state.capsule.lock().unwrap();
        c.mic_gen += 1;
        c.mic_gen
    };
    let device = crate::audio::service::effective_input(app);
    let res = MicMonitor::start(
        device.as_deref(),
        move |level| {
            let _ = a1.emit_to(LABEL, "jarvis://mic-level", LevelPayload { level });
        },
        move |e| {
            // Erro do dispositivo (desconectado etc.): registra e fecha na thread principal.
            let main = a2.clone();
            let _ = a2.run_on_main_thread(move || {
                if st(&main).capsule.lock().unwrap().mic_gen != generation {
                    return; // erro de um stream que já foi trocado
                }
                crate::debug::log(&format!("microfone: falha {e}"));
                set_mic_status(&main, Some(&e));
                stop_mic(&main);
                schedule_mic_retry(&main);
            });
        },
    );
    match res {
        Ok(m) => {
            // Abrir pode demorar (Bluetooth, janela a frio): o estado pode ter mudado nesse tempo.
            let private = st(app).settings.lock().unwrap().private_mode;
            if !keep_mic(current_state(app), private) {
                crate::debug::log("microfone: descartado (estado mudou durante a abertura)");
                m.stop();
                return;
            }
            crate::debug::log(&format!("microfone: aberto em {}", device.as_deref().unwrap_or("padrão")));
            st(app).capsule.lock().unwrap().mic = Some(m);
            set_mic_status(app, None);
        }
        Err(e) => {
            crate::debug::log(&format!("microfone: erro {e}"));
            set_mic_status(app, Some(&e));
            // Logo após uma queda o Windows pode ainda não ter outro microfone pronto: tenta de novo.
            if st(app).capsule.lock().unwrap().mic_retries > 0 {
                schedule_mic_retry(app);
            }
        }
    }
}

/// Dispositivo caiu durante a escuta: reabre no que estiver disponível sem fechar a cápsula,
/// até `MIC_RETRIES` vezes por escuta. `start_mic` reconfere estado e modo privado.
fn schedule_mic_retry(app: &AppHandle) {
    let retry = {
        let state = st(app);
        let mut c = state.capsule.lock().unwrap();
        c.mic_retries += 1;
        c.mic_retries <= MIC_RETRIES
    };
    if retry {
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(MIC_RETRY_DELAY_MS));
            let b = a.clone();
            let _ = a.run_on_main_thread(move || start_mic(&b));
        });
    }
}

/// A entrada do JARVIS mudou (comando, queda ou volta do dispositivo): reabre se estiver ouvindo.
pub fn reroute_mic(app: &AppHandle) {
    if st(app).capsule.lock().unwrap().mic.is_some() {
        crate::debug::log("microfone: trocando de dispositivo");
        stop_mic(app);
        start_mic(app);
    }
}

pub fn stop_mic(app: &AppHandle) {
    let m = st(app).capsule.lock().unwrap().mic.take();
    if let Some(m) = m {
        crate::debug::log("microfone: fechado");
        m.stop();
    }
}

fn show(app: &AppHandle, s: SphereState) {
    let Some(win) = ensure_window(app) else { return };
    if !win.is_visible().unwrap_or(false) {
        reposition(app);
        let _ = win.show();
    }
    start_cursor(app);
    set_state(app, s);
}

/// Atalho, bandeja ou segunda instância: mostra a cápsula e começa a ouvir.
pub fn activate(app: &AppHandle) {
    if st(app).settings.lock().unwrap().private_mode {
        show(app, SphereState::Mascote);
        schedule_hide(app);
        return;
    }
    show(app, SphereState::Ouvindo);
    st(app).capsule.lock().unwrap().mic_retries = 0;
    // Um microfone por vez: o detector de ativação para enquanto a esfera escuta.
    crate::voice::session::stop_wake(app);
    // Gemini ou modo local cuidam do microfone, da fala e dos tempos.
    if crate::voice::router::start(app) {
        return;
    }
    start_mic(app);
    after(app, Duration::from_secs(LISTEN_TIMEOUT_S), conclude);
}

/// Aplica na hora mudanças de configuração que afetam uma cápsula já na tela.
pub fn apply_settings_change(app: &AppHandle, prev: &crate::settings::Settings, next: &crate::settings::Settings) {
    let visible = current_state(app) != SphereState::Oculto;
    if prev.wake_enabled != next.wake_enabled || prev.wake_threshold != next.wake_threshold {
        crate::voice::session::stop_wake(app);
        crate::voice::session::refresh_wake(app);
    }
    if visible && prev.eyes_follow_cursor != next.eyes_follow_cursor {
        if next.eyes_follow_cursor { start_cursor(app) } else { stop_cursor(app) }
    }
    if prev.mascot_always_visible != next.mascot_always_visible {
        if next.mascot_always_visible && !visible {
            show_mascot(app);
        } else if !next.mascot_always_visible && current_state(app) == SphereState::Mascote {
            schedule_hide(app);
        }
    }
}

/// Mostra só o mascote (teste de aparência ou mascote sempre visível).
pub fn show_mascot(app: &AppHandle) {
    stop_mic(app);
    show(app, SphereState::Mascote);
    schedule_hide(app);
}

/// Fim da interação: volta ao mascote e some depois do tempo de exibição.
pub fn conclude(app: &AppHandle) {
    stop_mic(app);
    crate::voice::session::stop(app);
    crate::local::session::stop(app);
    if current_state(app) != SphereState::Oculto {
        set_state(app, SphereState::Mascote);
        schedule_hide(app);
    }
    crate::voice::session::refresh_wake(app);
}

/// Soltura do atalho (push-to-talk) ou segundo toque: com voz e ainda ouvindo, encerra só a fala
/// do usuário e espera a resposta; com o JARVIS falando, interrompe e volta a ouvir;
/// em qualquer outro caso encerra tudo.
pub fn user_end(app: &AppHandle) {
    use crate::local::session::Phase;
    match crate::local::session::phase(app) {
        Some(Phase::Listening) => return crate::local::session::end_speech(app),
        Some(Phase::Speaking) => return crate::local::session::interrupt(app),
        Some(Phase::Thinking) => return conclude(app),
        None => {}
    }
    let voice = crate::voice::session::active(app);
    if voice && current_state(app) == SphereState::Ouvindo {
        crate::voice::session::end_speech(app);
    } else if voice && current_state(app) == SphereState::Falando {
        crate::voice::session::interrupt(app); // corta a fala e volta a ouvir
    } else {
        conclude(app);
    }
}

fn schedule_hide(app: &AppHandle) {
    let s = st(app).settings.lock().unwrap().clone();
    if s.mascot_always_visible {
        return;
    }
    after(app, Duration::from_secs(s.display_seconds as u64), hide);
}

/// Esconde (fade), para cursor e microfone e agenda a destruição da janela.
pub fn hide(app: &AppHandle) {
    stop_mic(app);
    stop_cursor(app);
    set_state(app, SphereState::Oculto);
    let destroy_after = st(app).settings.lock().unwrap().destroy_after_seconds as u64;
    after(app, Duration::from_millis(FADE_MS), move |app| {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.hide();
        }
        after(app, Duration::from_secs(destroy_after), |app| {
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.destroy();
            }
        });
    });
}

/// Clique na cápsula (ou Esc quando ela tiver foco): encerra a escuta ou esconde.
pub fn dismiss(app: &AppHandle) {
    if current_state(app).is_active() {
        conclude(app);
    } else {
        hide(app);
    }
}

pub fn is_alive(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mic_only_while_listening_and_not_private() {
        assert!(keep_mic(SphereState::Ouvindo, false));
        assert!(!keep_mic(SphereState::Ouvindo, true));
        assert!(!keep_mic(SphereState::Mascote, false));
        assert!(!keep_mic(SphereState::Oculto, false));
        assert!(!keep_mic(SphereState::Pensando, false));
    }
}
