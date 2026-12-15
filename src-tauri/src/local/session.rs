//! Conversa 100% local: microfone → fim de fala → whisper → comando direto (Camada 1) ou Qwen → Piper.
//! Uma thread por conversa faz tudo em sequência; os comandos do usuário chegam por `Control`.
//! Os servidores locais sobem só quando usados e fecham após ociosidade.

use super::runtime::{Running, IDLE};
use super::{llm, manifest, servers, stt, tts};
use crate::capsule::{self, SphereState};
use crate::voice::player::Player;
use crate::voice::resample::{f32_to_pcm16, Resampler};
use crate::AppState;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const RATE: u32 = 16_000;
const BLOCK: usize = 1600; // 100 ms
const SPEECH_LEVEL: f32 = 0.50;
const NO_SPEECH: Duration = Duration::from_secs(10);
const MAX_LISTEN: Duration = Duration::from_secs(30);
const HISTORY_MAX: usize = 10;
const HISTORY_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub struct Control {
    end: AtomicBool,
    cut: AtomicBool,
    stop: AtomicBool,
}

#[derive(Default)]
struct Servers {
    llama: Option<Running>,
    reaper: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Listening,
    Thinking,
    Speaking,
}

#[derive(Default)]
pub struct LocalVoice {
    current: Option<(Arc<Control>, Phase)>,
    history: Vec<(Instant, llm::Turn)>,
    servers: Arc<Mutex<Servers>>,
}

fn lv(app: &AppHandle) -> std::sync::MutexGuard<'_, LocalVoice> {
    app.state::<AppState>().inner().local.lock().unwrap()
}

pub fn installed(app: &AppHandle) -> bool {
    manifest::missing(&manifest::local_dir(&app.state::<AppState>().config_dir)).is_empty()
}

pub fn active(app: &AppHandle) -> bool {
    lv(app).current.is_some()
}

pub fn phase(app: &AppHandle) -> Option<Phase> {
    lv(app).current.as_ref().map(|c| c.1)
}

fn signal(app: &AppHandle, f: impl FnOnce(&Control)) {
    if let Some((c, _)) = lv(app).current.as_ref() {
        f(c);
    }
}

pub fn end_speech(app: &AppHandle) {
    signal(app, |c| c.end.store(true, Ordering::SeqCst));
}

/// Atalho durante a fala: corta e volta a ouvir.
pub fn interrupt(app: &AppHandle) {
    signal(app, |c| c.cut.store(true, Ordering::SeqCst));
}

pub fn stop(app: &AppHandle) {
    if let Some((c, _)) = lv(app).current.take() {
        c.stop.store(true, Ordering::SeqCst);
    }
}

/// Junta pedaços da mesma fala (o Gemini manda em partes) e guarda só os últimos turnos, em memória.
fn push_history(h: &mut Vec<(Instant, llm::Turn)>, now: Instant, role: &'static str, text: &str) {
    h.retain(|(t, _)| now.duration_since(*t) < HISTORY_TTL);
    match h.last_mut() {
        Some((t, last)) if last.role == role => {
            last.content.push_str(text);
            *t = now;
        }
        _ => h.push((now, llm::Turn { role, content: text.trim_start().to_string() })),
    }
    let excess = h.len().saturating_sub(HISTORY_MAX);
    h.drain(..excess);
}

/// `role`: "user" ou "assistant".
pub fn remember(app: &AppHandle, role: &'static str, text: &str) {
    push_history(&mut lv(app).history, Instant::now(), role, text);
}

pub fn recent(app: &AppHandle) -> Vec<llm::Turn> {
    let now = Instant::now();
    lv(app).history.iter().filter(|(t, _)| now.duration_since(*t) < HISTORY_TTL).map(|(_, t)| t.clone()).collect()
}

fn on_main(app: &AppHandle, ctl: &Arc<Control>, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let a = app.clone();
    let ctl = ctl.clone();
    let _ = app.run_on_main_thread(move || {
        let current = lv(&a).current.as_ref().is_some_and(|(c, _)| Arc::ptr_eq(c, &ctl));
        if current {
            f(&a);
        }
    });
}

