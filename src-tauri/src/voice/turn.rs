//! Estado de um turno de conversa e o vigia de tempos, sem I/O (testável).
//! Toda decisão de "encerrar", "parar de ouvir" ou "acabou a resposta" passa por aqui,
//! para nenhuma conversa ficar presa com o microfone aberto ou a esfera parada.

use std::time::{Duration, Instant};

/// Este tempo sem voz (desde que começou a ouvir ou desde a última fala) → encerra.
pub const NO_SPEECH: Duration = Duration::from_secs(10);
/// Teto de uma fala do usuário (ruído constante pode parecer fala): depois disso para de enviar.
pub const MAX_LISTEN: Duration = Duration::from_secs(45);
/// O servidor tem que confirmar a sessão (`setupComplete`) neste tempo.
pub const SETUP: Duration = Duration::from_secs(15);
/// Sem nenhum evento do servidor esperando resposta → falha.
pub const NO_REPLY: Duration = Duration::from_secs(20);
/// Acionou e não se ouviu fala: se o servidor também não respondeu, fecha em silêncio.
pub const SILENT_REPLY: Duration = Duration::from_secs(5);
/// Ferramenta lenta (ex.: conectar Bluetooth) tem mais tempo, mas não infinito.
pub const TOOL_MAX: Duration = Duration::from_secs(90);
/// Falando, fila vazia e o servidor calado: o turno acabou mesmo sem `turnComplete`.
pub const SPEAK_IDLE: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Listening,
    Thinking,
    Speaking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    /// Parar de enviar o microfone e esperar a resposta.
    EndSpeech,
    /// Encerrar em silêncio (ninguém falou).
    Conclude,
    /// Encerrar avisando o motivo.
    Fail(&'static str),
    /// A resposta terminou de tocar: volta a ouvir (contínua) ou encerra.
    FinishTurn,
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub phase: Phase,
    /// Quando entrou na fase atual.
    pub since: Instant,
    pub started: Instant,
    pub last_event: Instant,
    pub last_voice: Instant,
    pub ready: bool,
    pub pending_tools: usize,
    /// O usuário interrompeu pelo atalho: o resto do áudio deste turno é descartado.
    pub muted: bool,
    /// `turnComplete` chegou; falta a fila de reprodução esvaziar.
    pub done: bool,
    /// Muda a cada transição: ações calculadas antes dela não valem mais.
    pub seq: u64,
}

impl Turn {
    pub fn new(now: Instant) -> Self {
        Self {
            phase: Phase::Listening,
            since: now,
            started: now,
            last_event: now,
            last_voice: now,
            ready: false,
            pending_tools: 0,
            muted: false,
            done: false,
            seq: 0,
        }
    }

    fn enter(&mut self, phase: Phase, now: Instant) {
        self.phase = phase;
        self.since = now;
        self.seq += 1;
    }

    /// O microfone ouviu voz agora.
    pub fn on_voice(&mut self, now: Instant) {
        self.last_voice = now;
    }

    pub fn on_event(&mut self, now: Instant) {
        self.last_event = now;
    }

    pub fn on_setup(&mut self, now: Instant) {
        self.ready = true;
        self.on_event(now);
    }

    /// Chegou áudio do modelo. `true` = tocar; `false` = descartar (turno interrompido).
    pub fn on_audio(&mut self, now: Instant) -> bool {
        self.on_event(now);
        if self.muted {
            return false;
        }
        if self.phase != Phase::Speaking {
            self.done = false;
            self.enter(Phase::Speaking, now);
        }
        true
    }

    /// O servidor percebeu o usuário falando por cima (só acontece com o microfone enviando).
    pub fn on_server_interrupted(&mut self, now: Instant) {
        self.on_event(now);
        self.muted = false;
        self.done = false;
        self.enter(Phase::Listening, now);
    }

    /// Atalho tocado com o JARVIS falando: corta e volta a ouvir até o próximo turno.
    pub fn on_user_interrupt(&mut self, now: Instant) {
        self.muted = true;
        self.done = false;
        self.enter(Phase::Listening, now);
    }

    pub fn on_turn_complete(&mut self, now: Instant) {
        self.on_event(now);
        if self.muted {
            self.muted = false; // o turno interrompido acabou; já estamos ouvindo
        } else if self.pending_tools == 0 {
            self.done = true;
        }
    }

    pub fn on_tool_call(&mut self, n: usize, now: Instant) {
        self.on_event(now);
        self.pending_tools += n;
        self.done = false;
        self.enter(Phase::Thinking, now);
    }

    pub fn on_tool_result(&mut self, now: Instant) {
        self.pending_tools = self.pending_tools.saturating_sub(1);
        self.last_event = now; // o prazo de resposta conta a partir daqui
    }

    pub fn end_speech(&mut self, now: Instant) {
        self.last_event = now;
        self.enter(Phase::Thinking, now);
    }

    pub fn listen_again(&mut self, now: Instant) {
        self.done = false;
        self.muted = false;
        self.enter(Phase::Listening, now);
    }

