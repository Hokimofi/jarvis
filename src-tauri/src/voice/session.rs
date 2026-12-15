//! Sessão de voz: microfone → Gemini Live → voz do JARVIS, com os estados da esfera,
//! ferramentas reais (áudio da Fase 2), interrupção, meio-duplex com caixa de som e
//! a palavra de ativação local entre uma conversa e outra.
//!
//! Tempos e transições do turno ficam em `turn.rs` (testado); aqui um único vigia por conversa
//! aplica as decisões, então nenhuma conversa fica presa com o microfone aberto.

use super::gemini::{self, AudioSink, LiveSession, Outgoing, SetupOwned};
use super::live_proto::{
    ServerEvent, QUOTA_MSG, TOOL_AUDIO, TOOL_CLAUDE, TOOL_CLIPBOARD, TOOL_MEDIA, TOOL_MEMORY, TOOL_PC, TOOL_PROJECTS, TOOL_PROMPT,
    TOOL_DOWNLOADS, TOOL_INFO, TOOL_MODES, TOOL_REMINDER, TOOL_SCREEN,
};
use super::player::Player;
use super::quota::{Breaker, Quota};
use super::resample::{f32_to_pcm16, Resampler};
use super::turn::{Action, Phase, Turn};
use super::wake::{self, WakeListener};
use crate::capsule::{self, SphereState};
use crate::AppState;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const LEVEL_EVERY_MS: u128 = 33;
const WATCH_EVERY: Duration = Duration::from_millis(250);
/// Blocos de ~100 ms para a API (16 kHz).
const SEND_BLOCK: usize = 1600;
/// Nível (0..1, escala de `level_from_rms`) a partir do qual conta como fala: ≈ −27 dBFS.
const SPEECH_LEVEL: f32 = 0.55;

type Route = (Option<String>, Option<String>);

#[derive(Default)]
pub struct Voice {
    live: Option<LiveSession>,
    player: Option<Player>,
    capture: Option<cpal::Stream>,
    wake: Option<WakeListener>,
    /// Invalida inícios do detector ainda em andamento (ele carrega em segundo plano).
    wake_gen: u64,
    wake_starting: bool,
    sending: Arc<AtomicBool>,
    /// Voz captada desde a última passada do vigia (zera o relógio do silêncio).
    voiced: Arc<AtomicBool>,
    /// Houve fala nesta escuta (nível do microfone ou transcrição).
    heard: Arc<AtomicBool>,
    half_duplex: bool,
    route: Route,
    generation: u64,
    turn: Option<Turn>,
    cancelled: HashSet<String>,
    /// O que o usuário falou neste turno (vai literal para o Modo Prompt e a memória).
    utterance: String,
    /// Último handle de retomada desta conversa (Fase 4: reconexão transparente no `goAway`).
    resume_handle: Option<String>,
    /// Após falha de rede, o roteador evita o Gemini por um tempo.
    net_down_until: Option<Instant>,
    /// Disjuntor e uso estimado do Gemini.
    pub quota: Quota,
    /// Próxima sessão é o "Testar voz": sem microfone.
    test_next: bool,
}

fn vs(app: &AppHandle) -> std::sync::MutexGuard<'_, Voice> {
    app.state::<AppState>().inner().voice.lock().unwrap()
}

fn on_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || f(&a));
}

fn sphere(p: Phase) -> SphereState {
    match p {
        Phase::Listening => SphereState::Ouvindo,
        Phase::Thinking => SphereState::Pensando,
        Phase::Speaking => SphereState::Falando,
    }
}

