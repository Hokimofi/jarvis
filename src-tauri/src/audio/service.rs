//! Ligação do áudio com o app: estado, comandos Tauri, vigilância e fallback.

use super::command::{parse, AudioCommand};
use super::executor::{execute, AppSession, AudioBackend, Outcome};
use super::fallback::{owned_action, pick_fallback, OwnedAction};
use super::model::{echo_risk, Endpoint, Flow};
use super::prefs::{self, Alias, AudioPrefs, DefaultsSnapshot};
use super::win::WinBackend;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

pub const EV_DEVICES: &str = "jarvis://audio-devices";

/// Último estado visto: dispositivos ativos e padrões do Windows.
type Baseline = (HashSet<String>, DefaultsSnapshot);

pub struct AudioService {
    pub prefs: Mutex<AudioPrefs>,
    dir: PathBuf,
    ops: Mutex<()>,
    watching: AtomicBool,
    last: Mutex<Option<Baseline>>,
}

impl AudioService {
    pub fn new(dir: PathBuf, prefs: AudioPrefs) -> Self {
        Self {
            prefs: Mutex::new(prefs),
            dir,
            ops: Mutex::new(()),
            watching: AtomicBool::new(false),
            last: Mutex::new(None),
        }
    }

    fn store(&self, p: AudioPrefs) {
        if let Err(e) = prefs::save(&self.dir, &p) {
            crate::debug::log(&format!("audio.json: falha ao gravar: {e}"));
        }
        *self.prefs.lock().unwrap() = p;
    }
}