fn enter(app: &AppHandle, ctl: &Arc<Control>, p: Phase) {
    if let Some((c, ph)) = lv(app).current.as_mut()
        && Arc::ptr_eq(c, ctl)
    {
        *ph = p;
    }
    let s = match p {
        Phase::Listening => SphereState::Ouvindo,
        Phase::Thinking => SphereState::Pensando,
        Phase::Speaking => SphereState::Falando,
    };
    on_main(app, ctl, move |app| capsule::set_state(app, s));
}

#[derive(Serialize, Clone)]
struct Transcript {
    role: &'static str,
    text: String,
}

#[derive(Serialize, Clone)]
struct LevelPayload {
    level: f32,
}

fn show(app: &AppHandle, role: &'static str, text: &str) {
    if app.state::<AppState>().settings.lock().unwrap().transcription {
        let _ = app.emit_to(capsule::LABEL, "jarvis://transcript", Transcript { role, text: format!("{text} ") });
    }
}

/// Abre a conversa local. `use_llm = false`: só comandos de áudio (sem o modelo de linguagem).
pub fn start(app: &AppHandle, use_llm: bool, notice: Option<&str>) {
    stop(app);
    let ctl = Arc::new(Control::default());
    lv(app).current = Some((ctl.clone(), Phase::Listening));
    if let Some(n) = notice {
        let msg = format!("{n} Respondo pelo modo local, neste PC.");
        crate::notify(app, &msg);
        crate::debug::log(&format!("local: {msg}"));
    }
    crate::debug::log(&format!("local: conversa aberta (modelo: {use_llm})"));
    let app = app.clone();
    std::thread::spawn(move || run(app, ctl, use_llm));
}

fn run(app: AppHandle, ctl: Arc<Control>, use_llm: bool) {
    let result = converse(&app, &ctl, use_llm);
    if ctl.stop.load(Ordering::SeqCst) {
        return; // encerrada por fora (atalho, modo privado)
    }
    on_main(&app, &ctl, move |app| {
        if let Err(e) = result {
            crate::debug::log(&format!("local: falha: {e}"));
            crate::notify(app, &e);
        }
        capsule::conclude(app);
    });
}

fn converse(app: &AppHandle, ctl: &Arc<Control>, use_llm: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let paths = manifest::paths(&manifest::local_dir(&state.config_dir));
    let srv = lv(app).servers.clone();
    loop {
        enter(app, ctl, Phase::Listening);
        let Some(pcm) = listen(app, ctl)? else { return Ok(()) };
        enter(app, ctl, Phase::Thinking);
        let text = servers::transcribe(&paths.whisper_cli, &paths.whisper_model, &pcm, &ctl.stop)?;
        crate::debug::log(&format!("local: entendi {} caracteres", text.chars().count()));
        if ctl.stop.load(Ordering::SeqCst) || !text.chars().any(char::is_alphanumeric) {
            return Ok(());
        }
        show(app, "voce", &text);
        remember(app, "user", &text);

        let reply = if let Some(r) = crate::prompt::service::heard(app, &text) {
            r.message
        } else if let Some(answer) = crate::assist::heard(app, &text) {
            answer
        } else if crate::audio::command::parse(&text).is_some() {
            crate::audio::service::run_text(app, &text).message
        } else if !use_llm {
            "Neste modo eu só faço comandos de áudio.".to_string()
        } else {
            let name = state.settings.lock().unwrap().user_name.clone();
            let system = format!(
                "{} Você está no modo local, sem internet: seja breve e não prometa o que não pode fazer.",
                crate::voice::live_proto::system_instruction(&name)
            );
            let request = llm::request(&system, &recent(app), 220);
            let start = || servers::start_llama(&paths.llama_server, &paths.llm_model, &ctl.stop);
            let answer = with_server(&srv, |s| &mut s.llama, start, |r| servers::chat(r, &request))?;
            if ctl.stop.load(Ordering::SeqCst) {
                return Ok(()); // encerrada enquanto o modelo pensava: nenhum comando roda
            }
            match answer {
                llm::Reply::Text(t) => t,
                llm::Reply::Tool(_, comando) => crate::audio::service::run_text(app, &comando).message,
            }
        };
        if ctl.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        remember(app, "assistant", &reply);
        show(app, "jarvis", &reply);
        speak(app, ctl, &paths, &reply)?;
        let continuous = state.settings.lock().unwrap().continuous;
        let again = ctl.cut.swap(false, Ordering::SeqCst) || continuous || crate::prompt::service::mode(app).0;
        if ctl.stop.load(Ordering::SeqCst) || !again {
            return Ok(());
        }
    }
}

