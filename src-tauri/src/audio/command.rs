//! Comandos locais de áudio em pt-BR → `AudioCommand` (sem rede, sem IA).

use super::model::Flow;
use super::resolve::{fold, Profile};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    /// Muda o padrão do Windows (todos os aplicativos).
    Global,
    /// Muda só o dispositivo usado pelo JARVIS.
    JarvisOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum VolumeChange {
    Set(u8),
    /// Sobe N pontos percentuais.
    Up(u8),
    /// Desce N pontos percentuais.
    Down(u8),
}

/// Passo padrão de "aumenta/abaixa o volume".
pub const DEFAULT_STEP: u8 = 10;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AudioCommand {
    List { flow: Flow },
    #[serde(rename_all = "camelCase")]
    SetDevice { flow: Flow, target: String, scope: Scope, profile: Profile },
    /// Volta a rota do JARVIS a seguir o padrão do Windows.
    #[serde(rename_all = "camelCase")]
    FollowSystem { flow: Flow },
    #[serde(rename_all = "camelCase")]
    Connect { target: String, profile: Profile, then_use: bool },
    Disconnect { target: String },
    /// Volta aos padrões anteriores à última troca.
    Restore,
    /// `manual`: controle deslizante da interface (sem teto de volume seguro).
    Volume { app: Option<String>, change: VolumeChange, manual: bool },
    Mute { app: Option<String>, mute: bool },
    MicVolume { change: VolumeChange },
    ReduceAll,
    RestoreVolumes,
    TestTone { target: String },
    OpenPairing,
}

fn has(t: &str, w: &str) -> bool {
    t.split(' ').any(|x| x == w)
}

fn any(t: &str, ws: &[&str]) -> bool {
    ws.iter().any(|w| has(t, w))
}

fn phrase(t: &str, p: &str) -> bool {
    format!(" {t} ").contains(&format!(" {p} "))
}

const UP: &[&str] = &["aumenta", "aumentar", "aumente", "sobe", "subir", "suba"];
const DOWN: &[&str] = &["diminui", "diminuir", "diminua", "abaixa", "abaixar", "abaixe", "baixa", "baixar", "reduz", "reduzir", "reduza"];

/// Verbo explícito manda na direção; número depois de "pra/até" é destino, senão é passo
/// ("aumenta em 10", "abaixa 5 pontos"). Sem verbo, número é o nível. "alto"/"baixo" soltos
/// não são comando ("abaixa que tá alto" abaixa; "tá muito baixo" não faz nada).
fn change(t: &str) -> Option<VolumeChange> {
    let words: Vec<&str> = t.split(' ').collect();
    let up = any(t, UP) || phrase(t, "mais alto");
    let down = any(t, DOWN) || phrase(t, "mais baixo");
    let num = words
        .iter()
        .enumerate()
        .find_map(|(i, w)| w.trim_end_matches('%').parse::<u32>().ok().map(|n| (i, n.min(100) as u8)));
    match num {
        Some((i, n)) if up || down => {
            let prev = if i > 0 { words[i - 1] } else { "" };
            if ["pra", "para", "ate", "a"].contains(&prev) {
                Some(VolumeChange::Set(n))
            } else if up {
                Some(VolumeChange::Up(n))
            } else {
                Some(VolumeChange::Down(n))
            }
        }
        Some((_, n)) => Some(VolumeChange::Set(n)),
        None if up => Some(VolumeChange::Up(DEFAULT_STEP)),
        None if down => Some(VolumeChange::Down(DEFAULT_STEP)),
        None => None,
    }
}

/// Palavras que não fazem parte do nome do dispositivo/aplicativo.
const FILLER: &[&str] = &[
    "volta", "voltar", "usa", "usar", "use", "toca", "tocar", "muda", "mudar", "troca", "trocar", "coloca",
    "colocar", "joga", "jogar", "passa", "passar", "manda", "mandar", "saida", "audio", "som", "o", "a",
    "os", "as", "pro", "pra", "para", "no", "na", "nos", "nas", "de", "do", "da", "em", "minha", "meu",
    "sua", "seu", "so", "voz", "agora", "por", "favor", "e", "vamos", "conversar", "viva", "quero",
    "ouvir", "conecta", "conectar", "liga", "ligar", "desconecta", "desconectar", "microfone", "entrada",
    "apenas", "voce", "jarvis", "estereo", "musica", "chamada", "testa", "testar", "teste", "toque",
    "silencia", "silenciar", "muta", "mutar", "desmuta", "desmutar", "tira", "volume", "mudo", "ativa",
    "aumenta", "diminui", "abaixa", "sobe", "baixa", "reduz", "deixa", "ai", "pelo", "pela", "ouve", "ta", "esta", "muito", "alto", "baixo", "mais", "menos", "pouco", "um", "pontos", "ponto", "cento",
];

