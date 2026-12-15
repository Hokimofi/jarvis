//! Histórico da área de transferência do Windows (Win+V), só quando pedido. O conteúdo nunca vai
//! para a nuvem: o item achado volta para a área de transferência para o Davi colar.

use crate::audio::resolve::fold;

/// Pedido claro para recuperar algo copiado ("pega aquele link que copiei"), não um relato.
pub fn asks(text: &str) -> bool {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    let words: Vec<&str> = t.split_whitespace().collect();
    let copied = words.iter().any(|w| matches!(*w, "copiei" | "copiado"));
    let request = words.first().is_some_and(|w| matches!(*w, "pega" | "recupera" | "cola" | "traz" | "cade" | "acha" | "aquele" | "aquela"))
        || t.starts_with("o que eu copiei")
        || t.starts_with("o link que");
    copied && request
}

/// Para o caminho do Gemini: o próprio Davi precisa ter falado em copiar ou colar.
pub fn mentioned(said: &str) -> bool {
    fold(said).split_whitespace().any(|w| w.starts_with("copi") || matches!(w, "cola" | "colar" | "colei"))
}

/// Índice do item (lista do mais novo para o mais antigo) e quantos combinam.
pub fn pick(items: &[String], what: &str) -> Option<(usize, usize)> {
    let what = fold(what);
    let link = ["link", "endereco", "url", "site"].iter().any(|w| what.contains(w));
    let words: Vec<&str> = what.split_whitespace().filter(|w| w.len() > 3 && !["link", "aquele", "aquela", "copiei", "copiado", "endereco", "site", "hoje", "texto", "antes", "pega", "cola", "traz", "recupera", "ultimo", "ultima"].contains(w)).collect();
    let matches: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            let is_link = t.trim_start().starts_with("http");
            let f = fold(t);
            (!link || is_link) && words.iter().all(|w| f.contains(w))
        })
        .map(|(i, _)| i)
        .collect();
    // Sem tipo nem palavra para casar, só "o que copiei"/"o último" valem como o mais recente.
    if words.is_empty() && !link && !(what.contains("copi") || what.contains("ultim")) {
        return None;
    }
    matches.first().map(|&i| (i, matches.len()))
}

#[cfg(windows)]
fn history() -> Result<Vec<String>, String> {
    use windows::ApplicationModel::DataTransfer::{Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats};
    let _com = crate::audio::win::ComGuard::new();
    let fail = |_| "Não consegui ler o histórico da área de transferência.".to_string();
    let result = Clipboard::GetHistoryItemsAsync().and_then(|op| op.get()).map_err(fail)?;
    match result.Status().map_err(fail)? {
        ClipboardHistoryItemsResultStatus::Success => {}
        ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled => {
            return Err("O histórico da área de transferência está desligado. Ligue com Windows+V.".into());
        }
        _ => return Err("O Windows não deixou o JARVIS ler o histórico agora.".into()),
    }
    let format = StandardDataFormats::Text().map_err(fail)?;
    let mut out = Vec::new();
    for item in result.Items().map_err(fail)? {
        let Ok(content) = item.Content() else { continue };
        if !content.Contains(&format).unwrap_or(false) {
            continue;
        }
        if let Ok(text) = content.GetTextAsync().and_then(|op| op.get()) {
            out.push(text.to_string_lossy());
        }
    }
    Ok(out)
}

/// Acha e devolve à área de transferência. A resposta não repete o conteúdo copiado.
#[cfg(windows)]
pub fn recall(what: &str) -> Result<String, String> {
    // A leitura do WinRT precisa de uma thread própria (MTA).
    let items = std::thread::spawn(history).join().map_err(|_| "Falha ao ler o histórico.".to_string())??;
    let (i, n) = pick(&items, what).ok_or("Não achei nada parecido no histórico da área de transferência.")?;
    crate::prompt::clipboard::set_text(&items[i])?;
    let extra = if n > 1 { format!(" Havia {n} parecidos; peguei o mais recente.") } else { String::new() };
    Ok(format!("Coloquei na área de transferência; é só colar.{extra}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escolhe_o_mais_novo_que_combina() {
        let items: Vec<String> = ["orçamento da padaria", "https://exemplo.com/novo", "https://exemplo.com/antigo", "senha"].map(String::from).into();
        assert_eq!(pick(&items, "aquele link que copiei hoje"), Some((1, 2)));
        assert_eq!(pick(&items, "o texto do orçamento"), Some((0, 1)));
        assert_eq!(pick(&items, "o link do antigo"), Some((2, 1)));
        assert_eq!(pick(&items, "o contrato"), None);
        assert_eq!(pick(&items, "de um"), None);
        assert_eq!(pick(&items, "o que eu copiei"), Some((0, 4)));
        assert!(asks("pega aquele link que copiei hoje") && asks("Jarvis, o que eu copiei?"));
        assert!(!asks("eu copiei o arquivo pra pasta"));
        assert!(mentioned("me dá o link que eu copiei") && mentioned("cola aquele endereço"));
        assert!(!mentioned("que horas são") && !mentioned(""));
    }
}
