//! Controle de cota do Gemini: disjuntor para erros de limite (429 / RESOURCE_EXHAUSTED) com espera
//! crescente, e contadores locais de uso exibidos como estimativa (o Google não publica o saldo).
//! Nunca ativa cobrança e nunca tenta contornar o limite com outra chave.

use serde::Serialize;
use std::time::{Duration, Instant};

/// Esperas sucessivas após cada novo erro de limite; a última se repete.
pub const BACKOFF: [Duration; 4] =
    [Duration::from_secs(60), Duration::from_secs(5 * 60), Duration::from_secs(15 * 60), Duration::from_secs(60 * 60)];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Breaker {
    /// Chamadas liberadas.
    Closed,
    /// Bloqueado até o fim da espera.
    Open,
    /// Espera acabou: uma tentativa; sucesso fecha, novo erro reabre com espera maior.
    HalfOpen,
}

#[derive(Debug, Clone, Default)]
pub struct Quota {
    strikes: usize,
    open_until: Option<Instant>,
    probing: bool,
    /// Estimativas locais desta execução.
    pub sessions: u64,
    pub tokens: u64,
    pub audio_secs: u64,
}

impl Quota {
    pub fn state(&self, now: Instant) -> Breaker {
        match self.open_until {
            Some(u) if now < u => Breaker::Open,
            Some(_) => Breaker::HalfOpen,
            None => Breaker::Closed,
        }
    }

    /// Pode abrir uma sessão agora? No meio-aberto, só uma tentativa por vez.
    pub fn allow(&mut self, now: Instant) -> bool {
        match self.state(now) {
            Breaker::Closed => true,
            Breaker::Open => false,
            Breaker::HalfOpen if self.probing => false,
            Breaker::HalfOpen => {
                self.probing = true;
                true
            }
        }
    }

    /// Erro de limite: abre o disjuntor com a próxima espera da escada.
    pub fn on_limit(&mut self, now: Instant) -> Duration {
        let wait = BACKOFF[self.strikes.min(BACKOFF.len() - 1)];
        self.strikes += 1;
        self.open_until = Some(now + wait);
        self.probing = false;
        wait
    }

    /// Sessão funcionou (servidor confirmou): fecha e zera a escada.
    pub fn on_success(&mut self) {
        self.strikes = 0;
        self.open_until = None;
        self.probing = false;
    }

    /// A tentativa do meio-aberto terminou sem confirmar nem estourar (rede, chave…): libera outra.
    pub fn on_other_failure(&mut self) {
        self.probing = false;
    }

    /// Minutos até liberar (arredondado para cima), se bloqueado.
    pub fn wait_minutes(&self, now: Instant) -> Option<u64> {
        match self.open_until {
            Some(u) if now < u => Some(u.duration_since(now).as_secs().div_ceil(60).max(1)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn fechado_libera_e_limite_abre_com_espera_crescente() {
        let now = Instant::now();
        let mut q = Quota::default();
        assert!(q.allow(now));
        assert_eq!(q.on_limit(now), S(60));
        assert_eq!(q.state(now), Breaker::Open);
        assert!(!q.allow(now + S(59)));
        assert_eq!(q.wait_minutes(now + S(1)), Some(1));
        // Meio-aberto: uma tentativa só.
        assert_eq!(q.state(now + S(60)), Breaker::HalfOpen);
        assert!(q.allow(now + S(60)));
        assert!(!q.allow(now + S(61)), "sem loop de reconexão no meio-aberto");
        // Falhou de novo por limite: espera maior.
        assert_eq!(q.on_limit(now + S(61)), S(300));
        assert_eq!(q.on_limit(now + S(400)), S(900));
        assert_eq!(q.on_limit(now + S(2000)), S(3600));
        assert_eq!(q.on_limit(now + S(9000)), S(3600), "a última espera se repete");
    }

    #[test]
    fn sucesso_fecha_e_zera_a_escada() {
        let now = Instant::now();
        let mut q = Quota::default();
        q.on_limit(now);
        q.allow(now + S(60));
        q.on_success();
        assert_eq!(q.state(now + S(60)), Breaker::Closed);
        assert_eq!(q.on_limit(now + S(61)), S(60));
    }

    #[test]
    fn outra_falha_no_meio_aberto_libera_nova_tentativa() {
        let now = Instant::now();
        let mut q = Quota::default();
        q.on_limit(now);
        assert!(q.allow(now + S(60)));
        q.on_other_failure();
        assert!(q.allow(now + S(61)));
        assert_eq!(q.state(now + S(61)), Breaker::HalfOpen);
    }
}
