//! Rascunho do Modo Prompt: itens com o texto literal do Davi, com desfazer.

use serde::{Deserialize, Serialize};

const UNDO_MAX: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Site,
    Update,
    Fix,
    Tool,
    Design,
    #[default]
    General,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    pub active: bool,
    pub kind: Kind,
    pub project: Option<String>,
    pub items: Vec<String>,
    /// Já foi copiado, salvo ou aberto: o próximo "modo prompt" começa um novo.
    pub done: bool,
    #[serde(skip)]
    history: Vec<Vec<String>>,
}

/// Tipo do pedido pelas palavras (o primeiro que casar).
pub fn detect_kind(text: &str) -> Option<Kind> {
    let t = crate::audio::resolve::fold(text);
    let has = |w: &[&str]| w.iter().any(|x| t.contains(x));
    if has(&["jarvis", "rotina", "modo novo", "novo modo", "ferramenta"]) {
        Some(Kind::Tool)
    } else if has(&["erro", "bug", "corrig", "consert", "nao funciona", "quebr"]) {
        Some(Kind::Fix)
    } else if has(&["atualiz", "alterar", "mudar", "no site que", "projeto existente"]) {
        Some(Kind::Update)
    } else if has(&["criar um site", "site novo", "landing", "criar site", "um site"]) {
        Some(Kind::Site)
    } else if has(&["referencia", "design", "motion", "animac"]) {
        Some(Kind::Design)
    } else {
        None
    }
}

impl Draft {
    pub fn start(&mut self, first: Option<&str>) {
        if !self.active {
            if self.done || self.items.is_empty() {
                *self = Draft::default();
            }
            self.active = true; // rascunho não usado é retomado, nunca apagado
        }
        if let Some(t) = first {
            self.add(t);
        }
    }

    fn remember(&mut self) {
        self.history.push(self.items.clone());
        let excess = self.history.len().saturating_sub(UNDO_MAX);
        self.history.drain(..excess);
    }

    pub fn add(&mut self, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        self.remember();
        self.active = true;
        self.done = false;
        if self.kind == Kind::General
            && let Some(k) = detect_kind(text)
        {
            self.kind = k;
        }
        self.items.push(text.to_string());
        true
    }

    pub fn remove_last(&mut self) -> Option<String> {
        if self.items.is_empty() {
            return None;
        }
        self.remember();
        self.items.pop()
    }

    pub fn replace_last(&mut self, text: &str) -> bool {
        if self.items.is_empty() || text.trim().is_empty() {
            return false;
        }
        self.remember();
        *self.items.last_mut().expect("não vazio") = text.trim().to_string();
        true
    }

    pub fn undo(&mut self) -> bool {
        match self.history.pop() {
            Some(prev) => {
                self.items = prev;
                true
            }
            None => false,
        }
    }

    /// Título curto para nomes de arquivo.
    pub fn title(&self) -> String {
        self.items.first().map(|s| s.split_whitespace().take(7).collect::<Vec<_>>().join(" ")).unwrap_or_else(|| "prompt".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anota_troca_retira_e_desfaz() {
        let mut d = Draft::default();
        d.start(Some("quero criar um site para uma padaria"));
        assert_eq!(d.kind, Kind::Site);
        d.add("com mapa");
        d.add("com vídeo na capa");
        assert_eq!(d.remove_last().as_deref(), Some("com vídeo na capa"));
        assert!(d.replace_last("com mapa e horários"));
        assert_eq!(d.items[1], "com mapa e horários");
        assert!(d.undo());
        assert_eq!(d.items[1], "com mapa");
        d.start(None);
        assert_eq!(d.items.len(), 2, "iniciar de novo não apaga o rascunho");
    }

    #[test]
    fn rascunho_nao_usado_e_retomado() {
        let mut d = Draft::default();
        d.start(Some("um site de padaria"));
        d.active = false; // finalizado, ainda não copiado
        d.start(None);
        assert_eq!(d.items.len(), 1);
        d.active = false;
        d.done = true;
        d.start(None);
        assert!(d.items.is_empty());
    }

    #[test]
    fn tipos() {
        assert_eq!(detect_kind("cria uma rotina no Jarvis"), Some(Kind::Tool));
        assert_eq!(detect_kind("corrige o erro do formulário"), Some(Kind::Fix));
        assert_eq!(detect_kind("atualizar a página de contato"), Some(Kind::Update));
        assert_eq!(detect_kind("bom dia"), None);
    }
}
