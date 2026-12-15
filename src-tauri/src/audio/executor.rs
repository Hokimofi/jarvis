//! Executa `AudioCommand` sobre um `AudioBackend` e devolve a resposta em pt-BR.
//! Toda troca é confirmada relendo o estado do Windows antes de ser anunciada.

use super::command::{AudioCommand, Scope, VolumeChange};
use super::journal::VolumeTarget;
use super::model::{echo_risk, Bus, Endpoint, Flow};
use super::prefs::{AudioPrefs, DefaultsSnapshot};
use super::resolve::{fold, resolve, Profile, Resolution, ID_PREFIX};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSession {
    /// Nome do executável sem extensão, em minúsculas (chave estável).
    pub process: String,
    pub display: String,
    pub volume: f32,
    pub muted: bool,
}

pub trait AudioBackend {
    fn endpoints(&mut self) -> Result<Vec<Endpoint>, String>;
    /// `console`: papéis Console e Multimídia; `comms`: papel Comunicação.
    fn set_default(&mut self, id: &str, console: bool, comms: bool) -> Result<(), String>;
    fn volume(&mut self, id: &str) -> Result<(f32, bool), String>;
    fn set_volume(&mut self, id: &str, v: f32) -> Result<(), String>;
    fn set_mute(&mut self, id: &str, mute: bool) -> Result<(), String>;
    fn sessions(&mut self) -> Result<Vec<AppSession>, String>;
    fn set_session_volume(&mut self, process: &str, v: f32) -> Result<(), String>;
    fn set_session_mute(&mut self, process: &str, mute: bool) -> Result<(), String>;
    /// Reconecta (`true`) ou desconecta (`false`) um aparelho Bluetooth de áudio já pareado.
    fn bluetooth(&mut self, id: &str, connect: bool) -> Result<(), String>;
    fn test_tone(&mut self, id: &str) -> Result<(), String>;
    fn open_pairing(&mut self) -> Result<(), String>;
    fn sleep_ms(&mut self, ms: u64);
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    pub command: AudioCommand,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Outcome {
    pub ok: bool,
    pub message: String,
    pub choices: Vec<Choice>,
}

impl Outcome {
    fn ok(m: impl Into<String>) -> Self {
        Self { ok: true, message: m.into(), choices: vec![] }
    }
    fn fail(m: impl Into<String>) -> Self {
        Self { ok: false, message: m.into(), choices: vec![] }
    }
}

const HF_NOTE: &str = " No viva-voz Bluetooth o som fica com qualidade de ligação enquanto o microfone do aparelho estiver em uso; para música, use o modo estéreo.";
const ECHO_NOTE: &str = " Atenção: caixa de som com esse microfone pode causar eco; com fone ou viva-voz do próprio aparelho isso não acontece.";
const BT_CONNECT_TRIES: u32 = 30;
const BT_POLL_MS: u64 = 500;

fn pct(v: f32) -> u32 {
    (v * 100.0).round() as u32
}

fn noun(flow: Flow) -> &'static str {
    match flow {
        Flow::Render => "saída",
        Flow::Capture => "entrada",
    }
}

fn default_of(eps: &[Endpoint], flow: Flow) -> Option<&Endpoint> {
    eps.iter().find(|e| e.flow == flow && e.default_console)
}

fn snapshot(eps: &[Endpoint]) -> DefaultsSnapshot {
    let pick = |flow, comms: bool| {
        eps.iter().find(|e| e.flow == flow && if comms { e.default_comms } else { e.default_console }).map(|e| e.id.clone())
    };
    DefaultsSnapshot {
        render_console: pick(Flow::Render, false),
        render_comms: pick(Flow::Render, true),
        capture_console: pick(Flow::Capture, false),
        capture_comms: pick(Flow::Capture, true),
    }
}

fn describe(e: &Endpoint) -> String {
    format!("{} — {}, {}", e.name, e.kind_label(), e.state_label().to_lowercase())
}

fn app_label(s: &AppSession) -> String {
    let mut c = s.display.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s.process.clone(),
    }
}

type Step<T> = Result<T, Outcome>;

fn eps_of(be: &mut dyn AudioBackend) -> Step<Vec<Endpoint>> {
    be.endpoints().map_err(|e| Outcome::fail(format!("Não consegui ler os dispositivos de áudio do Windows: {e}")))
}

/// Resolve o alvo; ambiguidade vira escolhas com o comando refeito para cada candidato.
fn find(
    be: &mut dyn AudioBackend,
    prefs: &AudioPrefs,
    flow: Flow,
    target: &str,
    profile: Profile,
    remake: &dyn Fn(String) -> AudioCommand,
) -> Step<Endpoint> {
    let eps = eps_of(be)?;
    match resolve(target, flow, &eps, prefs, profile) {
        Resolution::One(e) => Ok(e),
        Resolution::Ambiguous(v) => Err(Outcome {
            ok: false,
            message: format!("Encontrei mais de um dispositivo para \"{target}\". Qual deles?"),
            choices: {
                let labels: Vec<String> = v.iter().map(describe).collect();
                let repeated = labels.iter().any(|l| labels.iter().filter(|x| *x == l).count() > 1);
                v.iter()
                    .zip(labels)
                    .enumerate()
                    .map(|(i, (e, l))| Choice {
                        label: if repeated { format!("{}. {l}", i + 1) } else { l },
                        command: remake(format!("{ID_PREFIX}{}", e.id)),
                    })
                    .collect()
            },
        }),
        Resolution::NotFound => {
            let mut m = format!(
                "Não encontrei \"{target}\" entre as {}s. Diga \"quais {}s estão disponíveis?\" para ver a lista.",
                noun(flow),
                noun(flow)
            );
            let wants_phones = fold(target).split(' ').any(|w| w.starts_with("fone"));
            let shared_jack = eps.iter().any(|e| e.flow == Flow::Render && e.bus == Bus::Internal && e.is_speaker_like());
            if flow == Flow::Render && wants_phones && shared_jack {
                m.push_str(" Neste PC o fone com fio e a caixa podem usar a mesma saída: o Windows não informa qual está plugado.");
            }
            Err(Outcome::fail(m))
        }
    }
}