    /// Vigia: o que fazer agora. `heard` = houve fala nesta escuta; `idle` = nada para tocar.
    pub fn check(&self, now: Instant, heard: bool, idle: bool) -> Action {
        let in_phase = now.duration_since(self.since);
        let quiet = now.duration_since(self.last_event);
        if !self.ready && now.duration_since(self.started) >= SETUP {
            return Action::Fail("O Gemini não respondeu a tempo.");
        }
        match self.phase {
            Phase::Listening if now.duration_since(self.last_voice.max(self.since)) >= NO_SPEECH => Action::Conclude,
            Phase::Listening if in_phase >= MAX_LISTEN => Action::EndSpeech,
            Phase::Listening => Action::None,
            Phase::Thinking if self.pending_tools > 0 => {
                if quiet >= TOOL_MAX { Action::Fail("O comando demorou demais.") } else { Action::None }
            }
            Phase::Thinking if !heard && quiet >= SILENT_REPLY => Action::Conclude,
            Phase::Thinking if quiet >= NO_REPLY => Action::Fail("O Gemini não respondeu a tempo."),
            Phase::Thinking => Action::None,
            Phase::Speaking if idle && (self.done || quiet >= SPEAK_IDLE) => Action::FinishTurn,
            Phase::Speaking => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> (Turn, Instant) {
        let now = Instant::now();
        let mut t = Turn::new(now);
        t.on_setup(now);
        (t, now)
    }
    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn sem_setup_falha_no_prazo() {
        let now = Instant::now();
        let mut t = Turn::new(now);
        t.on_voice(now + S(13));
        assert_eq!(t.check(now + S(14), true, true), Action::None);
        assert!(matches!(t.check(now + SETUP, true, true), Action::Fail(_)));
    }

    #[test]
    fn silencio_encerra_e_ruido_constante_tem_teto() {
        let (t, now) = t0();
        assert_eq!(t.check(now + NO_SPEECH, false, true), Action::Conclude);
        // Falando sem parar (ou ruído constante) e o servidor nunca fechou o turno: para no teto.
        let mut t = t;
        t.on_voice(now + NO_SPEECH - S(1));
        assert_eq!(t.check(now + NO_SPEECH, true, true), Action::None);
        assert_eq!(t.check(now + NO_SPEECH + NO_SPEECH, true, true), Action::Conclude, "10 s calado depois de falar");
        t.on_voice(now + MAX_LISTEN - S(1));
        assert_eq!(t.check(now + MAX_LISTEN, true, true), Action::EndSpeech);
    }

    #[test]
    fn esperando_resposta_falha_sem_eventos() {
        let (mut t, now) = t0();
        t.end_speech(now + S(5));
        assert_eq!(t.check(now + S(5) + NO_REPLY - S(1), true, true), Action::None);
        assert!(matches!(t.check(now + S(5) + NO_REPLY, true, true), Action::Fail(_)));
    }

    #[test]
    fn acionou_sem_falar_fecha_quieto_e_sem_erro() {
        let (mut t, now) = t0();
        t.end_speech(now + S(2));
        assert_eq!(t.check(now + S(6), false, true), Action::None);
        assert_eq!(t.check(now + S(2) + SILENT_REPLY, false, true), Action::Conclude);
        // Se ouviu fala, espera a resposta normalmente.
        assert_eq!(t.check(now + S(2) + SILENT_REPLY, true, true), Action::None);
    }

    #[test]
    fn prazo_de_resposta_de_um_turno_nao_mata_o_seguinte() {
        let (mut t, now) = t0();
        t.end_speech(now + S(2));
        t.on_audio(now + S(4));
        t.on_turn_complete(now + S(6));
        assert_eq!(t.check(now + S(7), true, true), Action::FinishTurn);
        t.listen_again(now + S(7));
        t.end_speech(now + S(20)); // segundo turno
        // 22 s depois do primeiro fim de fala, mas só 2 s depois do segundo: nada a fazer.
        assert_eq!(t.check(now + S(22), true, true), Action::None);
    }

    #[test]
    fn ferramenta_lenta_suspende_o_prazo_e_turno_nao_acaba_antes_dela() {
        let (mut t, now) = t0();
        t.end_speech(now);
        t.on_tool_call(1, now + S(1));
        t.on_turn_complete(now + S(1));
        assert!(!t.done, "turnComplete com ferramenta pendente não encerra");
        assert_eq!(t.check(now + S(40), true, true), Action::None);
        assert!(matches!(t.check(now + S(1) + TOOL_MAX, true, true), Action::Fail(_)));
        t.on_tool_result(now + S(30));
        assert_eq!(t.check(now + S(45), true, true), Action::None);
        assert!(t.on_audio(now + S(46)));
        assert_eq!(t.phase, Phase::Speaking);
    }

    #[test]
    fn interrupcao_pelo_atalho_dura_ate_o_fim_do_turno() {
        let (mut t, now) = t0();
        assert!(t.on_audio(now + S(1)));
        t.on_user_interrupt(now + S(2));
        assert_eq!(t.phase, Phase::Listening);
        assert!(!t.on_audio(now + S(3)), "resto do áudio do turno interrompido é descartado");
        assert_eq!(t.phase, Phase::Listening);
        t.on_turn_complete(now + S(3));
        assert!(!t.done, "fim do turno interrompido não encerra a escuta");
        assert_eq!(t.check(now + S(4), true, true), Action::None);
        assert!(t.on_audio(now + S(6)), "a resposta seguinte toca");
    }

    #[test]
    fn falando_sem_turn_complete_termina_quando_fila_vazia_e_servidor_calado() {
        let (mut t, now) = t0();
        t.on_audio(now);
        assert_eq!(t.check(now + S(3), true, false), Action::None);
        assert_eq!(t.check(now + SPEAK_IDLE, true, false), Action::None, "ainda tocando");
        assert_eq!(t.check(now + SPEAK_IDLE, true, true), Action::FinishTurn);
    }

    #[test]
    fn seq_muda_a_cada_transicao() {
        let (mut t, now) = t0();
        let s = t.seq;
        t.end_speech(now);
        assert_ne!(t.seq, s);
    }
}
