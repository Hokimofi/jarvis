//! Nome falado ("JBL", "fone", "microfone do PC") → endpoint.

use super::model::{Bus, Endpoint, FormFactor, Flow};
use super::prefs::AudioPrefs;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    #[default]
    Any,
    Stereo,
    HandsFree,
}

#[derive(Debug, PartialEq)]
pub enum Resolution {
    One(Endpoint),
    Ambiguous(Vec<Endpoint>),
    NotFound,
}

/// Prefixo que designa um endpoint exato (usado pelos botões e pelas escolhas).
pub const ID_PREFIX: &str = "id:";

/// Minúsculas, sem acentos, pontuação vira espaço, espaços colapsados.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

const STOP: &[&str] = &[
    "o", "a", "os", "as", "do", "da", "dos", "das", "de", "no", "na", "nos", "nas", "meu", "minha", "meus",
    "minhas", "pro", "pra", "para", "em", "um", "uma", "seu", "sua", "pelo", "pela",
];

/// `fold` sem artigos/preposições/possessivos.
pub fn key(s: &str) -> String {
    fold(s).split(' ').filter(|w| !STOP.contains(w)).collect::<Vec<_>>().join(" ")
}

fn words(s: &str) -> Vec<String> {
    key(s).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Categoria genérica falada.
fn category(q: &[String], flow: Flow, e: &Endpoint) -> Option<bool> {
    let has = |ws: &[&str]| q.iter().any(|w| ws.contains(&w.as_str()));
    if has(&["fone", "fones", "headphone", "headphones", "headset"]) {
        return Some(e.is_headphones_like());
    }
    if has(&["caixa", "caixinha", "caixas", "speaker", "falante", "falantes", "altofalante"]) {
        return Some(e.form == FormFactor::Speakers || e.form == FormFactor::LineLevel);
    }
    if has(&["hdmi", "tv", "televisao", "monitor"]) {
        return Some(e.form == FormFactor::DigitalDisplay);
    }
    if has(&["bluetooth"]) {
        return Some(e.bus.is_bluetooth());
    }
    if has(&["webcam", "camera"]) {
        return Some(fold(&e.name).contains("cam"));
    }
    if flow == Flow::Capture && has(&["pc", "computador", "notebook", "interno", "placa"]) {
        return Some(matches!(e.bus, Bus::Internal | Bus::Usb) && !fold(&e.name).contains("cam"));
    }
    None
}

/// Estéreo e viva-voz do mesmo aparelho contam como um só: fica o do perfil pedido.
fn collapse_profiles(mut v: Vec<Endpoint>, profile: Profile) -> Vec<Endpoint> {
    let want_hf = profile == Profile::HandsFree;
    let twin = |e: &Endpoint, v: &[Endpoint]| {
        e.container.is_some()
            && v.iter().any(|o| o.id != e.id && o.container == e.container && o.bus.is_bluetooth() && o.bus != e.bus)
    };
    let snapshot = v.clone();
    v.retain(|e| {
        if !e.bus.is_bluetooth() || !twin(e, &snapshot) {
            return true;
        }
        (e.bus == Bus::BluetoothHandsFree) == want_hf
    });
    if want_hf {
        // Viva-voz pedido: aparelho Bluetooth sem endpoint de chamada não serve.
        let hf: Vec<Endpoint> = v.iter().filter(|e| e.bus == Bus::BluetoothHandsFree).cloned().collect();
        if !hf.is_empty() {
            return hf;
        }
    }
    v
}

fn decide(v: Vec<Endpoint>, profile: Profile) -> Resolution {
    let mut v = collapse_profiles(v, profile);
    if v.len() > 1 && v.iter().any(|e| e.bus != Bus::Virtual) {
        v.retain(|e| e.bus != Bus::Virtual);
    }
    match v.len() {
        0 => Resolution::NotFound,
        1 => Resolution::One(v.remove(0)),
        _ => {
            // Entre vários, os ligados têm prioridade; um só ligado é ele, vários ligados → perguntar.
            let active: Vec<Endpoint> = v.iter().filter(|e| e.is_active()).cloned().collect();
            match active.len() {
                0 => Resolution::Ambiguous(v),
                1 => Resolution::One(active.into_iter().next().expect("um")),
                _ => Resolution::Ambiguous(active),
            }
        }
    }
}

pub fn resolve(query: &str, flow: Flow, eps: &[Endpoint], prefs: &AudioPrefs, profile: Profile) -> Resolution {
    let cands: Vec<&Endpoint> = eps.iter().filter(|e| e.flow == flow && e.is_usable()).collect();
    if let Some(id) = query.strip_prefix(ID_PREFIX) {
        return match cands.iter().find(|e| e.id == id) {
            Some(e) => Resolution::One((*e).clone()),
            None => Resolution::NotFound,
        };
    }
    let q = key(query);
    if q.is_empty() {
        return Resolution::NotFound;
    }
    let qw = words(query);
    let by_alias = |exact: bool| -> Vec<Endpoint> {
        let mut out: Vec<Endpoint> = Vec::new();
        for a in &prefs.aliases {
            let k = key(&a.name);
            let hit = if exact { k == q } else { !k.is_empty() && (q.contains(&k) || k.contains(&q)) };
            if !hit {
                continue;
            }
            // O apelido pode ter sido dado à saída e ser usado para a entrada do mesmo aparelho.
            let target = eps.iter().find(|e| e.id == a.endpoint_id);
            for e in &cands {
                let same = e.id == a.endpoint_id
                    || target.is_some_and(|t| t.container.is_some() && t.container == e.container);
                if same && !out.iter().any(|o| o.id == e.id) {
                    out.push((*e).clone());
                }
            }
        }
        out
    };
    for exact in [true, false] {
        let v = by_alias(exact);
        if !v.is_empty() {
            return decide(v, profile);
        }
    }
    // O endpoint de viva-voz se declara "headset" mesmo numa caixa Bluetooth: vale a forma do par estéreo.
    let judged = |e: &Endpoint| {
        let twin = eps.iter().find(|t| {
            e.bus == Bus::BluetoothHandsFree && t.bus == Bus::BluetoothStereo && t.container.is_some() && t.container == e.container
        });
        let mut probe = twin.cloned().unwrap_or_else(|| e.clone());
        probe.flow = e.flow;
        category(&qw, flow, &probe) == Some(true)
    };
    let by_cat: Vec<Endpoint> = cands.iter().filter(|e| judged(e)).map(|e| (*e).clone()).collect();
    // Palavra genérica ("fone", "caixa"): vale a categoria, não o nome ("Fone de ouvido (JBL)").
    if !by_cat.is_empty() && qw.iter().all(|w| GENERIC.contains(&w.as_str())) {
        return decide(by_cat, profile);
    }
    let by_name: Vec<Endpoint> = cands
        .iter()
        .filter(|e| {
            let n = key(&format!("{} {}", e.name, e.device));
            let nw: Vec<&str> = n.split(' ').collect();
            qw.iter().all(|w| nw.contains(&w.as_str()))
        })
        .map(|e| (*e).clone())
        .collect();
    if !by_name.is_empty() {
        return decide(by_name, profile);
    }
    // Palavras soltas que não são nome de aparelho nem categoria ("lembrete", "filme"): não adivinhar.
    Resolution::NotFound
}

const GENERIC: &[&str] = &[
    "fone", "fones", "headphone", "headphones", "headset", "caixa", "caixinha", "caixas", "speaker", "falante",
    "falantes", "alto", "altofalante", "hdmi", "tv", "televisao", "monitor", "bluetooth", "webcam", "camera", "pc",
    "computador", "notebook", "interno", "placa", "microfone", "ouvido",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::model::tests::ep;
    use crate::audio::model::EndpointState as S;
    use crate::audio::prefs::Alias;

    fn inventory() -> Vec<Endpoint> {
        let mut jbl = ep("jbl-st", "Fones de ouvido (JBL Tune 510BT)", Flow::Render, Bus::BluetoothStereo, FormFactor::Headphones, S::Unplugged);
        jbl.device = "JBL Tune 510BT".into();
        jbl.container = Some("c-jbl".into());
        let mut jbl_hf = ep("jbl-hf", "Fone de ouvido (JBL Tune 510BT Hands-Free)", Flow::Render, Bus::BluetoothHandsFree, FormFactor::Headset, S::Unplugged);
        jbl_hf.device = "JBL Tune 510BT Hands-Free".into();
        jbl_hf.container = Some("c-jbl".into());
        let mut jbl_mic = ep("jbl-mic", "Fone de ouvido (JBL Tune 510BT Hands-Free)", Flow::Capture, Bus::BluetoothHandsFree, FormFactor::Headset, S::Unplugged);
        jbl_mic.container = Some("c-jbl".into());
        vec![
            jbl,
            jbl_hf,
            jbl_mic,
            ep("p2", "Headphones (High Definition Audio Device)", Flow::Render, Bus::Internal, FormFactor::Headphones, S::Active),
            ep("caixa", "Alto-falantes (Realtek)", Flow::Render, Bus::Internal, FormFactor::Speakers, S::Active),
            ep("steam", "Alto-falantes (Steam Streaming Speakers)", Flow::Render, Bus::Virtual, FormFactor::Speakers, S::Active),
            ep("c922", "Microfone (C922 Pro Stream Webcam)", Flow::Capture, Bus::Usb, FormFactor::Microphone, S::Active),
            ep("hdmic", "Microphone (High Definition Audio Device)", Flow::Capture, Bus::Internal, FormFactor::Microphone, S::Active),
        ]
    }

    fn one(r: Resolution) -> String {
        match r {
            Resolution::One(e) => e.id,
            other => panic!("esperava um, veio {other:?}"),
        }
    }

    #[test]
    fn normaliza() {
        assert_eq!(fold("Microfone da Mesa, por favor!"), "microfone da mesa por favor");
        assert_eq!(key("a minha JBL"), "jbl");
        assert_eq!(fold("Ação já"), "acao ja");
    }

    #[test]
    fn por_nome_escolhe_perfil() {
        let p = AudioPrefs::default();
        let eps = inventory();
        assert_eq!(one(resolve("minha JBL", Flow::Render, &eps, &p, Profile::Any)), "jbl-st");
        assert_eq!(one(resolve("JBL", Flow::Render, &eps, &p, Profile::HandsFree)), "jbl-hf");
        assert_eq!(one(resolve("jbl", Flow::Capture, &eps, &p, Profile::HandsFree)), "jbl-mic");
    }

    #[test]
    fn apelido_vale_para_o_aparelho_inteiro() {
        let mut p = AudioPrefs::default();
        p.aliases.push(Alias { name: "Fone azul".into(), endpoint_id: "jbl-st".into(), flow: Flow::Render });
        p.aliases.push(Alias { name: "microfone da mesa".into(), endpoint_id: "hdmic".into(), flow: Flow::Capture });
        let eps = inventory();
        assert_eq!(one(resolve("o fone azul", Flow::Render, &eps, &p, Profile::Any)), "jbl-st");
        assert_eq!(one(resolve("fone azul", Flow::Capture, &eps, &p, Profile::HandsFree)), "jbl-mic");
        assert_eq!(one(resolve("microfone da mesa", Flow::Capture, &eps, &p, Profile::Any)), "hdmic");
    }

    #[test]
    fn categorias() {
        let p = AudioPrefs::default();
        let eps = inventory();
        // fone: P2 ativo vence o Bluetooth desconectado.
        assert_eq!(one(resolve("fone", Flow::Render, &eps, &p, Profile::Any)), "p2");
        // caixa: a virtual da Steam é descartada quando há uma física.
        assert_eq!(one(resolve("caixa", Flow::Render, &eps, &p, Profile::Any)), "caixa");
        assert_eq!(one(resolve("microfone do PC", Flow::Capture, &eps, &p, Profile::Any)), "hdmic");
        assert_eq!(one(resolve("webcam", Flow::Capture, &eps, &p, Profile::Any)), "c922");
        assert_eq!(resolve("geladeira", Flow::Render, &eps, &p, Profile::Any), Resolution::NotFound);
    }

    #[test]
    fn palavras_soltas_nao_viram_categoria() {
        let p = AudioPrefs::default();
        let eps = inventory();
        assert_eq!(resolve("um lembrete pra comprar fone", Flow::Render, &eps, &p, Profile::Any), Resolution::NotFound);
        assert_eq!(resolve("filme na tv", Flow::Render, &eps, &p, Profile::Any), Resolution::NotFound);
    }

    #[test]
    fn duplicados_pedem_escolha() {
        let p = AudioPrefs::default();
        let mut eps = inventory();
        eps.push(ep("p2b", "Headphones (High Definition Audio Device)", Flow::Render, Bus::Internal, FormFactor::Headphones, S::Active));
        match resolve("headphones", Flow::Render, &eps, &p, Profile::Any) {
            Resolution::Ambiguous(v) => assert_eq!(v.len(), 2),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn id_exato() {
        let p = AudioPrefs::default();
        let eps = inventory();
        assert_eq!(one(resolve("id:caixa", Flow::Render, &eps, &p, Profile::Any)), "caixa");
        assert_eq!(resolve("id:caixa", Flow::Capture, &eps, &p, Profile::Any), Resolution::NotFound);
    }
}