/// Garante o aparelho ligado: Bluetooth pareado é reconectado e aguardado.
fn ensure_connected(be: &mut dyn AudioBackend, ep: &Endpoint) -> Step<Endpoint> {
    if ep.is_active() {
        return Ok(ep.clone());
    }
    if !ep.bus.is_bluetooth() {
        return Err(Outcome::fail(format!("{} está desconectado; confira o cabo ou a entrada.", ep.short_name())));
    }
    let eps = eps_of(be)?;
    let mut ids = vec![ep.id.clone()];
    ids.extend(
        eps.iter()
            .filter(|e| e.id != ep.id && e.container.is_some() && e.container == ep.container)
            .map(|e| e.id.clone()),
    );
    let mut last_err = String::new();
    let asked = ids.iter().any(|id| match be.bluetooth(id, true) {
        Ok(()) => true,
        Err(e) => {
            last_err = e;
            false
        }
    });
    if !asked {
        return Err(Outcome::fail(format!(
            "Não consegui pedir a conexão de {} ({last_err}). Se ele nunca foi pareado com este PC, diga \"parear dispositivo novo\".",
            ep.short_name()
        )));
    }
    for _ in 0..BT_CONNECT_TRIES {
        be.sleep_ms(BT_POLL_MS);
        if let Some(e) = eps_of(be)?.into_iter().find(|e| e.id == ep.id && e.is_active()) {
            return Ok(e);
        }
    }
    Err(Outcome::fail(format!(
        "{} não conectou em 15 segundos. Confira se está ligado, perto do PC e sem outro aparelho (como o celular) conectado nele.",
        ep.short_name()
    )))
}

/// Torna `ep` o padrão do Windows, confirmando pela releitura.
/// `record`: guarda os padrões anteriores para "volta como estava" (falso quando quem chama já guardou).
fn use_global(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs, ep: &Endpoint, record: bool) -> Outcome {
    let eps = match eps_of(be) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let comms = prefs.change_comms;
    let now = eps.iter().find(|e| e.id == ep.id);
    if now.is_some_and(|e| e.default_console && (!comms || e.default_comms)) {
        return Outcome::ok(format!("{} já é a {} em uso.", ep.short_name(), noun(ep.flow)));
    }
    let previous = default_of(&eps, ep.flow).map(|e| e.short_name().to_string());
    let snap = snapshot(&eps);
    let refused = be.set_default(&ep.id, true, comms).err();
    let after = match eps_of(be) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let now = after.iter().find(|e| e.id == ep.id);
    let console_ok = now.is_some_and(|e| e.default_console);
    let comms_ok = !comms || now.is_some_and(|e| e.default_comms);
    if !console_ok {
        // Nada mudou no papel principal: o estado anterior continua valendo.
        let why = refused.map(|e| format!(" ({e})")).unwrap_or_default();
        return Outcome::fail(format!(
            "Pedi ao Windows para usar {}, mas a troca não se confirmou{why}; continua em {}.",
            ep.short_name(),
            previous.as_deref().unwrap_or("outro dispositivo")
        ));
    }
    // A saída mudou de fato: daqui em diante dá para desfazer, mesmo que parcial.
    if record && snapshot(&after) != snap {
        prefs.push_history(snap);
    }
    prefs.set_owned(ep.flow, Some(ep.id.clone()));
    let label = if ep.flow == Flow::Render { "Saída" } else { "Entrada" };
    if !comms_ok {
        let comm = after
            .iter()
            .find(|e| e.flow == ep.flow && e.default_comms)
            .map(|e| e.short_name().to_string())
            .unwrap_or_else(|| "outro dispositivo".into());
        return Outcome::fail(format!(
            "{label} do Windows trocada para {}, mas o dispositivo de comunicação (chamadas) continuou em {comm}. Diga \"volta como estava\" para desfazer.",
            ep.short_name()
        ));
    }
    let mut m = format!("{label} trocada para {} ({}).", ep.short_name(), ep.kind_label());
    if ep.bus == Bus::BluetoothHandsFree {
        m.push_str(HF_NOTE);
    }
    let (out, inp) = match ep.flow {
        Flow::Render => (Some(ep), default_of(&after, Flow::Capture)),
        Flow::Capture => (default_of(&after, Flow::Render), Some(ep)),
    };
    if let (Some(o), Some(i)) = (out, inp)
        && echo_risk(o, i)
    {
        m.push_str(ECHO_NOTE);
    }
    Outcome::ok(m)
}

/// Saída/entrada em viva-voz: troca também o outro lado do mesmo aparelho.
/// Um único passo de "volta como estava" desfaz os dois.
fn use_handsfree_pair(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs, out: &Endpoint) -> Outcome {
    let snap = match eps_of(be) {
        Ok(v) => snapshot(&v),
        Err(o) => return o,
    };
    let first = use_global(be, prefs, out, false);
    let result = if !first.ok {
        first
    } else {
        let eps = eps_of(be).unwrap_or_default();
        let mic = eps.iter().find(|e| {
            e.flow == Flow::Capture && e.bus == Bus::BluetoothHandsFree && e.container.is_some() && e.container == out.container
        });
        match mic {
            Some(mic) if mic.is_active() => {
                let second = use_global(be, prefs, &mic.clone(), false);
                if second.ok {
                    Outcome::ok(format!("Viva-voz de {} ativo: saída e microfone trocados.{HF_NOTE}", out.short_name()))
                } else {
                    Outcome::fail(format!("{} {}", first.message, second.message))
                }
            }
            _ => Outcome::fail(format!(
                "{} O microfone de viva-voz de {} não apareceu no Windows; a entrada não foi trocada.",
                first.message,
                out.short_name()
            )),
        }
    };
    if eps_of(be).is_ok_and(|v| snapshot(&v) != snap) {
        prefs.push_history(snap);
    }
    result
}

