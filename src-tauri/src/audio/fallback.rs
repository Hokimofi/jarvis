//! Escolha de dispositivo alternativo quando o que está em uso some.

use super::model::{Endpoint, Flow};
use super::prefs::AudioPrefs;

/// Primeira alternativa autorizada ativa; senão o padrão anterior mais recente que esteja ativo.
/// `None`: nada autorizado disponível (o Windows decide e o JARVIS só avisa).
pub fn pick_fallback(flow: Flow, lost: &str, eps: &[Endpoint], prefs: &AudioPrefs) -> Option<String> {
    let active = |id: &str| eps.iter().any(|e| e.id == id && e.flow == flow && e.is_active());
    let from_history = prefs.history.iter().rev().filter_map(|s| match flow {
        Flow::Render => s.render_console.as_ref(),
        Flow::Capture => s.capture_console.as_ref(),
    });
    prefs
        .fallbacks(flow)
        .iter()
        .chain(from_history)
        .find(|id| id.as_str() != lost && active(id))
        .cloned()
}

#[derive(Debug, PartialEq, Eq)]
pub enum OwnedAction {
    /// Nada a fazer.
    Keep,
    /// O padrão já não é do JARVIS (o usuário trocou à mão ou o aparelho saiu sem ser o padrão).
    Clear,
    /// O padrão que o JARVIS definiu caiu: aplicar a alternativa autorizada.
    Fallback,
}

/// O que fazer com o padrão que o JARVIS definiu (`owned`), dado o padrão logo antes do evento.
pub fn owned_action(owned: &str, prev_default: Option<&str>, lost: bool) -> OwnedAction {
    match (lost, prev_default) {
        (true, Some(p)) if p == owned => OwnedAction::Fallback,
        (true, _) => OwnedAction::Clear,
        (false, Some(p)) if p != owned => OwnedAction::Clear,
        _ => OwnedAction::Keep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::model::tests::ep;
    use crate::audio::model::{Bus, EndpointState as S, FormFactor as F};
    use crate::audio::prefs::DefaultsSnapshot;

    fn eps() -> Vec<Endpoint> {
        vec![
            ep("jbl", "JBL", Flow::Render, Bus::BluetoothStereo, F::Speakers, S::Unplugged),
            ep("fone", "Fone", Flow::Render, Bus::Internal, F::Headphones, S::Active),
            ep("hdmi", "TV", Flow::Render, Bus::Internal, F::DigitalDisplay, S::Active),
            ep("mic", "Mic", Flow::Capture, Bus::Usb, F::Microphone, S::Active),
        ]
    }

    #[test]
    fn usa_alternativa_autorizada_ativa_na_ordem() {
        let p = AudioPrefs { fallback_render: vec!["jbl".into(), "hdmi".into(), "fone".into()], ..Default::default() };
        assert_eq!(pick_fallback(Flow::Render, "x", &eps(), &p).as_deref(), Some("hdmi"));
    }

    #[test]
    fn sem_alternativa_usa_anterior_ativo() {
        let mut p = AudioPrefs::default();
        p.push_history(DefaultsSnapshot { render_console: Some("fone".into()), ..Default::default() });
        p.push_history(DefaultsSnapshot { render_console: Some("jbl".into()), ..Default::default() });
        assert_eq!(pick_fallback(Flow::Render, "jbl", &eps(), &p).as_deref(), Some("fone"));
    }

    #[test]
    fn so_age_sobre_o_padrao_que_ainda_e_do_jarvis() {
        assert_eq!(owned_action("jbl", Some("jbl"), true), OwnedAction::Fallback);
        // Usuário trocou para a caixa à mão e depois desligou a JBL: não mexer.
        assert_eq!(owned_action("jbl", Some("caixa"), true), OwnedAction::Clear);
        assert_eq!(owned_action("jbl", Some("caixa"), false), OwnedAction::Clear);
        assert_eq!(owned_action("jbl", Some("jbl"), false), OwnedAction::Keep);
    }

    #[test]
    fn nada_autorizado() {
        let p = AudioPrefs::default();
        assert_eq!(pick_fallback(Flow::Render, "jbl", &eps(), &p), None);
        let p = AudioPrefs { fallback_capture: vec!["fone".into()], ..Default::default() }; // fluxo errado não vale
        assert_eq!(pick_fallback(Flow::Capture, "x", &eps(), &p), None);
    }
}
