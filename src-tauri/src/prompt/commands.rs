//! Comandos do Modo Prompt e da memória em pt-BR, sem IA. O texto guardado é o original (com acentos).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Start(Option<String>),
    Note(String),
    RemoveLast,
    ReplaceLast(String),
    Undo,
    Finish,
    Copy,
    Save,
    OpenClaude,
    Cancel,
    Remember(String),
    Idea(String),
    Annotate(String),
    Search(String),
}

/// Minúscula sem acento, um caractere por caractere (os índices continuam valendo no original).
fn plain(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'ê' | 'è' => 'e',
        'í' | 'ì' | 'î' => 'i',
        'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ü' | 'ù' => 'u',
        'ç' => 'c',
        other => other,
    }
}

/// Se o texto começa com uma das frases (palavra inteira), devolve o resto no original.
fn after<'a>(text: &'a str, phrases: &[&str]) -> Option<&'a str> {
    for p in phrases {
        let mut it = text.char_indices();
        let mut end = 0;
        let ok = p.chars().all(|pc| match it.next() {
            Some((i, c)) if plain(c) == pc => {
                end = i + c.len_utf8();
                true
            }
            _ => false,
        });
        if ok && text[end..].chars().next().is_none_or(|c| !c.is_alphanumeric()) {
            return Some(text[end..].trim_start_matches([' ', ',', ':', '.', '!', '?', '-']).trim_end());
        }
    }
    None
}

/// Comando exato (só a frase, com pontuação no fim).
fn is(text: &str, phrases: &[&str]) -> bool {
    after(text, phrases).is_some_and(str::is_empty)
}

/// `in_mode`: há um rascunho aberto (aí fala solta vira anotação — decidido por quem chama).
pub fn parse(text: &str, in_mode: bool) -> Option<Command> {
    let mut t = text.trim();
    if let Some(rest) = after(t, &["ei jarvis", "ei, jarvis", "jarvis"]) {
        t = rest;
    }
    if t.is_empty() {
        return None;
    }
    let some = |s: &str| (!s.is_empty()).then(|| s.to_string());

    if let Some(rest) = after(t, &["modo prompt", "entra no modo prompt", "abre o modo prompt", "continua anotando"]) {
        return Some(Command::Start(some(rest)));
    }
    if after(t, &["quero criar um site", "quero criar um prompt", "quero um prompt"]).is_some() {
        return Some(Command::Start(Some(t.to_string())));
    }
    if let Some(rest) = after(t, &["faca um prompt", "faz um prompt", "cria um prompt", "gera um prompt"]) {
        return Some(Command::Start(some(rest)));
    }
    if let Some(rest) = after(t, &["lembra que", "lembre que", "guarda que eu", "memoriza que"]) {
        return some(rest).map(Command::Remember);
    }
    if let Some(rest) = after(t, &["salva essa ideia", "salva a ideia", "guarda essa ideia"]) {
        return Some(Command::Idea(rest.to_string()));
    }
    if let Some(rest) = after(t, &["procura nas minhas notas", "busca nas minhas notas", "procura nas referencias"]) {
        return some(rest).map(Command::Search);
    }
    if let Some(rest) = after(t, &["anota isso", "anota que", "anota ai", "anota"]) {
        return match (in_mode, some(rest)) {
            (true, Some(r)) => Some(Command::Note(r)),
            (false, Some(r)) => Some(Command::Annotate(r)),
            _ => None,
        };
    }
    if !in_mode {
        return None;
    }
    if let Some(rest) = after(t, &["adiciona isso", "adiciona", "acrescenta", "inclui"]) {
        return some(rest).map(Command::Note);
    }
    if let Some(rest) = after(t, &["corrige aquela parte", "troca o ultimo por", "corrige o ultimo para", "na verdade"]) {
        return some(rest.strip_prefix("para ").unwrap_or(rest)).map(Command::ReplaceLast);
    }
    if is(t, &["retira isso", "tira isso", "apaga isso", "remove isso", "retira o ultimo", "tira o ultimo", "apaga o ultimo"]) {
        return Some(Command::RemoveLast);
    }
    if is(t, &["desfaz", "desfazer", "volta atras"]) {
        return Some(Command::Undo);
    }
    if is(t, &["finaliza", "finalizar", "finaliza o prompt", "pode finalizar", "gera o prompt"]) {
        return Some(Command::Finish);
    }
    if is(t, &["copia", "copiar", "copia o prompt"]) {
        return Some(Command::Copy);
    }
    if is(t, &["salva", "salvar", "salva o prompt"]) {
        return Some(Command::Save);
    }
    if is(t, &["abre no claude", "abrir no claude", "manda pro claude", "abre no cloud"]) {
        return Some(Command::OpenClaude);
    }
    if is(t, &["cancela o prompt", "cancelar o prompt", "cancela o modo prompt", "sai do modo prompt"]) {
        return Some(Command::Cancel);
    }
    None
}

/// Frases do tipo "mantém o restante": nada a anotar.
pub fn is_noise_in_mode(text: &str) -> bool {
    is(text.trim(), &["mantem o resto", "mantem o restante", "mantem", "ta", "beleza", "ok", "isso", "pronto"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Command as C;

    #[test]
    fn inicia_e_anota_com_o_texto_original() {
        assert_eq!(parse("Modo Prompt.", false), Some(C::Start(None)));
        assert_eq!(parse("Jarvis, quero criar um site pra Zé", false), Some(C::Start(Some("quero criar um site pra Zé".into()))));
        assert_eq!(parse("adiciona uma página de cardápio", true), Some(C::Note("uma página de cardápio".into())));
        assert_eq!(parse("Anota isso: botão do WhatsApp", true), Some(C::Note("botão do WhatsApp".into())));
        assert_eq!(parse("anota que amanhã tem reunião", false), Some(C::Annotate("amanhã tem reunião".into())));
    }

    #[test]
    fn controles_so_no_modo_e_so_exatos() {
        assert_eq!(parse("finaliza", true), Some(C::Finish));
        assert_eq!(parse("finaliza", false), None);
        assert_eq!(parse("copia", true), Some(C::Copy));
        assert_eq!(parse("copia a identidade do site antigo", true), None, "é um pedido, não o comando copiar");
        assert_eq!(parse("abre no Claude!", true), Some(C::OpenClaude));
        assert_eq!(parse("retira isso", true), Some(C::RemoveLast));
        assert_eq!(parse("corrige aquela parte, para fundo escuro", true), Some(C::ReplaceLast("fundo escuro".into())));
        assert_eq!(parse("desfaz", true), Some(C::Undo));
        assert!(is_noise_in_mode("Beleza."));
    }

    #[test]
    fn memoria() {
        assert_eq!(parse("lembra que eu gosto de motion suave", false), Some(C::Remember("eu gosto de motion suave".into())));
        assert_eq!(parse("salva essa ideia: app de delivery", false), Some(C::Idea("app de delivery".into())));
        assert_eq!(parse("procura nas minhas notas padaria", false), Some(C::Search("padaria".into())));
        assert_eq!(parse("que horas são?", false), None);
        assert_eq!(parse("jarvis", false), None);
    }
}