fn use_jarvis_only(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs, ep: &Endpoint) -> Outcome {
    let eps = match eps_of(be) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let system = default_of(&eps, ep.flow).map(|e| e.short_name().to_string()).unwrap_or_else(|| "o padrão".into());
    match ep.flow {
        Flow::Render => {
            // Abrir o som de teste no aparelho é a verificação de que a rota funciona.
            if let Err(e) = be.test_tone(&ep.id) {
                return Outcome::fail(format!("Não consegui tocar em {}: {e}", ep.short_name()));
            }
            prefs.jarvis_output = Some(ep.id.clone());
            if ep.default_console {
                return Outcome::ok(format!(
                    "Combinado: quando eu falar, a voz vai sair em {} (toquei um som de teste lá), que hoje também é a saída padrão do Windows; se você trocar a do Windows, eu continuo nele.",
                    ep.short_name()
                ));
            }
            Outcome::ok(format!(
                "Combinado: quando eu falar, a voz vai sair em {} (toquei um som de teste lá); o resto do PC continua em {system}.",
                ep.short_name()
            ))
        }
        Flow::Capture => {
            prefs.jarvis_input = Some(ep.id.clone());
            Outcome::ok(format!(
                "Vou ouvir pelo {}; o microfone padrão do Windows continua {system}.",
                ep.short_name()
            ))
        }
    }
}

fn volume_target(be: &mut dyn AudioBackend, flow: Flow) -> Step<Endpoint> {
    let eps = eps_of(be)?;
    default_of(&eps, flow).cloned().ok_or_else(|| {
        Outcome::fail(format!("Não há {} de áudio padrão ativa no Windows.", noun(flow)))
    })
}

fn next_level(cur: f32, change: VolumeChange, cap: f32) -> f32 {
    match change {
        VolumeChange::Set(n) => (n as f32 / 100.0).min(cap),
        VolumeChange::Up(n) => (cur + n as f32 / 100.0).min(cap).max(cur.min(cap)),
        VolumeChange::Down(n) => (cur - n as f32 / 100.0).max(0.0),
    }
}

fn set_endpoint_level(be: &mut dyn AudioBackend, id: &str, v: f32) -> Result<f32, String> {
    be.set_volume(id, v)?;
    let (read, _) = be.volume(id)?;
    if (read - v).abs() > 0.02 {
        return Err(format!("o Windows ficou em {}%", pct(read)));
    }
    Ok(read)
}

fn find_app<'a>(sessions: &'a [AppSession], app: &str) -> Option<&'a AppSession> {
    let a = fold(app).replace(' ', "");
    sessions.iter().find(|s| {
        let p = fold(&s.process).replace(' ', "");
        let d = fold(&s.display).replace(' ', "");
        !a.is_empty() && (p.contains(&a) || d.contains(&a) || a.contains(&p) && !p.is_empty())
    })
}

fn system_volume(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs, change: VolumeChange, manual: bool) -> Outcome {
    let ep = match volume_target(be, Flow::Render) {
        Ok(e) => e,
        Err(o) => return o,
    };
    let (cur, muted) = match be.volume(&ep.id) {
        Ok(v) => v,
        Err(e) => return Outcome::fail(format!("Não consegui ler o volume: {e}")),
    };
    let max = prefs.max_volume as f32 / 100.0;
    let cap = if manual { 1.0 } else { max };
    if matches!(change, VolumeChange::Up(_)) && !manual && cur >= max - 0.005 {
        return Outcome::ok(format!("Já está no volume máximo seguro ({}%). Dá para mudar o limite em Configurações > Áudio.", prefs.max_volume));
    }
    let want = next_level(cur, change, cap);
    let capped = matches!(change, VolumeChange::Set(n) if !manual && n as f32 / 100.0 > max);
    match set_endpoint_level(be, &ep.id, want) {
        Ok(v) => {
            prefs.journal.forget(&VolumeTarget::Endpoint { id: ep.id.clone() });
            let still_muted = muted && v > 0.0 && (be.set_mute(&ep.id, false).is_err() || be.volume(&ep.id).is_ok_and(|x| x.1));
            let mut m = format!("Volume em {}%.", pct(v));
            if still_muted {
                return Outcome::fail(format!("{m} Mas o Windows manteve o som no mudo."));
            }
            if capped {
                m.push_str(&format!(" Limitei ao volume máximo seguro ({}%); dá para mudar em Configurações > Áudio.", prefs.max_volume));
            }
            Outcome::ok(m)
        }
        Err(e) => Outcome::fail(format!("Não consegui mudar o volume: {e}.")),
    }
}