/// Grava até o usuário parar de falar. `None`: ninguém falou (ou a conversa foi encerrada).
fn listen(app: &AppHandle, ctl: &Arc<Control>) -> Result<Option<Vec<u8>>, String> {
    if app.state::<AppState>().settings.lock().unwrap().private_mode {
        return Ok(None);
    }
    #[cfg(feature = "teste-wav")]
    if let Some(pcm) = test_wav() {
        return Ok(Some(pcm));
    }
    if crate::mic_level::consent_denied() {
        return Err(crate::mic_level::MicError::AccessDenied.to_string());
    }
    ctl.end.store(false, Ordering::SeqCst);
    let device = crate::audio::service::effective_input(app);
    crate::debug::log(&format!("microfone: aberto em {}", device.as_deref().unwrap_or("padrão")));
    let host = cpal::default_host();
    let chosen = device
        .and_then(|id| format!("wasapi:{id}").parse::<cpal::DeviceId>().ok())
        .and_then(|id| host.device_by_id(&id));
    let dev = match chosen {
        Some(d) => d,
        None => host.default_input_device().ok_or("Nenhum microfone disponível.")?,
    };
    let sup = dev.default_input_config().map_err(|e| format!("Microfone indisponível: {e}"))?;
    if sup.sample_format() != cpal::SampleFormat::F32 {
        return Err(format!("Formato de microfone sem suporte: {:?}", sup.sample_format()));
    }
    let config: cpal::StreamConfig = sup.config();
    let channels = config.channels as usize;
    let mut rs = Resampler::new(config.sample_rate, RATE);
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(32);
    let stream = dev
        .build_input_stream(
            config,
            move |data: &[f32], _| {
                let mono: Vec<f32> = data.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
                let _ = tx.try_send(rs.process(&mono));
            },
            |_| {},
            None,
        )
        .map_err(|e| format!("Não consegui abrir o microfone: {e}"))?;
    stream.play().map_err(|e| format!("Não consegui iniciar o microfone: {e}"))?;

    let mut vad = stt::Vad::new(SPEECH_LEVEL, Duration::from_millis(100));
    let mut block: Vec<f32> = Vec::with_capacity(BLOCK * 2);
    let mut audio: Vec<f32> = Vec::new();
    let mut heard = false;
    let mut gain = crate::voice::gain::Gain::default();
    let t0 = Instant::now();
    loop {
        if ctl.stop.load(Ordering::SeqCst) {
            return Ok(None);
        }
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(samples) => block.extend_from_slice(&samples),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("O microfone parou.".into()),
        }
        while block.len() >= BLOCK {
            let mut chunk: Vec<f32> = block.drain(..BLOCK).collect();
            let voice = gain.apply(&mut chunk);
            let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
            let level = crate::mic_level::level_from_rms(rms);
            let _ = app.emit_to(capsule::LABEL, "jarvis://mic-level", LevelPayload { level });
            audio.extend_from_slice(&chunk);
            match vad.push(if voice { level } else { 0.0 }) {
                stt::VadState::Ended => return Ok(Some(f32_to_pcm16(&audio))),
                stt::VadState::Speaking => heard = true,
                stt::VadState::Waiting => {}
            }
        }
        let ended = ctl.end.load(Ordering::SeqCst) || t0.elapsed() >= MAX_LISTEN;
        if ended {
            return Ok(heard.then(|| f32_to_pcm16(&audio)));
        }
        if !heard && t0.elapsed() >= NO_SPEECH {
            return Ok(None);
        }
    }
}

