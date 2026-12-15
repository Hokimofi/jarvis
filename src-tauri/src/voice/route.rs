//! Por onde vai cada conversa (spec §3): Gemini Live, modo 100% local ou só comandos locais.
//! Decisão pura e testada; quem chama informa o estado real (chave, disjuntor, instalação local).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Preference {
    /// Gemini quando possível; local quando a cota/rede falhar (se a troca automática estiver ligada).
    #[default]
    Auto,
    Gemini,
    Local,
    /// Nenhuma IA: só comandos determinísticos (áudio, volume…).
    CommandsOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Situation {
    pub gemini_configured: bool,
    /// Disjuntor de cota fechado ou meio-aberto liberando a tentativa.
    pub gemini_allowed: bool,
    pub online: bool,
    pub local_installed: bool,
    pub auto_switch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Gemini,
    Local {
        /// Avisar que saiu do Gemini (e por quê) antes de responder.
        notice: Option<&'static str>,
    },
    CommandsOnly {
        notice: Option<&'static str>,
    },
}

pub fn decide(pref: Preference, s: Situation) -> Route {
    let gemini_ok = s.gemini_configured && s.gemini_allowed && s.online;
    let why = if !s.gemini_configured {
        "O Gemini não está configurado."
    } else if !s.online {
        "Estou sem internet."
    } else {
        "A cota gratuita do Gemini está pausada."
    };
    match pref {
        Preference::CommandsOnly => Route::CommandsOnly { notice: None },
        Preference::Local if s.local_installed => Route::Local { notice: None },
        Preference::Local => Route::CommandsOnly { notice: Some("O modo local não está instalado; só comandos.") },
        Preference::Gemini | Preference::Auto if gemini_ok => Route::Gemini,
        Preference::Auto if s.auto_switch && s.local_installed => Route::Local { notice: Some(why) },
        Preference::Gemini | Preference::Auto => Route::CommandsOnly { notice: Some(why) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Situation =
        Situation { gemini_configured: true, gemini_allowed: true, online: true, local_installed: true, auto_switch: true };

    #[test]
    fn auto_usa_gemini_quando_tudo_bem() {
        assert_eq!(decide(Preference::Auto, ALL), Route::Gemini);
    }

    #[test]
    fn auto_troca_para_local_com_aviso_quando_a_cota_pausa_ou_cai_a_rede() {
        let quota = Situation { gemini_allowed: false, ..ALL };
        assert_eq!(decide(Preference::Auto, quota), Route::Local { notice: Some("A cota gratuita do Gemini está pausada.") });
        let off = Situation { online: false, ..ALL };
        assert_eq!(decide(Preference::Auto, off), Route::Local { notice: Some("Estou sem internet.") });
    }

    #[test]
    fn sem_troca_automatica_ou_sem_local_fica_so_com_comandos() {
        let s = Situation { gemini_allowed: false, auto_switch: false, ..ALL };
        assert!(matches!(decide(Preference::Auto, s), Route::CommandsOnly { notice: Some(_) }));
        let s = Situation { online: false, local_installed: false, ..ALL };
        assert!(matches!(decide(Preference::Auto, s), Route::CommandsOnly { notice: Some(_) }));
    }

    #[test]
    fn preferencias_explicitas() {
        assert_eq!(decide(Preference::Local, ALL), Route::Local { notice: None });
        assert_eq!(decide(Preference::CommandsOnly, ALL), Route::CommandsOnly { notice: None });
        let s = Situation { local_installed: false, ..ALL };
        assert!(matches!(decide(Preference::Local, s), Route::CommandsOnly { notice: Some(_) }));
        // "Só Gemini" nunca cai para o local por conta própria.
        let s = Situation { gemini_allowed: false, ..ALL };
        assert!(matches!(decide(Preference::Gemini, s), Route::CommandsOnly { notice: Some(_) }));
        let s = Situation { gemini_configured: false, ..ALL };
        assert!(matches!(decide(Preference::Gemini, s), Route::CommandsOnly { notice: Some("O Gemini não está configurado.") }));
    }
}