fn app_volume(be: &mut dyn AudioBackend, app: &str, change: VolumeChange) -> Outcome {
    let sessions = match be.sessions() {
        Ok(s) => s,
        Err(e) => return Outcome::fail(format!("Não consegui ler o som dos aplicativos: {e}")),
    };
    let Some(s) = find_app(&sessions, app).cloned() else {
        return Outcome::fail(format!("Não encontrei \"{app}\" com som aberto agora."));
    };
    let want = next_level(s.volume, change, 1.0);
    if let Err(e) = be.set_session_volume(&s.process, want) {
        return Outcome::fail(format!("Não consegui mudar o volume de {}: {e}", app_label(&s)));
    }
    let now = be.sessions().ok().and_then(|v| v.into_iter().find(|x| x.process == s.process));
    match now {
        Some(n) if (n.volume - want).abs() <= 0.02 => {
            let m = format!("Volume de {} em {}%.", app_label(&s), pct(n.volume));
            if n.muted && want > 0.0 {
                let unmuted = be.set_session_mute(&s.process, false).is_ok()
                    && be.sessions().is_ok_and(|v| v.iter().any(|x| x.process == s.process && !x.muted));
                if !unmuted {
                    return Outcome::fail(format!("{m} Mas {} continua no mudo.", app_label(&s)));
                }
            }
            Outcome::ok(m)
        }
        _ => Outcome::fail(format!("Pedi a mudança de volume de {}, mas não se confirmou.", app_label(&s))),
    }
}

fn mute(be: &mut dyn AudioBackend, app: Option<&str>, on: bool) -> Outcome {
    match app {
        None => {
            let ep = match volume_target(be, Flow::Render) {
                Ok(e) => e,
                Err(o) => return o,
            };
            let res = be.set_mute(&ep.id, on).and_then(|_| be.volume(&ep.id));
            match res {
                Ok((_, m)) if m == on => Outcome::ok(if on { "Som do PC no mudo." } else { "Som do PC de volta." }),
                Ok(_) => Outcome::fail("Pedi a mudança, mas o Windows não confirmou o mudo."),
                Err(e) => Outcome::fail(format!("Não consegui mudar o mudo: {e}")),
            }
        }
        Some(app) => {
            let sessions = be.sessions().unwrap_or_default();
            let Some(s) = find_app(&sessions, app).cloned() else {
                return Outcome::fail(format!("Não encontrei \"{app}\" com som aberto agora."));
            };
            if let Err(e) = be.set_session_mute(&s.process, on) {
                return Outcome::fail(format!("Não consegui silenciar {}: {e}", app_label(&s)));
            }
            let ok = be.sessions().ok().and_then(|v| v.into_iter().find(|x| x.process == s.process)).is_some_and(|x| x.muted == on);
            if !ok {
                return Outcome::fail(format!("Pedi a mudança para {}, mas não se confirmou.", app_label(&s)));
            }
            Outcome::ok(if on { format!("{} silenciado.", app_label(&s)) } else { format!("Som de {} de volta.", app_label(&s)) })
        }
    }
}

fn list(be: &mut dyn AudioBackend, prefs: &AudioPrefs, flow: Flow) -> Outcome {
    let eps = match eps_of(be) {
        Ok(v) => v,
        Err(o) => return o,
    };
    let mut on = Vec::new();
    let mut off = Vec::new();
    let empty_jacks = eps.iter().filter(|e| e.flow == flow && e.is_empty_jack()).count();
    for e in eps.iter().filter(|e| e.flow == flow && e.is_usable() && !e.is_empty_jack()) {
        let mut s = format!("{} ({})", e.short_name(), e.kind_label());
        if e.default_console {
            s.push_str(", em uso");
        }
        if prefs.jarvis_route(flow) == Some(&e.id) {
            s.push_str(", voz do JARVIS");
        }
        if e.is_active() { on.push(s) } else { off.push(s) }
    }
    if on.is_empty() && off.is_empty() {
        return Outcome::ok(format!("Nenhuma {} de áudio encontrada.", noun(flow)));
    }
    let mut m = format!("{}s disponíveis: {}.", if flow == Flow::Render { "Saída" } else { "Entrada" }, if on.is_empty() { "nenhuma".to_string() } else { on.join("; ") });
    if !off.is_empty() {
        m.push_str(&format!(" Bluetooth pareados, desconectados: {}.", off.join("; ")));
    }
    if empty_jacks > 0 {
        m.push_str(&format!(" Há {empty_jacks} conector(es) sem nada plugado."));
    }
    Outcome::ok(m)
}

fn restore_defaults(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs) -> Outcome {
    let Some(snap) = prefs.history.pop() else {
        return Outcome::fail("Não há troca de dispositivo anterior para desfazer.");
    };
    let eps = match eps_of(be) {
        Ok(v) => v,
        Err(o) => {
            prefs.history.push(snap);
            return o;
        }
    };
    let mut missing = Vec::new();
    let plan = [
        (Flow::Render, snap.render_console.clone(), snap.render_comms.clone()),
        (Flow::Capture, snap.capture_console.clone(), snap.capture_comms.clone()),
    ];
    let find = |id: &Option<String>| id.as_ref().and_then(|id| eps.iter().find(|e| &e.id == id)).cloned();
    for (_, console, comms) in &plan {
        if let Some(e) = find(console) {
            if e.is_active() {
                let _ = be.set_default(&e.id, true, comms == console);
            } else {
                missing.push(e.short_name().to_string());
            }
        }
        if comms != console
            && let Some(e) = find(comms)
            && e.is_active()
        {
            let _ = be.set_default(&e.id, false, true);
        }
    }
    // Confirmação pela releitura, fluxo a fluxo.
    let after = eps_of(be).unwrap_or_default();
    let is_default = |id: &str, console: bool| {
        after.iter().any(|e| e.id == id && if console { e.default_console } else { e.default_comms })
    };
    let mut done = Vec::new();
    let mut not_done = Vec::new();
    for (flow, console, comms) in &plan {
        let Some(e) = find(console).filter(|e| e.is_active()) else { continue };
        let comms_ok = !prefs.change_comms
            || find(comms).filter(|c| c.is_active()).is_none_or(|c| is_default(&c.id, false));
        if is_default(&e.id, true) && comms_ok {
            done.push(format!("{} em {}", noun(*flow), e.short_name()));
            prefs.set_owned(*flow, None);
        } else {
            not_done.push(format!("{} ({})", noun(*flow), e.short_name()));
        }
    }
    let mut m = if !not_done.is_empty() {
        prefs.history.push(snap);
        let mut m = format!("O Windows não confirmou a volta de: {}.", not_done.join(", "));
        if !done.is_empty() {
            m.push_str(&format!(" Já voltou: {}.", done.join(", ")));
        }
        m
    } else if done.is_empty() {
        "Nada para trocar.".to_string()
    } else {
        format!("Voltei: {}.", done.join(", "))
    };
    if !missing.is_empty() {
        m.push_str(&format!(" Não disponível agora: {}.", missing.join(", ")));
    }
    Outcome { ok: not_done.is_empty(), message: m, choices: vec![] }
}