/// Smoke: a primeira escuta lê o WAV (16 kHz mono) de `JARVIS_FEED_WAV` em vez do microfone.
#[cfg(feature = "teste-wav")]
fn test_wav() -> Option<Vec<u8>> {
    static USED: AtomicBool = AtomicBool::new(false);
    let path = std::env::var_os("JARVIS_FEED_WAV")?;
    if USED.swap(true, Ordering::SeqCst) {
        return None;
    }
    std::fs::read(path).ok().filter(|w| w.len() > 44).map(|w| w[44..].to_vec())
}

fn speak(app: &AppHandle, ctl: &Arc<Control>, paths: &manifest::Paths, text: &str) -> Result<(), String> {
    let pcm = tts::speak(&paths.piper, &paths.voice, text)?;
    ctl.cut.store(false, Ordering::SeqCst);
    let out = crate::audio::service::effective_output(app);
    let a = app.clone();
    let mut player = Player::open(
        out.as_deref(),
        move |level| {
            let _ = a.emit_to(capsule::LABEL, "jarvis://out-level", LevelPayload { level });
        },
        |_| {},
    )?;
    player.push_pcm16(&pcm);
    crate::debug::log(&format!("local: resposta falada ({:.1} s)", pcm.len() as f32 / 48_000.0));
    enter(app, ctl, Phase::Speaking);
    let limit = Duration::from_secs_f32(pcm.len() as f32 / 2.0 / 24_000.0 + 3.0);
    let t0 = Instant::now();
    while !player.is_idle() && t0.elapsed() < limit {
        if ctl.stop.load(Ordering::SeqCst) || ctl.cut.load(Ordering::SeqCst) {
            player.clear();
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    std::thread::sleep(Duration::from_millis(120)); // última fatia já entregue ao dispositivo
    Ok(())
}

/// Garante o servidor no ar, usa e marca o último uso; um vigia descarrega após ociosidade.
/// O servidor sai do cofre enquanto é usado, para uma conversa encerrada não travar a seguinte.
fn with_server<T>(
    srv: &Arc<Mutex<Servers>>,
    slot: impl Fn(&mut Servers) -> &mut Option<Running>,
    start: impl FnOnce() -> Result<Running, String>,
    use_it: impl FnOnce(&mut Running) -> Result<T, String>,
) -> Result<T, String> {
    let taken = slot(&mut srv.lock().unwrap()).take();
    let mut running = match taken.and_then(|mut r| r.alive().then_some(r)) {
        Some(r) => r,
        None => start()?,
    };
    let out = use_it(&mut running);
    running.touch();
    let mut s = srv.lock().unwrap();
    let place = slot(&mut s);
    if place.is_none() {
        *place = Some(running); // se outra conversa já subiu um, este é encerrado ao sair
    }
    if !s.reaper {
        s.reaper = true;
        let srv = srv.clone();
        std::thread::spawn(move || reap(srv));
    }
    out
}

fn reap(srv: Arc<Mutex<Servers>>) {
    loop {
        std::thread::sleep(Duration::from_secs(30));
        let mut s = srv.lock().unwrap();
        let now = Instant::now();
        if s.llama.as_ref().is_some_and(|r| r.idle_for(now) >= IDLE) {
            s.llama = None;
        }
        if s.llama.is_none() {
            s.reaper = false;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historico_junta_pedacos_limita_e_expira() {
        let t0 = Instant::now();
        let mut h = Vec::new();
        push_history(&mut h, t0, "user", " que horas");
        push_history(&mut h, t0, "user", " são?");
        push_history(&mut h, t0, "assistant", "Três.");
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].1.content, "que horas são?");
        for i in 0..30 {
            push_history(&mut h, t0, if i % 2 == 0 { "user" } else { "assistant" }, "x");
        }
        assert_eq!(h.len(), HISTORY_MAX);
        push_history(&mut h, t0 + HISTORY_TTL + Duration::from_secs(1), "user", "oi");
        assert_eq!(h.len(), 1, "conversa antiga não volta");
    }
}