fn rest(t: &str) -> String {
    t.split(' ')
        .filter(|w| !FILLER.contains(w) && w.parse::<u32>().is_err() && !w.ends_with('%'))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Aplicativo citado ("do Spotify"); "tudo", "PC" etc. significam o sistema.
fn app_name(t: &str) -> Option<String> {
    // "abaixa o volume que tá alto": o que vem depois de "que" é comentário, não nome de app.
    let main = t.split(" que ").next().unwrap_or(t);
    let r = rest(main);
    let system = ["tudo", "pc", "computador", "sistema", "geral", "windows", "todos", "som", ""];
    if system.contains(&r.as_str()) { None } else { Some(r) }
}

fn profile(t: &str) -> Profile {
    if phrase(t, "viva voz") || any(t, &["chamada", "conversar", "ligacao", "reuniao"]) {
        Profile::HandsFree
    } else if any(t, &["estereo", "musica"]) {
        Profile::Stereo
    } else {
        Profile::Any
    }
}

fn jarvis_only(t: &str) -> bool {
    ["so sua voz", "so a sua voz", "apenas sua voz", "so voce", "so pra voce", "so para voce", "so o jarvis", "sua voz"]
        .iter()
        .any(|p| phrase(t, p))
}

pub fn parse(text: &str) -> Option<AudioCommand> {
    let mut t = fold(text);
    for pre in ["ei jarvis ", "jarvis "] {
        if let Some(s) = t.strip_prefix(pre) {
            t = s.to_string();
        }
    }
    let t = t.trim_end_matches(" por favor").trim().to_string();
    if t.is_empty() {
        return None;
    }

    if any(&t, &["parear", "parea", "emparelhar", "emparelha"]) {
        return Some(AudioCommand::OpenPairing);
    }
    if any(&t, &["quais", "lista", "listar", "mostra", "mostrar"]) {
        if any(&t, &["entrada", "entradas", "microfone", "microfones"]) {
            return Some(AudioCommand::List { flow: Flow::Capture });
        }
        if any(&t, &["saida", "saidas", "caixas", "fones", "dispositivos", "audio", "som"]) {
            return Some(AudioCommand::List { flow: Flow::Render });
        }
    }
    if any(&t, &["testa", "testar", "teste"]) && any(&t, &["som", "saida", "audio"]) {
        let target = rest(&t);
        return Some(AudioCommand::TestTone { target: if target.is_empty() { "padrao".into() } else { target } });
    }
    if any(&t, &["desconecta", "desconectar"]) {
        let target = rest(&t);
        return (!target.is_empty()).then_some(AudioCommand::Disconnect { target });
    }
    if any(&t, &["conecta", "conectar"]) || t.starts_with("liga ") {
        let target = rest(&t);
        if target.is_empty() {
            return None;
        }
        return Some(AudioCommand::Connect { target, profile: profile(&t), then_use: true });
    }
    if has(&t, "microfone") && any(&t, &["volume", "sensibilidade", "ganho"]) {
        return change(&t).map(|change| AudioCommand::MicVolume { change });
    }
    // Volumes: restaurar, reduzir tudo, mudo, nível.
    if any(&t, &["restaura", "restaurar", "volta", "voltar", "desfaz"]) && has(&t, "volume") {
        return Some(AudioCommand::RestoreVolumes);
    }
    if any(&t, &["diminui", "abaixa", "reduz", "baixa"]) && any(&t, &["tudo", "todos"]) {
        return Some(AudioCommand::ReduceAll);
    }
    if any(&t, &["desmuta", "desmutar", "dessilencia"]) || phrase(&t, "volta o som") || phrase(&t, "tira do mudo") || phrase(&t, "ativa o som") {
        return Some(AudioCommand::Mute { app: app_name(&t), mute: false });
    }
    if any(&t, &["silencia", "silenciar", "muta", "mutar", "mudo"]) || phrase(&t, "tira o som") {
        return Some(AudioCommand::Mute { app: app_name(&t), mute: true });
    }
    if (has(&t, "volume") || has(&t, "som"))
        && let Some(change) = change(&t)
    {
        return Some(AudioCommand::Volume { app: app_name(&t), change, manual: false });
    }
    // Voltar ao que era antes da última troca: exige falar de áudio/dispositivo ("toca a música
    // anterior" e "desfaz o que acabou de fazer" não são isto).
    let audio_noun = any(&t, &["audio", "som", "saida", "saidas", "entrada", "dispositivo", "dispositivos", "fone", "caixa", "microfone", "troca"]);
    let undo = phrase(&t, "como estava") || any(&t, &["anterior", "restaura", "restaurar", "desfaz", "desfazer"]);
    if undo && !has(&t, "volume") && (audio_noun || t == "volta como estava" || t == "volta tudo como estava") {
        return Some(AudioCommand::Restore);
    }
    // Troca de dispositivo.
    // Verbos fortes bastam; os genéricos ("toca", "coloca", "passa"…) só com "no/na <aparelho>"
    // ou falando de som, para conversa comum não virar troca de dispositivo.
    let strong = any(&t, &["usa", "usar", "use", "muda", "mudar", "troca", "trocar", "volta", "voltar"]);
    let weak = any(&t, &["toca", "tocar", "coloca", "colocar", "joga", "passa", "manda", "sai"])
        && (any(&t, &["no", "na", "nos", "nas"]) || any(&t, &["som", "audio", "saida"]));
    let verb = strong || weak;
    if verb || jarvis_only(&t) {
        let scope = if jarvis_only(&t) { Scope::JarvisOnly } else { Scope::Global };
        let flow = if any(&t, &["microfone", "entrada"]) { Flow::Capture } else { Flow::Render };
        if scope == Scope::JarvisOnly && any(&t, &["padrao", "windows", "normal"]) {
            return Some(AudioCommand::FollowSystem { flow });
        }
        let target = rest(&t);
        if target.is_empty() {
            return None;
        }
        return Some(AudioCommand::SetDevice { flow, target, scope, profile: profile(&t) });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use AudioCommand as C;

    fn p(s: &str) -> AudioCommand {
        parse(s).unwrap_or_else(|| panic!("não entendeu: {s}"))
    }

    #[test]
    fn exemplos_da_especificacao() {
        assert_eq!(
            p("JARVIS, conecta na minha JBL e vamos conversar no viva-voz"),
            C::Connect { target: "jbl".into(), profile: Profile::HandsFree, then_use: true }
        );
        assert_eq!(
            p("volta pro fone"),
            C::SetDevice { flow: Flow::Render, target: "fone".into(), scope: Scope::Global, profile: Profile::Any }
        );
        assert_eq!(
            p("só sua voz na caixa"),
            C::SetDevice { flow: Flow::Render, target: "caixa".into(), scope: Scope::JarvisOnly, profile: Profile::Any }
        );
        assert_eq!(
            p("usa o microfone do PC"),
            C::SetDevice { flow: Flow::Capture, target: "pc".into(), scope: Scope::Global, profile: Profile::Any }
        );
        assert_eq!(p("volume 40%"), C::Volume { app: None, change: VolumeChange::Set(40), manual: false });
        assert_eq!(p("silencia o Spotify"), C::Mute { app: Some("spotify".into()), mute: true });
        assert_eq!(p("quais saídas estão disponíveis?"), C::List { flow: Flow::Render });
        assert_eq!(p("JARVIS, diminui o volume de tudo, por favor"), C::ReduceAll);
    }

    #[test]
    fn volume_e_mudo() {
        assert_eq!(p("aumenta o volume"), C::Volume { app: None, change: VolumeChange::Up(10), manual: false });
        assert_eq!(p("abaixa o som"), C::Volume { app: None, change: VolumeChange::Down(10), manual: false });
        assert_eq!(
            p("volume do spotify 30"),
            C::Volume { app: Some("spotify".into()), change: VolumeChange::Set(30), manual: false }
        );
        assert_eq!(p("volume 250"), C::Volume { app: None, change: VolumeChange::Set(100), manual: false });
        assert_eq!(p("muta o pc"), C::Mute { app: None, mute: true });
        assert_eq!(p("volta o som"), C::Mute { app: None, mute: false });
        assert_eq!(p("desmuta o discord"), C::Mute { app: Some("discord".into()), mute: false });
        assert_eq!(p("restaura o volume"), C::RestoreVolumes);
        assert_eq!(p("volume do microfone 70%"), C::MicVolume { change: VolumeChange::Set(70) });
        assert_eq!(p("aumenta o volume do microfone"), C::MicVolume { change: VolumeChange::Up(10) });
    }

    #[test]
    fn dispositivos() {
        assert_eq!(p("quais microfones tenho?"), C::List { flow: Flow::Capture });
        assert_eq!(p("volta como estava"), C::Restore);
        assert_eq!(p("desconecta a JBL"), C::Disconnect { target: "jbl".into() });
        assert_eq!(p("quero parear um fone novo"), C::OpenPairing);
        assert_eq!(
            p("toca música na JBL em estéreo"),
            C::SetDevice { flow: Flow::Render, target: "jbl".into(), scope: Scope::Global, profile: Profile::Stereo }
        );
        assert_eq!(p("testa o som da caixa"), C::TestTone { target: "caixa".into() });
        assert_eq!(p("sua voz no padrão"), C::FollowSystem { flow: Flow::Render });
        assert_eq!(
            p("só você ouvir pelo microfone da webcam"),
            C::SetDevice { flow: Flow::Capture, target: "webcam".into(), scope: Scope::JarvisOnly, profile: Profile::Any }
        );
        assert_eq!(p("só você no microfone padrão"), C::FollowSystem { flow: Flow::Capture });
    }

    #[test]
    fn fala_comum_nao_vira_comando_de_audio() {
        assert_eq!(parse("toca a música anterior"), None);
        assert_eq!(parse("desfaz o que acabou de fazer"), None);
        assert_eq!(parse("tá muito baixo"), None);
        assert_eq!(p("volta o áudio como estava"), C::Restore);
        assert_eq!(p("volta pro dispositivo anterior"), C::Restore);
    }

    #[test]
    fn direcao_do_volume() {
        assert_eq!(p("aumenta o volume em 10"), C::Volume { app: None, change: VolumeChange::Up(10), manual: false });
        assert_eq!(p("aumenta o volume pra 60"), C::Volume { app: None, change: VolumeChange::Set(60), manual: false });
        assert_eq!(p("abaixa o volume que tá alto"), C::Volume { app: None, change: VolumeChange::Down(10), manual: false });
        assert_eq!(p("volume mais alto"), C::Volume { app: None, change: VolumeChange::Up(10), manual: false });
        assert_eq!(p("diminui o som em 5 pontos"), C::Volume { app: None, change: VolumeChange::Down(5), manual: false });
    }

    /// Mesmo formato JSON que `src/lib/audio.ts` monta para os botões da aba Áudio.
    #[test]
    fn formato_json_do_contrato_com_a_interface() {
        let j = |c: &AudioCommand| serde_json::to_string(c).unwrap();
        assert_eq!(
            j(&C::SetDevice { flow: Flow::Capture, target: "id:x".into(), scope: Scope::JarvisOnly, profile: Profile::Any }),
            r#"{"type":"setDevice","flow":"capture","target":"id:x","scope":"jarvisOnly","profile":"any"}"#
        );
        assert_eq!(
            j(&C::Volume { app: None, change: VolumeChange::Set(40), manual: true }),
            r#"{"type":"volume","app":null,"change":{"kind":"set","value":40},"manual":true}"#
        );
        assert_eq!(
            j(&C::Connect { target: "id:x".into(), profile: Profile::Any, then_use: false }),
            r#"{"type":"connect","target":"id:x","profile":"any","thenUse":false}"#
        );
        assert_eq!(j(&C::FollowSystem { flow: Flow::Render }), r#"{"type":"followSystem","flow":"render"}"#);
        assert_eq!(j(&C::MicVolume { change: VolumeChange::Set(5) }), r#"{"type":"micVolume","change":{"kind":"set","value":5}}"#);
        let back: AudioCommand = serde_json::from_str(r#"{"type":"mute","app":"spotify","mute":true}"#).unwrap();
        assert_eq!(back, C::Mute { app: Some("spotify".into()), mute: true });
    }

    #[test]
    fn nao_entende_conversa_qualquer() {
        assert_eq!(parse("que horas são"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("conecta"), None);
        assert_eq!(parse("volta"), None);
    }
}