fn reduce_all(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs) -> Outcome {
    let ep = match volume_target(be, Flow::Render) {
        Ok(e) => e,
        Err(o) => return o,
    };
    let Ok((cur, _)) = be.volume(&ep.id) else {
        return Outcome::fail("Não consegui ler o volume.");
    };
    if cur < 0.02 {
        return Outcome::ok("O volume já está praticamente zerado.");
    }
    let want = cur * prefs.reduce_to as f32 / 100.0;
    match set_endpoint_level(be, &ep.id, want) {
        Ok(v) => {
            prefs.journal.record(VolumeTarget::Endpoint { id: ep.id.clone() }, cur, v);
            Outcome::ok(format!("Volume geral de {}% para {}%. Diga \"restaura o volume\" para voltar.", pct(cur), pct(v)))
        }
        Err(e) => Outcome::fail(format!("Não consegui reduzir o volume: {e}.")),
    }
}

fn restore_volumes(be: &mut dyn AudioBackend, prefs: &mut AudioPrefs) -> Outcome {
    if prefs.journal.is_empty() {
        return Outcome::ok("Não há volume reduzido por mim para restaurar.");
    }
    let sessions = be.sessions().unwrap_or_default();
    let plan = prefs.journal.take_restore_plan(|t| match t {
        VolumeTarget::Endpoint { id } => be.volume(id).ok().map(|v| v.0),
        VolumeTarget::App { process } => sessions.iter().find(|s| &s.process == process).map(|s| s.volume),
    });
    let mut parts = Vec::new();
    let mut ok = true;
    for (t, v) in &plan.set {
        let r = match t {
            VolumeTarget::Endpoint { id } => set_endpoint_level(be, id, *v).map(|_| format!("volume geral em {}%", pct(*v))),
            VolumeTarget::App { process } => be.set_session_volume(process, *v).and_then(|_| {
                let ok = be.sessions().is_ok_and(|l| l.iter().any(|x| &x.process == process && (x.volume - *v).abs() <= 0.02));
                if ok { Ok(format!("{process} em {}%", pct(*v))) } else { Err("não confirmou".into()) }
            }),
        };
        match r {
            Ok(s) => parts.push(s),
            Err(_) => ok = false,
        }
    }
    let mut m = if parts.is_empty() { String::from("Nada foi restaurado.") } else { format!("Restaurei: {}.", parts.join(", ")) };
    if !plan.manual.is_empty() {
        m.push_str(" Você mudou o volume depois que eu reduzi; deixei como está.");
    }
    if !ok {
        m.push_str(" Parte da restauração não se confirmou.");
    }
    Outcome { ok, message: m, choices: vec![] }
}