fn svc(app: &AppHandle) -> &AudioService {
    &app.state::<crate::AppState>().inner().audio
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointView {
    #[serde(flatten)]
    pub ep: Endpoint,
    pub kind: &'static str,
    pub state_label: &'static str,
    pub aliases: Vec<String>,
    pub jarvis: bool,
    pub fallback: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AudioView {
    pub outputs: Vec<EndpointView>,
    pub inputs: Vec<EndpointView>,
    pub sessions: Vec<AppSession>,
    pub volume: Option<f32>,
    pub muted: bool,
    pub mic_volume: Option<f32>,
    pub max_volume: u8,
    pub reduce_to: u8,
    pub change_comms: bool,
    pub aliases: Vec<Alias>,
    pub fallback_render: Vec<String>,
    pub fallback_capture: Vec<String>,
    pub can_restore: bool,
    pub can_restore_volume: bool,
    pub echo_warning: bool,
    pub error: Option<String>,
}

/// Campos editáveis pela aba Áudio.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefsPatch {
    pub aliases: Vec<Alias>,
    pub fallback_render: Vec<String>,
    pub fallback_capture: Vec<String>,
    pub max_volume: u8,
    pub reduce_to: u8,
    pub change_comms: bool,
}

fn view(ep: &Endpoint, p: &AudioPrefs) -> EndpointView {
    EndpointView {
        kind: ep.kind_label(),
        state_label: ep.state_label(),
        aliases: p.aliases.iter().filter(|a| a.endpoint_id == ep.id).map(|a| a.name.clone()).collect(),
        jarvis: p.jarvis_route(ep.flow) == Some(&ep.id),
        fallback: p.fallbacks(ep.flow).contains(&ep.id),
        ep: ep.clone(),
    }
}

fn default_of(eps: &[Endpoint], flow: Flow) -> Option<&Endpoint> {
    eps.iter().find(|e| e.flow == flow && e.default_console)
}

pub fn inventory(app: &AppHandle) -> AudioView {
    ensure_watch(app);
    let p = svc(app).prefs.lock().unwrap().clone();
    let mut be = match WinBackend::new() {
        Ok(b) => b,
        Err(e) => return AudioView { error: Some(e), ..Default::default() },
    };
    let eps = match be.endpoints() {
        Ok(v) => v,
        Err(e) => return AudioView { error: Some(e), ..Default::default() },
    };
    let out = default_of(&eps, Flow::Render).cloned();
    let inp = default_of(&eps, Flow::Capture).cloned();
    let (volume, muted) = out.as_ref().and_then(|o| be.volume(&o.id).ok()).map_or((None, false), |(v, m)| (Some(v), m));
    let mic_volume = inp.as_ref().and_then(|i| be.volume(&i.id).ok()).map(|v| v.0);
    let shown = |flow: Flow| eps.iter().filter(|e| e.flow == flow && e.is_usable()).map(|e| view(e, &p)).collect();
    AudioView {
        outputs: shown(Flow::Render),
        inputs: shown(Flow::Capture),
        sessions: be.sessions().unwrap_or_default(),
        volume,
        muted,
        mic_volume,
        max_volume: p.max_volume,
        reduce_to: p.reduce_to,
        change_comms: p.change_comms,
        aliases: p.aliases.clone(),
        fallback_render: p.fallback_render.clone(),
        fallback_capture: p.fallback_capture.clone(),
        can_restore: !p.history.is_empty(),
        can_restore_volume: !p.journal.is_empty(),
        echo_warning: matches!((&out, &inp), (Some(o), Some(i)) if echo_risk(o, i)),
        error: None,
    }
}

pub fn run_text(app: &AppHandle, text: &str) -> Outcome {
    match parse(text) {
        Some(cmd) => run(app, &cmd),
        None => Outcome {
            ok: false,
            message: "Não entendi esse comando de áudio. Exemplos: \"volume 40%\", \"usa a caixa\", \"volta pro fone\", \"silencia o Spotify\", \"quais saídas estão disponíveis?\".".into(),
            choices: vec![],
        },
    }
}

pub fn run(app: &AppHandle, cmd: &AudioCommand) -> Outcome {
    ensure_watch(app);
    let s = svc(app);
    let _op = s.ops.lock().unwrap();
    let before = s.prefs.lock().unwrap().clone();
    let mut p = before.clone();
    let out = match WinBackend::new() {
        Ok(mut be) => execute(cmd, &mut be, &mut p),
        Err(e) => Outcome { ok: false, message: format!("Áudio do Windows indisponível: {e}"), choices: vec![] },
    };
    // O que o próprio comando mudou vira a nova linha de base: a vigilância não repete em
    // notificação o que a resposta já disse, nem trata a troca do JARVIS como troca manual.
    if let Ok(mut be) = WinBackend::new()
        && let Ok(eps) = be.endpoints()
    {
        *s.last.lock().unwrap() = Some(baseline(&eps));
    }
    if p != before {
        let reroute = p.jarvis_input != before.jarvis_input;
        s.store(p);
        if reroute {
            reroute_mic(app);
        }
    }
    crate::debug::log(&format!("audio: {cmd:?} → ok={} {}", out.ok, out.message));
    let _ = app.emit_to("settings", EV_DEVICES, ());
    out
}

pub fn set_prefs(app: &AppHandle, patch: PrefsPatch) {
    let s = svc(app);
    let _op = s.ops.lock().unwrap();
    let mut p = s.prefs.lock().unwrap().clone();
    p.aliases = patch.aliases;
    p.fallback_render = patch.fallback_render;
    p.fallback_capture = patch.fallback_capture;
    p.max_volume = patch.max_volume;
    p.reduce_to = patch.reduce_to;
    p.change_comms = patch.change_comms;
    s.store(p.sanitized());
}

/// Entrada que o JARVIS deve abrir agora: a escolhida, ou a alternativa se ela caiu.
/// `None` = padrão do Windows (sem custo de enumeração quando nada foi escolhido).
pub fn effective_input(app: &AppHandle) -> Option<String> {
    let p = svc(app).prefs.lock().unwrap().clone();
    let wanted = p.jarvis_input.clone()?;
    let eps = WinBackend::new().and_then(|mut b| b.endpoints()).ok()?;
    if eps.iter().any(|e| e.id == wanted && e.is_active()) {
        return Some(wanted);
    }
    pick_fallback(Flow::Capture, &wanted, &eps, &p)
}

/// Saída da voz do JARVIS agora: a escolhida, ou a alternativa se ela caiu; `None` = padrão.
pub fn effective_output(app: &AppHandle) -> Option<String> {
    let p = svc(app).prefs.lock().unwrap().clone();
    let wanted = p.jarvis_output.clone()?;
    let eps = WinBackend::new().and_then(|mut b| b.endpoints()).ok()?;
    if eps.iter().any(|e| e.id == wanted && e.is_active()) {
        return Some(wanted);
    }
    pick_fallback(Flow::Render, &wanted, &eps, &p)
}

/// Saída e entrada da conversa e se há risco de eco entre elas (caixa de som + microfone aberto).
pub fn voice_route(app: &AppHandle) -> (Option<String>, Option<String>, bool) {
    let out = effective_output(app);
    let inp = effective_input(app);
    let echo = WinBackend::new()
        .and_then(|mut b| b.endpoints())
        .map(|eps| {
            let pick = |id: &Option<String>, flow| {
                id.as_ref()
                    .and_then(|id| eps.iter().find(|e| &e.id == id))
                    .or_else(|| eps.iter().find(|e| e.flow == flow && e.default_console))
            };
            matches!((pick(&out, Flow::Render), pick(&inp, Flow::Capture)), (Some(o), Some(i)) if echo_risk(o, i))
        })
        .unwrap_or(false);
    (out, inp, echo)
}

fn reroute_mic(app: &AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || crate::capsule::reroute_mic(&a));
}

/// Liga a vigilância de dispositivos uma única vez (primeiro uso de áudio ou rotas salvas).
pub fn ensure_watch(app: &AppHandle) {
    let s = svc(app);
    if s.watching.swap(true, Ordering::SeqCst) {
        return;
    }
    let a = app.clone();
    match super::watch::start(move || on_devices_changed(&a)) {
        Ok(()) => {
            crate::debug::log("audio: vigilância ligada");
            check_fallbacks(app); // linha de base
        }
        Err(e) => {
            crate::debug::log(&format!("audio: vigilância indisponível: {e}"));
            s.watching.store(false, Ordering::SeqCst);
        }
    }
}