/// Mostra na esfera a fase atual, se a conversa ainda for a mesma.
fn show_phase(app: &AppHandle, generation: u64) {
    on_main(app, move |app| {
        let phase = {
            let v = vs(app);
            if v.generation != generation {
                return;
            }
            v.turn.as_ref().map(|t| t.phase)
        };
        if let Some(p) = phase
            && capsule::current_state(app) != sphere(p)
        {
            capsule::set_state(app, sphere(p));
        }
    });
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

/// Chave + modelo escolhidos; sem isso a cápsula segue só medindo o microfone (Fase 1).
fn configured(app: &AppHandle) -> Option<(String, SetupOwned)> {
    let s = app.state::<AppState>().settings.lock().unwrap().clone();
    if s.private_mode {
        return None;
    }
    let model = s.gemini_model?;
    let key = super::secret::get(super::secret::GEMINI_TARGET)?;
    Some((
        key,
        SetupOwned {
            model,
            voice: s.voice_name,
            language: "pt-BR".into(),
            user_name: s.user_name,
            // Sempre pedimos a transcrição: ela dá o contexto na troca para o modo local
            // (só em memória); exibir na cápsula continua opcional.
            transcription: true,
            context: recent_context(app),
            resume: None,
        },
    ))
}

pub fn active(app: &AppHandle) -> bool {
    vs(app).live.is_some()
}

pub fn test_pending(app: &AppHandle) -> bool {
    vs(app).test_next
}

/// (estado do disjuntor, minutos de espera, sessões, tokens) para a aba IA e cotas.
pub fn usage(app: &AppHandle) -> (Breaker, Option<u64>, u64, u64) {
    let v = vs(app);
    let now = Instant::now();
    (v.quota.state(now), v.quota.wait_minutes(now), v.quota.sessions, v.quota.tokens)
}

pub fn quota_blocked(app: &AppHandle) -> bool {
    vs(app).quota.state(Instant::now()) == Breaker::Open
}

pub fn net_failed_recently(app: &AppHandle) -> bool {
    vs(app).net_down_until.is_some_and(|t| Instant::now() < t)
}

fn recent_context(app: &AppHandle) -> Option<String> {
    let lines: Vec<String> = crate::local::session::recent(app)
        .iter()
        .map(|t| format!("{}: {}", if t.role == "user" { "Usuário" } else { "JARVIS" }, t.content))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Falha de rede ou de cota: dá para continuar no modo local.
fn is_transient(message: &str) -> bool {
    message == QUOTA_MSG || message.contains("onex") || message.contains("não respondeu")
}

/// Abre a conversa. `false`: voz não configurada (a cápsula usa o modo só-nível da Fase 1).
pub fn start(app: &AppHandle) -> bool {
    let Some((key, setup)) = configured(app) else { return false };
    stop_wake(app);
    stop(app);
    let blocked = {
        let mut v = vs(app);
        let now = Instant::now();
        (!v.quota.allow(now)).then(|| v.quota.wait_minutes(now).unwrap_or(1))
    };
    if let Some(min) = blocked {
        fail(app, &format!("A cota gratuita do Gemini está pausada; volto a tentar em cerca de {min} min."));
        return true;
    }
    let (out, inp, echo) = crate::audio::service::voice_route(app);
    let (generation, test) = {
        let mut v = vs(app);
        v.generation += 1;
        v.half_duplex = echo;
        v.route = (out.clone(), inp.clone());
        v.heard.store(false, Ordering::SeqCst);
        v.cancelled.clear();
        v.utterance.clear();
        v.resume_handle = None;
        v.turn = Some(Turn::new(Instant::now()));
        let test = std::mem::take(&mut v.test_next);
        v.sending.store(!test, Ordering::SeqCst);
        (v.generation, test)
    };
    let player = match open_player(app, out.as_deref(), generation) {
        Ok(p) => p,
        Err(e) => {
            fail(app, &e);
            return true;
        }
    };
    let a_ev = app.clone();
    let live = gemini::connect(key, setup, move |ev| handle(&a_ev, generation, ev));
    let capture = if test {
        None
    } else {
        let (sending, flags) = {
            let v = vs(app);
            (v.sending.clone(), (v.heard.clone(), v.voiced.clone()))
        };
        match open_capture(app, inp.as_deref(), live.audio_sink(), sending, flags, generation) {
            Ok(c) => Some(c),
            Err(e) => {
                drop(live);
                fail(app, &e);
                return true;
            }
        }
    };
    {
        let mut v = vs(app);
        v.player = Some(player);
        v.live = Some(live);
        v.capture = capture;
    }
    crate::debug::log(&format!("voz: sessão aberta (meio-duplex: {echo}, teste: {test})"));
    spawn_watchdog(app, generation);
    true
}

/// "Testar voz": abre a conversa sem microfone e pede uma frase curta.
pub fn start_test(app: &AppHandle) -> Result<(), String> {
    if configured(app).is_none() {
        return Err("Salve a chave e escolha um modelo primeiro.".into());
    }
    vs(app).test_next = true;
    capsule::activate(app);
    let mut v = vs(app);
    v.test_next = false;
    let Some(live) = v.live.as_ref() else { return Err("Não consegui abrir a conversa.".into()) };
    live.send(Outgoing::Text("Apresente-se em uma frase curta, em português, para eu testar a sua voz.".into()));
    Ok(())
}

fn open_player(app: &AppHandle, out: Option<&str>, generation: u64) -> Result<Player, String> {
    let a_level = app.clone();
    let a_err = app.clone();
    Player::open(
        out,
        move |level| {
            let _ = a_level.emit_to(capsule::LABEL, "jarvis://out-level", LevelPayload { level });
        },
        move |e| {
            let m = format!("A saída de áudio caiu: {e}");
            on_main(&a_err, move |app| {
                if vs(app).generation == generation {
                    fail(app, &m);
                }
            });
        },
    )
}

/// Microfone → mono 16 kHz PCM16 em blocos de ~100 ms → Gemini; nível para a esfera.
/// Só envia com `sending` ligado.
fn open_capture(
    app: &AppHandle,
    device: Option<&str>,
    sink: AudioSink,
    sending: Arc<AtomicBool>,
    (heard, voiced): (Arc<AtomicBool>, Arc<AtomicBool>),
    generation: u64,
) -> Result<cpal::Stream, String> {
    if app.state::<AppState>().settings.lock().unwrap().private_mode {
        return Err("Modo privado ligado.".into());
    }
    if crate::mic_level::consent_denied() {
        return Err(crate::mic_level::MicError::AccessDenied.to_string());
    }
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
    let mut rs = Resampler::new(config.sample_rate, super::live_proto::INPUT_RATE);
    let a = app.clone();
    let mut last = Instant::now();
    let mut acc = (0.0f32, 0usize);
    let mut block: Vec<f32> = Vec::with_capacity(SEND_BLOCK * 2);
    let mut gain = super::gain::Gain::default();
    let mut voice_seen = false;
    let a_err = app.clone();
    let stream = dev
        .build_input_stream(
            config,
            move |data: &[f32], _| {
                let mut mono: Vec<f32> = data.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
                voice_seen |= gain.apply(&mut mono);
                mono.iter().for_each(|s| {
                    acc.0 += s * s;
                    acc.1 += 1;
                });
                let on = sending.load(Ordering::Relaxed);
                if last.elapsed().as_millis() >= LEVEL_EVERY_MS && acc.1 > 0 {
                    let level = crate::mic_level::level_from_rms((acc.0 / acc.1 as f32).sqrt());
                    if std::mem::take(&mut voice_seen) && level >= SPEECH_LEVEL && on {
                        heard.store(true, Ordering::Relaxed);
                        voiced.store(true, Ordering::Relaxed);
                    }
                    let _ = a.emit_to(capsule::LABEL, "jarvis://mic-level", LevelPayload { level });
                    acc = (0.0, 0);
                    last = Instant::now();
                }
                let pcm = rs.process(&mono);
                if on {
                    block.extend_from_slice(&pcm);
                    if block.len() >= SEND_BLOCK {
                        sink.send(f32_to_pcm16(&block));
                        block.clear();
                    }
                } else {
                    block.clear();
                }
            },
            move |e| {
                let m = format!("Microfone caiu: {e}");
                on_main(&a_err, move |app| {
                    if vs(app).generation == generation {
                        fail(app, &m);
                    }
                });
            },
            None,
        )
        .map_err(|e| format!("Não consegui abrir o microfone: {e}"))?;
    stream.play().map_err(|e| format!("Não consegui iniciar o microfone: {e}"))?;
    Ok(stream)
}

fn handle(app: &AppHandle, generation: u64, ev: ServerEvent) {
    let now = Instant::now();
    let mut said: Option<(&'static str, String)> = None;
    let phase_before;
    let phase_after;
    {
        let mut guard = vs(app);
        let v = &mut *guard;
        if v.generation != generation {
            return; // evento de uma conversa que já acabou
        }
        let Some(turn) = v.turn.as_mut() else { return };
        phase_before = turn.phase;
        match ev {
            ServerEvent::SetupComplete => {
                turn.on_setup(now);
                v.quota.on_success();
                v.quota.sessions += 1;
                crate::debug::log("voz: pronto");
            }
            ServerEvent::Audio(bytes) => {
                if turn.on_audio(now) {
                    if v.half_duplex {
                        v.sending.store(false, Ordering::SeqCst); // caixa de som: não ouvir a própria voz
                    }
                    if let Some(p) = v.player.as_mut() {
                        p.push_pcm16(&bytes);
                    }
                }
            }
            ServerEvent::Interrupted => {
                turn.on_server_interrupted(now);
                if let Some(p) = v.player.as_ref() {
                    p.clear();
                }
                v.heard.store(true, Ordering::SeqCst);
                v.sending.store(true, Ordering::SeqCst);
            }
            ServerEvent::TurnComplete => {
                turn.on_turn_complete(now);
                if turn.pending_tools == 0 {
                    v.utterance.clear();
                }
            }
            ServerEvent::InputText(t) => {
                turn.on_event(now);
                v.heard.store(true, Ordering::SeqCst);
                v.voiced.store(true, Ordering::SeqCst);
                v.utterance.push_str(&t);
                crate::debug::log(&format!("voz: ouvi {} caracteres", t.chars().count()));
                said = Some(("voce", t));
            }
            ServerEvent::OutputText(t) => {
                turn.on_event(now);
                said = Some(("jarvis", t));
            }
            ServerEvent::ToolCall(calls) => {
                turn.on_tool_call(calls.len(), now);
                v.sending.store(false, Ordering::SeqCst);
                run_tools(app, generation, calls);
            }
            ServerEvent::ToolCancel(ids) => {
                turn.on_event(now);
                v.cancelled.extend(ids);
            }
            ServerEvent::Resumable(h) => {
                turn.on_event(now);
                v.resume_handle = Some(h);
            }
            ServerEvent::GoAway(_) => {
                turn.on_event(now);
                crate::debug::log("voz: servidor vai encerrar a sessão");
                // Ouvindo: reconecta já, sem o usuário perceber; respondendo: deixa o turno acabar.
                if turn.phase == Phase::Listening && v.resume_handle.is_some() {
                    on_main(app, move |app| resume(app, generation));
                }
            }
            ServerEvent::Usage(n) => {
                turn.on_event(now);
                v.quota.tokens += n;
            }
            ServerEvent::Error(m) => {
                drop(guard);
                on_main(app, move |app| {
                    if vs(app).generation == generation {
                        fail(app, &m);
                    }
                });
                return;
            }
        }
        phase_after = v.turn.as_ref().map(|t| t.phase).unwrap_or(phase_before);
    }
    if phase_after != phase_before {
        show_phase(app, generation);
    }
    if let Some((role, text)) = said {
        crate::local::session::remember(app, if role == "voce" { "user" } else { "assistant" }, &text);
        transcript(app, role, text);
    }
}

/// Foto da tela pedida: analisa e devolve o texto; avisa que olhou. Só fotografa se o **próprio
/// usuário falou** pedindo (o modelo chamar a ferramenta não basta: um texto lido poderia induzi-lo).
fn look(app: &AppHandle, said: &str, pergunta: &str) -> (bool, String) {
    use crate::screen::{asks_to_look, capture};
    let Some(target) = asks_to_look(said) else {
        return (false, "Só olho a tela quando você pedir, por exemplo: olha minha tela.".into());
    };
    let Some(key) = super::secret::get(super::secret::GEMINI_TARGET) else { return (false, "Sem chave do Gemini.".into()) };
    let question = if pergunta.trim().is_empty() { "Descreva o que aparece e aponte problemas." } else { pergunta };
    let answer = capture(target).and_then(|jpeg| {
        crate::notify(app, "Olhei a sua tela (a pedido) e enviei a imagem ao Gemini.");
        gemini::analyze_image(&key, &jpeg, question)
    });
    match answer {
        Ok(t) => (true, t),
        Err(e) => (false, e),
    }
}

/// A fala dele cita alguma destas palavras (ou começos de palavra)?
fn spoke_of(said: &str, stems: &[&str]) -> bool {
    let t = format!(" {}", crate::audio::resolve::fold(said));
    stems.iter().any(|s| !s.is_empty() && t.contains(&format!(" {s}")))
}

/// Criar ou apagar um modo muda o que acontece depois: só com o próprio Davi falando em modo/rotina.
fn modes_tool(app: &AppHandle, args: &serde_json::Value, said: &str) -> (bool, String) {
    let get = |k: &str| args.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let folder = match crate::prompt::service::folder(app) {
        Ok(f) => f,
        Err(e) => return (false, e),
    };
    let about_modes = spoke_of(said, &["modo", "rotina"]);
    let asked = about_modes && spoke_of(said, &["cri", "salv", "faz", "faca", "mont", "novo", "mud", "apag", "remov", "exclu"]);
    match get("acao").as_str() {
        "rodar" if !about_modes && !spoke_of(said, &[&crate::audio::resolve::fold(&get("nome"))]) => {
            (false, "Só ativo um modo quando você pedir.".into())
        }
        "rodar" => (true, crate::assist::run_mode(app, &get("nome"))),
        "listar" => {
            let names: Vec<String> = crate::modes::load(folder.root()).into_keys().collect();
            (true, if names.is_empty() { "Você ainda não tem modos.".into() } else { format!("Seus modos: {}.", names.join(", ")) })
        }
        _ if !asked => (false, "Só crio ou apago um modo quando você pedir.".into()),
        "apagar" => (true, crate::modes::remove(folder.root(), &get("nome"))),
        _ => {
            let steps = args.get("passos").cloned().and_then(|v| serde_json::from_value::<Vec<crate::modes::Step>>(v).ok());
            // Só endereços que ele mesmo citou.
            if steps.as_ref().is_some_and(|s| s.iter().any(|x| matches!(x, crate::modes::Step::Site(u) if !crate::modes::site_mentioned(u, said)))) {
                return (false, "Não ouvi você citar um desses sites; diga o nome dele ao criar o modo.".into());
            }
            match steps.ok_or_else(|| "Não entendi os passos.".to_string()).and_then(|s| crate::modes::save(folder.root(), &get("nome"), s)) {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            }
        }
    }
}

fn extra_tool(app: &AppHandle, name: &str, args: &serde_json::Value) -> (bool, String) {
    let get = |k: &str| args.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    match name {
        TOOL_REMINDER => match get("acao").as_str() {
            "listar" => (true, crate::daemons::list(app)),
            "cancelar" => (true, crate::daemons::cancel(app, &get("texto"))),
            _ => match (crate::reminders::parse_stamp(&get("quando")), get("texto")) {
                (Some(due), text) if !text.is_empty() && due > crate::daemons::now().minutes() => {
                    (true, crate::daemons::add(app, crate::reminders::Reminder { text, due }))
                }
                _ => (false, "Preciso do que lembrar e de um horário no futuro.".into()),
            },
        },
        TOOL_MEDIA => {
            use crate::media::Media;
            let m = match get("acao").as_str() {
                "proxima" => Media::Next,
                "anterior" => Media::Previous,
                _ => Media::PlayPause,
            };
            match crate::media::send(m) {
                Ok(s) => (true, s.into()),
                Err(e) => (false, e),
            }
        }
        TOOL_CLIPBOARD => match crate::cliphistory::recall(&get("o_que")) {
            Ok(s) => (true, s),
            Err(e) => (false, e),
        },
        _ => {
            let dir = app.state::<AppState>().config_dir.clone();
            (true, crate::claude_usage::describe(crate::claude_usage::read(&dir), crate::claude_usage::now_epoch()))
        }
    }
}

/// A transcrição da fala costuma chegar depois da chamada da ferramenta: espera parar de crescer.
fn settled_utterance(app: &AppHandle, generation: u64) -> String {
    let t0 = Instant::now();
    let mut len = usize::MAX;
    while t0.elapsed() < Duration::from_millis(2000) {
        let now = {
            let v = vs(app);
            if v.generation != generation {
                return String::new();
            }
            v.utterance.len()
        };
        if now == len && now > 0 {
            break;
        }
        len = now;
        std::thread::sleep(Duration::from_millis(350));
    }
    std::mem::take(&mut vs(app).utterance)
}

/// Executa as chamadas de ferramenta fora do lock e devolve o resultado real ao modelo.
fn run_tools(app: &AppHandle, generation: u64, calls: Vec<super::live_proto::FunctionCall>) {
    let a = app.clone();
    std::thread::spawn(move || {
        let mut changed_audio = false;
        for c in calls {
            let cancelled = {
                let v = vs(&a);
                if v.generation != generation {
                    return;
                }
                v.cancelled.contains(&c.id)
            };
            let result = if cancelled {
                None
            } else if c.name == TOOL_AUDIO {
                let text = c.args.get("comando").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let out = crate::audio::service::run_text(&a, &text);
                changed_audio |= out.ok;
                Some((out.ok, out.message))
            } else if c.name == TOOL_SCREEN {
                let said = settled_utterance(&a, generation);
                let question = c.args.get("pergunta").and_then(|x| x.as_str()).unwrap_or("").to_string();
                Some(look(&a, &said, &question))
            } else if c.name == TOOL_CLIPBOARD && !crate::cliphistory::mentioned(&settled_utterance(&a, generation)) {
                // Mexe na área de transferência: só se ele mesmo pediu.
                Some((false, "Só busco no histórico quando você pedir algo que copiou.".into()))
            } else if [TOOL_REMINDER, TOOL_MEDIA, TOOL_CLIPBOARD, TOOL_CLAUDE].contains(&c.name.as_str()) {
                Some(extra_tool(&a, &c.name, &c.args))
            } else if c.name == TOOL_MODES {
                let said = settled_utterance(&a, generation);
                Some(modes_tool(&a, &c.args, &said))
            } else if c.name == TOOL_DOWNLOADS && !spoke_of(&settled_utterance(&a, generation), &["download", "baix", "zip", "repetid", "duplicad"]) {
                Some((false, "Só mexo nos downloads quando você pedir.".into()))
            } else if c.name == TOOL_DOWNLOADS {
                use crate::downloads::Ask;
                let ask = match c.args.get("acao").and_then(|x| x.as_str()).unwrap_or("") {
                    "abrir" => Ask::Open,
                    "extrair_zip" => Ask::Unzip,
                    "repetidos" => Ask::Duplicates,
                    _ => Ask::Latest,
                };
                Some((true, crate::assist::downloads(&a, ask)))
            } else if c.name == TOOL_INFO {
                let text = match c.args.get("tipo").and_then(|x| x.as_str()).unwrap_or("") {
                    "tempo_amanha" => crate::assist::weather(&a, true),
                    "resumo_do_dia" => crate::assist::daily(&a),
                    "diagnostico" => crate::checkup::summary(&crate::checkup::run(&a)),
                    _ => crate::assist::weather(&a, false),
                };
                Some((true, text))
            } else if c.name == TOOL_PC {
                Some((true, crate::pc::describe(&crate::pc::snapshot())))
            } else if c.name == TOOL_PROJECTS {
                use crate::projects::Ask;
                let get = |k: &str| c.args.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let name = get("nome");
                let ask = match get("acao").as_str() {
                    "abrir" => Ask::Open(name),
                    "situacao" => Ask::Status((!name.is_empty()).then_some(name)),
                    _ => Ask::List,
                };
                let r = crate::assist::project(&a, ask, true);
                Some((r.is_ok(), r.unwrap_or_else(|e| e)))
            } else if c.name == TOOL_PROMPT || c.name == TOOL_MEMORY {
                let get = |k: &str| c.args.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
                let said = settled_utterance(&a, generation);
                let r = crate::prompt::service::tool(&a, &get("acao"), &get("texto"), &said);
                Some((r.ok, r.message))
            } else {
                Some((false, format!("A ferramenta {} não existe no JARVIS.", c.name)))
            };
            let mut guard = vs(&a);
            let v = &mut *guard;
            if v.generation != generation {
                return;
            }
            if let Some(t) = v.turn.as_mut() {
                t.on_tool_result(Instant::now());
            }
            if let (Some((ok, message)), Some(l)) = (result, v.live.as_ref()) {
                l.send(Outgoing::ToolResult { id: c.id, name: c.name, ok, message });
            }
        }
        if changed_audio {
            on_main(&a, move |app| reroute(app, generation));
        }
    });
}

/// Reabre a conexão com o handle de retomada, mantendo a conversa, o microfone e a saída.
fn resume(app: &AppHandle, generation: u64) {
    let Some((key, mut setup)) = configured(app) else { return };
    let (handle_id, has_capture, inp, sending, flags) = {
        let v = vs(app);
        if v.generation != generation {
            return;
        }
        (v.resume_handle.clone(), v.capture.is_some(), v.route.1.clone(), v.sending.clone(), (v.heard.clone(), v.voiced.clone()))
    };
    let Some(handle_id) = handle_id else { return };
    setup.resume = Some(handle_id);
    let a_ev = app.clone();
    let live = gemini::connect(key, setup, move |ev| handle(&a_ev, generation, ev));
    let capture = if has_capture {
        match open_capture(app, inp.as_deref(), live.audio_sink(), sending, flags, generation) {
            Ok(c) => Some(c),
            Err(e) => return fail(app, &e),
        }
    } else {
        None
    };
    let (old_live, old_capture) = {
        let mut v = vs(app);
        if v.generation != generation {
            return;
        }
        v.resume_handle = None;
        if let Some(t) = v.turn.as_mut() {
            t.ready = false;
            t.started = Instant::now();
        }
        (v.live.replace(live), std::mem::replace(&mut v.capture, capture))
    };
    drop(old_capture);
    drop(old_live); // cancela a conexão antiga sem gerar evento de erro
    crate::debug::log("voz: sessão retomada");
}

/// Depois de um comando de áudio (ex.: "conecta na JBL e vamos conversar no viva-voz"),
/// a conversa passa a usar a nova saída/entrada e reavalia o risco de eco.
fn reroute(app: &AppHandle, generation: u64) {
    let (out, inp, echo) = crate::audio::service::voice_route(app);
    let (same, has_capture, sink, sending, flags) = {
        let v = vs(app);
        if v.generation != generation {
            return;
        }
        let same = v.route == (out.clone(), inp.clone());
        (same, v.capture.is_some(), v.live.as_ref().map(LiveSession::audio_sink), v.sending.clone(), (v.heard.clone(), v.voiced.clone()))
    };
    vs(app).half_duplex = echo;
    if same {
        return;
    }
    let player = match open_player(app, out.as_deref(), generation) {
        Ok(p) => p,
        Err(e) => return fail(app, &e),
    };
    let capture = match (has_capture, sink) {
        (true, Some(sink)) => match open_capture(app, inp.as_deref(), sink, sending, flags, generation) {
            Ok(c) => Some(c),
            Err(e) => return fail(app, &e),
        },
        _ => None,
    };
    let (old_p, old_c) = {
        let mut v = vs(app);
        if v.generation != generation {
            return;
        }
        v.route = (out, inp);
        (v.player.replace(player), std::mem::replace(&mut v.capture, capture))
    };
    drop(old_c);
    drop(old_p);
    crate::debug::log(&format!("voz: rota da conversa atualizada (meio-duplex: {echo})"));
}

fn transcript(app: &AppHandle, role: &'static str, text: String) {
    if app.state::<AppState>().settings.lock().unwrap().transcription {
        let _ = app.emit_to(capsule::LABEL, "jarvis://transcript", Transcript { role, text });
    }
}

/// Um vigia por conversa: aplica as decisões de `Turn::check` (silêncio, teto de escuta,
/// resposta que não vem, fim da fala). Termina sozinho quando a conversa acaba.
fn spawn_watchdog(app: &AppHandle, generation: u64) {
    let a = app.clone();
    std::thread::spawn(move || {
        let mut last_sent: Option<(u64, Action)> = None;
        loop {
            std::thread::sleep(WATCH_EVERY);
            let (seq, action) = {
                let mut guard = vs(&a);
                let v = &mut *guard;
                if v.generation != generation {
                    return;
                }
                let voiced = v.voiced.swap(false, Ordering::SeqCst);
                let Some(t) = v.turn.as_mut() else { return };
                if voiced {
                    t.on_voice(Instant::now());
                }
                let idle = v.player.as_ref().is_none_or(Player::is_idle);
                (t.seq, t.check(Instant::now(), v.heard.load(Ordering::SeqCst), idle))
            };
            if action == Action::None || last_sent.as_ref() == Some(&(seq, action.clone())) {
                continue;
            }
            last_sent = Some((seq, action.clone()));
            on_main(&a, move |app| apply(app, generation, seq, action));
        }
    });
}

fn apply(app: &AppHandle, generation: u64, seq: u64, action: Action) {
    {
        let v = vs(app);
        if v.generation != generation || v.turn.as_ref().map(|t| t.seq) != Some(seq) {
            return; // a situação mudou desde a decisão
        }
    }
    match action {
        Action::None => {}
        Action::EndSpeech => end_speech(app),
        Action::Conclude => capsule::conclude(app),
        Action::Fail(m) => fail(app, m),
        Action::FinishTurn => {
            // No Modo Prompt o Davi fala em várias etapas: segue ouvindo.
            // O cadeado das configurações precisa ser solto antes: `mode` também o usa (travaria).
            let continuous = app.state::<AppState>().settings.lock().unwrap().continuous;
            let continuous = continuous || crate::prompt::service::mode(app).0;
            let listen = {
                let mut guard = vs(app);
                let v = &mut *guard;
                let can = continuous && v.capture.is_some();
                if can && let Some(t) = v.turn.as_mut() {
                    t.listen_again(Instant::now());
                    v.heard.store(false, Ordering::SeqCst);
                    v.sending.store(true, Ordering::SeqCst);
                }
                can
            };
            if listen {
                capsule::set_state(app, SphereState::Ouvindo);
            } else {
                capsule::conclude(app);
            }
        }
    }
}

/// Atalho tocado enquanto o JARVIS fala: corta a voz na hora e volta a ouvir
/// (o resto da resposta que ainda chegar é descartado).
pub fn interrupt(app: &AppHandle) {
    {
        let mut guard = vs(app);
        let v = &mut *guard;
        if let Some(p) = v.player.as_ref() {
            p.clear();
        }
        if let Some(t) = v.turn.as_mut() {
            t.on_user_interrupt(Instant::now());
        }
        v.heard.store(false, Ordering::SeqCst);
        v.sending.store(v.capture.is_some(), Ordering::SeqCst);
    }
    capsule::set_state(app, SphereState::Ouvindo);
}

/// O usuário terminou de falar (soltou o atalho / segundo toque / teto de escuta):
/// para de enviar o microfone, avisa o servidor e espera a resposta.
pub fn end_speech(app: &AppHandle) {
    {
        let mut guard = vs(app);
        let v = &mut *guard;
        v.sending.store(false, Ordering::SeqCst);
        if let Some(t) = v.turn.as_mut() {
            t.end_speech(Instant::now());
        }
        if let Some(l) = v.live.as_ref() {
            l.send(Outgoing::AudioEnd);
        }
    }
    capsule::set_state(app, SphereState::Pensando);
}

/// Encerra a conversa e libera microfone, rede e saída na hora. Idempotente.
pub fn stop(app: &AppHandle) {
    let (live, player, capture) = {
        let mut v = vs(app);
        v.generation += 1;
        v.sending.store(false, Ordering::SeqCst);
        v.turn = None;
        v.quota.on_other_failure(); // libera a tentativa do disjuntor se esta era uma
        (v.live.take(), v.player.take(), v.capture.take())
    };
    if live.is_some() || capture.is_some() {
        crate::debug::log("voz: sessão encerrada");
    }
    drop(capture);
    if let Some(l) = live.as_ref() {
        l.close();
    }
    if let Some(p) = player.as_ref() {
        p.clear();
    }
    drop(player);
    drop(live);
}

fn fail(app: &AppHandle, raw: &str) {
    let message = {
        let mut v = vs(app);
        if raw == QUOTA_MSG {
            let wait = v.quota.on_limit(Instant::now());
            format!("{QUOTA_MSG} Pausei as conversas com o Gemini por {} min, sem cobrança.", wait.as_secs() / 60)
        } else {
            v.quota.on_other_failure();
            raw.to_string()
        }
    };
    crate::debug::log(&format!("voz: falha: {message}"));
    let s = app.state::<AppState>().settings.lock().unwrap().clone();
    let fallback = is_transient(raw)
        && s.auto_switch
        && s.ai_preference == super::route::Preference::Auto
        && !s.private_mode
        && crate::local::session::installed(app);
    if fallback {
        // O roteador verá a cota pausada ou a rede caída e abre o modo local, sem repetir o Gemini.
        vs(app).net_down_until = Some(Instant::now() + Duration::from_secs(60));
    }
    crate::notify(app, &message);
    capsule::conclude(app);
    if fallback {
        capsule::activate(app);
    }
}

pub fn stop_wake(app: &AppHandle) {
    let w = {
        let mut v = vs(app);
        v.wake_gen += 1;
        v.wake_starting = false;
        v.wake.take()
    };
    if w.is_some() {
        crate::debug::log("ativação: detector parado");
    }
    drop(w);
}

/// Se o detector deve estar ligado agora: pasta dos modelos, microfone e limiar.
fn wake_wanted(app: &AppHandle) -> Option<(std::path::PathBuf, Option<String>, f32)> {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let dir = wake::models_dir(&state.config_dir);
    let idle = !capsule::current_state(app).is_active();
    let busy = active(app) || crate::local::session::active(app);
    let want = s.wake_enabled && !s.private_mode && idle && !busy && wake::installed(&dir);
    want.then(|| (dir, crate::audio::service::effective_input(app), s.wake_threshold))
}

/// Liga o detector quando faz sentido (habilitado, modelo instalado, sem modo privado,
/// sem conversa em andamento); senão garante que está desligado. Os modelos carregam
/// em segundo plano para não travar a interface.
pub fn refresh_wake(app: &AppHandle) {
    let Some((dir, device, threshold)) = wake_wanted(app) else {
        stop_wake(app);
        return;
    };
    let wg = {
        let mut v = vs(app);
        if v.wake.is_some() || v.wake_starting {
            return;
        }
        v.wake_starting = true;
        v.wake_gen
    };
    let a = app.clone();
    std::thread::spawn(move || {
        let a_wake = a.clone();
        let a_err = a.clone();
        let started = wake::verify(&dir).and_then(|_| {
            WakeListener::start(
                &dir,
                device.as_deref(),
                threshold,
                |_| {},
                move || {
                    crate::debug::log("ativação: palavra detectada");
                    on_main(&a_wake, |app| {
                        if !capsule::current_state(app).is_active() {
                            capsule::activate(app);
                        }
                    });
                },
                move |e| {
                    crate::debug::log(&format!("ativação: microfone falhou: {e}"));
                    on_main(&a_err, stop_wake);
                },
            )
        });
        on_main(&a, move |app| {
            let still = wake_wanted(app).is_some();
            let mut v = vs(app);
            if v.wake_gen != wg {
                return; // parado ou reiniciado enquanto carregava
            }
            v.wake_starting = false;
            match started {
                Ok(w) if still => {
                    v.wake = Some(w);
                    drop(v);
                    crate::debug::log("ativação: detector ligado");
                }
                Ok(_) => {}
                Err(e) => {
                    drop(v);
                    crate::debug::log(&format!("ativação: indisponível: {e}"));
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_rede_e_cota_caem_para_o_modo_local() {
        assert!(is_transient(QUOTA_MSG));
        assert!(is_transient("Sem conexão com o Gemini."));
        assert!(is_transient("A conexão com o Gemini caiu."));
        assert!(is_transient("O Gemini não respondeu a tempo."));
        assert!(!is_transient("A chave do Gemini foi recusada."));
        assert!(!is_transient("Microfone caiu: x"));
    }
}