pub fn execute(cmd: &AudioCommand, be: &mut dyn AudioBackend, prefs: &mut AudioPrefs) -> Outcome {
    match cmd {
        AudioCommand::List { flow } => list(be, prefs, *flow),
        AudioCommand::SetDevice { flow, target, scope, profile } => {
            let remake = |t: String| AudioCommand::SetDevice { flow: *flow, target: t, scope: *scope, profile: *profile };
            let ep = match find(be, prefs, *flow, target, *profile, &remake) {
                Ok(e) => e,
                Err(o) => return o,
            };
            let ep = match ensure_connected(be, &ep) {
                Ok(e) => e,
                Err(o) => return o,
            };
            match scope {
                Scope::JarvisOnly => use_jarvis_only(be, prefs, &ep),
                Scope::Global if *flow == Flow::Render && ep.bus == Bus::BluetoothHandsFree => use_handsfree_pair(be, prefs, &ep),
                Scope::Global => use_global(be, prefs, &ep, true),
            }
        }
        AudioCommand::FollowSystem { flow } => {
            prefs.set_jarvis_route(*flow, None);
            let eps = be.endpoints().unwrap_or_default();
            let name = default_of(&eps, *flow).map(|e| e.short_name().to_string()).unwrap_or_else(|| "padrão".into());
            Outcome::ok(match flow {
                Flow::Render => format!("Minha voz volta a seguir a saída padrão do Windows ({name})."),
                Flow::Capture => format!("Volto a ouvir pelo microfone padrão do Windows ({name})."),
            })
        }
        AudioCommand::Connect { target, profile, then_use } => {
            let remake = |t: String| AudioCommand::Connect { target: t, profile: *profile, then_use: *then_use };
            let ep = match find(be, prefs, Flow::Render, target, *profile, &remake) {
                Ok(e) => e,
                Err(o) => return o,
            };
            if !ep.bus.is_bluetooth() {
                return Outcome::fail(format!("{} não é Bluetooth: não há o que conectar.", ep.short_name()));
            }
            let ep = match ensure_connected(be, &ep) {
                Ok(e) => e,
                Err(o) => return o,
            };
            if !then_use {
                return Outcome::ok(format!("{} conectado.", ep.short_name()));
            }
            let o = if ep.bus == Bus::BluetoothHandsFree { use_handsfree_pair(be, prefs, &ep) } else { use_global(be, prefs, &ep, true) };
            Outcome { message: format!("{} conectado. {}", ep.short_name(), o.message), ..o }
        }
        AudioCommand::Disconnect { target } => {
            let remake = |t: String| AudioCommand::Disconnect { target: t };
            let ep = match find(be, prefs, Flow::Render, target, Profile::Any, &remake) {
                Ok(e) => e,
                Err(o) => return o,
            };
            if !ep.bus.is_bluetooth() {
                return Outcome::fail(format!("{} não é Bluetooth; só posso desconectar aparelhos Bluetooth.", ep.short_name()));
            }
            if !ep.is_active() {
                return Outcome::ok(format!("{} já está desconectado.", ep.short_name()));
            }
            if let Err(e) = be.bluetooth(&ep.id, false) {
                return Outcome::fail(format!("Não consegui desconectar {}: {e}", ep.short_name()));
            }
            for _ in 0..16 {
                be.sleep_ms(BT_POLL_MS);
                let eps = be.endpoints().unwrap_or_default();
                if eps.iter().any(|e| e.id == ep.id && !e.is_active()) {
                    let now = default_of(&eps, Flow::Render).map(|e| e.short_name().to_string());
                    let mut m = format!("{} desconectado.", ep.short_name());
                    if let Some(n) = now {
                        m.push_str(&format!(" O som está em {n}."));
                    }
                    return Outcome::ok(m);
                }
            }
            Outcome::fail(format!("Pedi para desconectar {}, mas ele continua conectado.", ep.short_name()))
        }
        AudioCommand::Restore => restore_defaults(be, prefs),
        AudioCommand::Volume { app: None, change, manual } => system_volume(be, prefs, *change, *manual),
        AudioCommand::Volume { app: Some(app), change, .. } => app_volume(be, app, *change),
        AudioCommand::Mute { app, mute: on } => mute(be, app.as_deref(), *on),
        AudioCommand::MicVolume { change } => {
            let ep = match volume_target(be, Flow::Capture) {
                Ok(e) => e,
                Err(o) => return o,
            };
            let cur = match be.volume(&ep.id) {
                Ok(v) => v.0,
                Err(e) => return Outcome::fail(format!("Não consegui ler o volume do microfone: {e}")),
            };
            match set_endpoint_level(be, &ep.id, next_level(cur, *change, 1.0)) {
                Ok(v) => Outcome::ok(format!("Volume do microfone ({}) em {}%.", ep.short_name(), pct(v))),
                Err(e) => Outcome::fail(format!("Não consegui mudar o volume do microfone: {e}.")),
            }
        }
        AudioCommand::ReduceAll => reduce_all(be, prefs),
        AudioCommand::RestoreVolumes => restore_volumes(be, prefs),
        AudioCommand::TestTone { target } => {
            let ep = if fold(target) == "padrao" {
                let eps = be.endpoints().unwrap_or_default();
                let route = prefs.jarvis_output.clone();
                eps.iter()
                    .find(|e| route.as_ref() == Some(&e.id) && e.is_active())
                    .or_else(|| default_of(&eps, Flow::Render))
                    .cloned()
            } else {
                let remake = |t: String| AudioCommand::TestTone { target: t };
                match find(be, prefs, Flow::Render, target, Profile::Any, &remake) {
                    Ok(e) => Some(e),
                    Err(o) => return o,
                }
            };
            let Some(ep) = ep.filter(|e| e.is_active()) else {
                return Outcome::fail("Esse dispositivo não está ligado agora.");
            };
            match be.test_tone(&ep.id) {
                Ok(()) => Outcome::ok(format!("Toquei um som de teste em {}.", ep.short_name())),
                Err(e) => Outcome::fail(format!("Não consegui tocar em {}: {e}", ep.short_name())),
            }
        }
        AudioCommand::OpenPairing => match be.open_pairing() {
            Ok(()) => Outcome::ok("Abri as configurações de Bluetooth do Windows: o pareamento de um aparelho novo é feito por lá."),
            Err(e) => Outcome::fail(format!("Não consegui abrir as configurações de Bluetooth: {e}")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::model::tests::ep;
    use crate::audio::model::{EndpointState as S, FormFactor as F};
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake {
        eps: Vec<Endpoint>,
        vols: HashMap<String, (f32, bool)>,
        sessions: Vec<AppSession>,
        ignore_default: bool,
        /// Simula o Windows aceitando console/multimídia mas não comunicação.
        ignore_comms: bool,
        bt_ok: bool,
        tones: Vec<String>,
        slept: u64,
    }

    impl AudioBackend for Fake {
        fn endpoints(&mut self) -> Result<Vec<Endpoint>, String> {
            Ok(self.eps.clone())
        }
        fn set_default(&mut self, id: &str, console: bool, comms: bool) -> Result<(), String> {
            if self.ignore_default {
                return Ok(());
            }
            let flow = self.eps.iter().find(|e| e.id == id).ok_or("sem id")?.flow;
            for e in self.eps.iter_mut().filter(|e| e.flow == flow) {
                if console {
                    e.default_console = e.id == id;
                }
                if comms && !self.ignore_comms {
                    e.default_comms = e.id == id;
                }
            }
            Ok(())
        }
        fn volume(&mut self, id: &str) -> Result<(f32, bool), String> {
            self.vols.get(id).copied().ok_or("sem volume".into())
        }
        fn set_volume(&mut self, id: &str, v: f32) -> Result<(), String> {
            self.vols.entry(id.into()).or_insert((0.0, false)).0 = v;
            Ok(())
        }
        fn set_mute(&mut self, id: &str, m: bool) -> Result<(), String> {
            self.vols.entry(id.into()).or_insert((0.0, false)).1 = m;
            Ok(())
        }
        fn sessions(&mut self) -> Result<Vec<AppSession>, String> {
            Ok(self.sessions.clone())
        }
        fn set_session_volume(&mut self, p: &str, v: f32) -> Result<(), String> {
            self.sessions.iter_mut().filter(|s| s.process == p).for_each(|s| s.volume = v);
            Ok(())
        }
        fn set_session_mute(&mut self, p: &str, m: bool) -> Result<(), String> {
            self.sessions.iter_mut().filter(|s| s.process == p).for_each(|s| s.muted = m);
            Ok(())
        }
        fn bluetooth(&mut self, id: &str, connect: bool) -> Result<(), String> {
            if !self.bt_ok {
                return Err("sem resposta".into());
            }
            let c = self.eps.iter().find(|e| e.id == id).and_then(|e| e.container.clone());
            for e in self.eps.iter_mut().filter(|e| e.id == id || c.is_some() && e.container == c) {
                e.state = if connect { S::Active } else { S::Unplugged };
            }
            Ok(())
        }
        fn test_tone(&mut self, id: &str) -> Result<(), String> {
            self.tones.push(id.into());
            Ok(())
        }
        fn open_pairing(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn sleep_ms(&mut self, ms: u64) {
            self.slept += ms;
        }
    }

    fn fake() -> Fake {
        let mut fone = ep("fone", "Headphones (High Definition Audio Device)", Flow::Render, Bus::Internal, F::Headphones, S::Active);
        fone.device = "Fone P2".into();
        fone.default_console = true;
        fone.default_comms = true;
        let caixa = ep("caixa", "Caixa", Flow::Render, Bus::Internal, F::Speakers, S::Active);
        let mut jbl = ep("jbl", "JBL Flip", Flow::Render, Bus::BluetoothStereo, F::Speakers, S::Unplugged);
        jbl.container = Some("cj".into());
        let mut jbl_hf = ep("jbl-hf", "JBL Flip Hands-Free", Flow::Render, Bus::BluetoothHandsFree, F::Headset, S::Unplugged);
        jbl_hf.container = Some("cj".into());
        let mut jbl_mic = ep("jbl-mic", "JBL Flip Hands-Free", Flow::Capture, Bus::BluetoothHandsFree, F::Headset, S::Unplugged);
        jbl_mic.container = Some("cj".into());
        let mut mic = ep("mic", "Microfone (C922)", Flow::Capture, Bus::Usb, F::Microphone, S::Active);
        mic.default_console = true;
        mic.default_comms = true;
        let mut f = Fake { eps: vec![fone, caixa, jbl, jbl_hf, jbl_mic, mic], bt_ok: true, ..Default::default() };
        f.vols.insert("fone".into(), (0.6, false));
        f.vols.insert("mic".into(), (0.5, false));
        f.sessions.push(AppSession { process: "spotify".into(), display: "spotify".into(), volume: 1.0, muted: false });
        f
    }

    fn run(f: &mut Fake, p: &mut AudioPrefs, text: &str) -> Outcome {
        let cmd = super::super::command::parse(text).unwrap_or_else(|| panic!("parse: {text}"));
        execute(&cmd, f, p)
    }

    fn default_id(f: &Fake, flow: Flow) -> String {
        f.eps.iter().find(|e| e.flow == flow && e.default_console).unwrap().id.clone()
    }

    #[test]
    fn troca_global_confirmada_e_volta_como_estava() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "usa a caixa");
        assert!(o.ok, "{}", o.message);
        assert!(o.message.contains("Saída trocada para Caixa"));
        assert!(o.message.contains("eco"), "caixa + microfone da webcam: avisa eco");
        assert_eq!(default_id(&f, Flow::Render), "caixa");
        assert_eq!(p.owned_render.as_deref(), Some("caixa"));
        let o = run(&mut f, &mut p, "volta como estava");
        assert!(o.ok, "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "fone");
        assert!(p.history.is_empty());
    }

    #[test]
    fn troca_nao_confirmada_nao_mente() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.ignore_default = true;
        let o = run(&mut f, &mut p, "usa a caixa");
        assert!(!o.ok);
        assert!(o.message.contains("não se confirmou"));
        assert!(p.history.is_empty());
    }

    #[test]
    fn conecta_jbl_em_viva_voz() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "JARVIS, conecta na minha JBL e vamos conversar no viva-voz");
        assert!(o.ok, "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "jbl-hf");
        assert_eq!(default_id(&f, Flow::Capture), "jbl-mic");
        assert!(o.message.contains("qualidade de ligação"));
        assert!(f.slept > 0);
        // Volta ao fone com fio sem desconectar nada.
        let o = run(&mut f, &mut p, "volta pro fone");
        assert!(o.ok, "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "fone");
    }

    #[test]
    fn viva_voz_desfaz_com_um_comando() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        assert!(run(&mut f, &mut p, "conecta na JBL e vamos conversar no viva-voz").ok);
        assert_eq!(p.history.len(), 1, "um comando = um passo de desfazer");
        let o = run(&mut f, &mut p, "volta como estava");
        assert!(o.ok, "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "fone");
        assert_eq!(default_id(&f, Flow::Capture), "mic");
    }

    #[test]
    fn troca_parcial_relata_estado_real_e_pode_ser_desfeita() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.ignore_comms = true;
        let o = run(&mut f, &mut p, "usa a caixa");
        assert!(!o.ok);
        assert!(o.message.contains("comunicação"), "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "caixa");
        assert_eq!(p.history.len(), 1);
        f.ignore_comms = false;
        assert!(run(&mut f, &mut p, "volta como estava").ok);
        assert_eq!(default_id(&f, Flow::Render), "fone");
    }

    #[test]
    fn microfone_ilegivel_nao_vira_dez_por_cento() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.vols.remove("mic");
        let o = run(&mut f, &mut p, "aumenta o volume do microfone");
        assert!(!o.ok, "{}", o.message);
        assert!(!f.vols.contains_key("mic"));
    }

    #[test]
    fn escolhas_iguais_ficam_numeradas() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.eps.push(ep("caixa2", "Caixa", Flow::Render, Bus::Internal, F::Speakers, S::Active));
        let o = run(&mut f, &mut p, "usa a caixa");
        assert_ne!(o.choices[0].label, o.choices[1].label);
    }

    #[test]
    fn bluetooth_que_nao_conecta() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.bt_ok = false;
        let o = run(&mut f, &mut p, "conecta na JBL");
        assert!(!o.ok);
        assert!(o.message.contains("parear"));
        assert_eq!(default_id(&f, Flow::Render), "fone");
    }

    #[test]
    fn so_a_voz_do_jarvis() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "só sua voz na caixa");
        assert!(o.ok, "{}", o.message);
        assert_eq!(p.jarvis_output.as_deref(), Some("caixa"));
        assert_eq!(f.tones, vec!["caixa".to_string()]);
        assert_eq!(default_id(&f, Flow::Render), "fone", "padrão do Windows intacto");
        let o = run(&mut f, &mut p, "sua voz no padrão");
        assert!(o.ok);
        assert_eq!(p.jarvis_output, None);
    }

    #[test]
    fn duplicados_viram_escolhas() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        f.eps.push(ep("caixa2", "Caixa", Flow::Render, Bus::Internal, F::Speakers, S::Active));
        let o = run(&mut f, &mut p, "usa a caixa");
        assert!(!o.ok);
        assert_eq!(o.choices.len(), 2);
        let o = execute(&o.choices[1].command.clone(), &mut f, &mut p);
        assert!(o.ok, "{}", o.message);
        assert_eq!(default_id(&f, Flow::Render), "caixa2");
    }

    #[test]
    fn volume_com_teto_seguro() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "volume 40%");
        assert!(o.ok && o.message.starts_with("Volume em 40%"), "{}", o.message);
        let o = run(&mut f, &mut p, "volume 100");
        assert!(o.message.contains("Volume em 80%") && o.message.contains("máximo seguro"), "{}", o.message);
        let o = run(&mut f, &mut p, "aumenta o volume");
        assert!(o.message.contains("Já está no volume máximo"), "{}", o.message);
        let o = execute(&AudioCommand::Volume { app: None, change: VolumeChange::Set(100), manual: true }, &mut f, &mut p);
        assert!(o.message.starts_with("Volume em 100%"), "deslizante manual não tem teto: {}", o.message);
        let o = run(&mut f, &mut p, "volume do microfone 70%");
        assert!(o.ok);
        assert_eq!(f.vols["mic"].0, 0.7);
        assert_eq!(f.vols["fone"].0, 1.0, "microfone não mexe na saída");
    }

    #[test]
    fn apps() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "silencia o Spotify");
        assert!(o.ok && f.sessions[0].muted, "{}", o.message);
        assert_eq!(o.message, "Spotify silenciado.");
        let o = run(&mut f, &mut p, "volume do spotify 30");
        assert!(o.ok, "{}", o.message);
        assert!((f.sessions[0].volume - 0.3).abs() < 1e-6);
        assert!(!f.sessions[0].muted, "volume acima de zero tira do mudo");
        let o = run(&mut f, &mut p, "silencia o discord");
        assert!(!o.ok && o.message.contains("discord"));
    }

    #[test]
    fn reduzir_e_restaurar_respeitam_mudanca_manual() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "diminui o volume de tudo");
        assert!(o.ok, "{}", o.message);
        assert!((f.vols["fone"].0 - 0.3).abs() < 1e-6);
        let o = run(&mut f, &mut p, "restaura o volume");
        assert!(o.ok);
        assert!((f.vols["fone"].0 - 0.6).abs() < 1e-6);
        // Usuário muda à mão depois da redução: não é sobrescrito.
        run(&mut f, &mut p, "diminui o volume de tudo");
        f.vols.get_mut("fone").unwrap().0 = 0.45;
        let o = run(&mut f, &mut p, "restaura o volume");
        assert!(o.message.contains("deixei como está"), "{}", o.message);
        assert!((f.vols["fone"].0 - 0.45).abs() < 1e-6);
    }

    #[test]
    fn restaurar_sem_historico() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        assert!(!run(&mut f, &mut p, "volta como estava").ok);
        assert!(run(&mut f, &mut p, "restaura o volume").message.contains("Não há volume"));
    }

    #[test]
    fn lista_e_fone_inexistente() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        let o = run(&mut f, &mut p, "quais saídas estão disponíveis?");
        assert!(o.message.contains("Headphones (High Definition Audio Device) (Fone com fio), em uso"), "{}", o.message);
        assert!(o.message.contains("Bluetooth pareados, desconectados: JBL Flip"), "{}", o.message);
        // Sem nenhum fone no inventário: explica a saída compartilhada da placa de som.
        f.eps.retain(|e| !e.is_headphones_like());
        let o = run(&mut f, &mut p, "volta pro fone");
        assert!(!o.ok);
        assert!(o.message.contains("mesma saída"), "{}", o.message);
    }

    #[test]
    fn desconectar() {
        let (mut f, mut p) = (fake(), AudioPrefs::default());
        run(&mut f, &mut p, "conecta na JBL");
        let o = run(&mut f, &mut p, "desconecta a JBL");
        assert!(o.ok, "{}", o.message);
        assert!(!f.eps.iter().find(|e| e.id == "jbl").unwrap().is_active());
        let o = run(&mut f, &mut p, "desconecta o fone");
        assert!(!o.ok);
    }
}