fn on_devices_changed(app: &AppHandle) {
    let _ = app.emit_to("settings", EV_DEVICES, ());
    check_fallbacks(app);
}

fn name_of(eps: &[Endpoint], id: &str) -> String {
    eps.iter().find(|e| e.id == id).map(|e| e.short_name().to_string()).unwrap_or_else(|| "O dispositivo".into())
}

fn baseline(eps: &[Endpoint]) -> Baseline {
    let pick = |flow, comms: bool| {
        eps.iter().find(|e| e.flow == flow && if comms { e.default_comms } else { e.default_console }).map(|e| e.id.clone())
    };
    (
        eps.iter().filter(|e| e.is_active()).map(|e| e.id.clone()).collect(),
        DefaultsSnapshot {
            render_console: pick(Flow::Render, false),
            render_comms: pick(Flow::Render, true),
            capture_console: pick(Flow::Capture, false),
            capture_comms: pick(Flow::Capture, true),
        },
    )
}

/// Reage a mudanças feitas fora do JARVIS: rota do JARVIS que caiu e padrões que ele definiu.
fn check_fallbacks(app: &AppHandle) {
    let s = svc(app);
    let _op = s.ops.lock().unwrap();
    let Ok(mut be) = WinBackend::new() else { return };
    let Ok(eps) = be.endpoints() else { return };
    let now = baseline(&eps);
    let Some((prev_active, prev_defaults)) = s.last.lock().unwrap().replace(now.clone()) else {
        return;
    };
    let active = now.0;
    let lost = |id: &String| prev_active.contains(id) && !active.contains(id);
    let back = |id: &String| !prev_active.contains(id) && active.contains(id);
    let mut p = s.prefs.lock().unwrap().clone();
    let before = p.clone();
    let mut messages = Vec::new();

    if let Some(id) = p.jarvis_input.clone() {
        if lost(&id) {
            let fb = pick_fallback(Flow::Capture, &id, &eps, &p);
            let to = fb.as_deref().map(|f| name_of(&eps, f)).unwrap_or_else(|| "microfone padrão do Windows".into());
            messages.push(format!("{} desconectou. Vou ouvir pelo {to} até ele voltar.", name_of(&eps, &id)));
            reroute_mic(app);
        } else if back(&id) {
            reroute_mic(app);
        }
    }
    if let Some(id) = p.jarvis_output.clone()
        && lost(&id)
    {
        let fb = pick_fallback(Flow::Render, &id, &eps, &p);
        let to = fb.as_deref().map(|f| name_of(&eps, f)).unwrap_or_else(|| "saída padrão do Windows".into());
        messages.push(format!("{} desconectou. Quando eu falar, a voz vai para {to} até ele voltar.", name_of(&eps, &id)));
    }
    for flow in [Flow::Render, Flow::Capture] {
        let Some(id) = p.owned(flow).cloned() else { continue };
        let prev_default = match flow {
            Flow::Render => prev_defaults.render_console.as_deref(),
            Flow::Capture => prev_defaults.capture_console.as_deref(),
        };
        match owned_action(&id, prev_default, lost(&id)) {
            OwnedAction::Keep => {}
            OwnedAction::Clear => p.set_owned(flow, None),
            OwnedAction::Fallback => {
                let current = default_of(&eps, flow).map(|e| e.id.clone());
                match pick_fallback(flow, &id, &eps, &p) {
                    Some(fb) if Some(&fb) != current.as_ref() => {
                        let ok = be.set_default(&fb, true, p.change_comms).is_ok()
                            && be.endpoints().is_ok_and(|v| v.iter().any(|e| e.id == fb && e.default_console));
                        if ok {
                            messages.push(format!("{} desconectou; o som voltou para {}.", name_of(&eps, &id), name_of(&eps, &fb)));
                            p.set_owned(flow, Some(fb));
                            if let Ok(v) = be.endpoints() {
                                *s.last.lock().unwrap() = Some(baseline(&v));
                            }
                        } else {
                            messages.push(format!("{} desconectou e não consegui trocar para {}.", name_of(&eps, &id), name_of(&eps, &fb)));
                            p.set_owned(flow, None);
                        }
                    }
                    _ => {
                        if let Some(c) = current {
                            messages.push(format!("{} desconectou; o Windows passou para {}.", name_of(&eps, &id), name_of(&eps, &c)));
                        }
                        p.set_owned(flow, None);
                    }
                }
            }
        }
    }
    if p != before {
        s.store(p);
    }
    for m in messages {
        crate::debug::log(&format!("audio: {m}"));
        crate::notify(app, &m);
    }
}
