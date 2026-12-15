//! Reconhecimento de fala local: fim da fala por energia (VAD simples) e o WAV para o `whisper-cli`
//! (whisper.cpp) — modelo escolhido por medição: large-v3-turbo q5_0.

use std::time::Duration;

/// Silêncio que encerra a fala do usuário.
pub const END_SILENCE: Duration = Duration::from_millis(800);
/// Fala mínima para valer (tosse/clique não viram pergunta).
pub const MIN_SPEECH: Duration = Duration::from_millis(300);

/// Detector de fim de fala sobre níveis (0..1, escala `level_from_rms`) a cada `step`.
#[derive(Debug, Clone)]
pub struct Vad {
    threshold: f32,
    step: Duration,
    speech: Duration,
    silence: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadState {
    Waiting,
    Speaking,
    /// A fala terminou: hora de transcrever.
    Ended,
}

impl Vad {
    pub fn new(threshold: f32, step: Duration) -> Self {
        Self { threshold, step, speech: Duration::ZERO, silence: Duration::ZERO }
    }

    pub fn push(&mut self, level: f32) -> VadState {
        if level >= self.threshold {
            self.speech += self.step;
            self.silence = Duration::ZERO;
        } else if self.speech > Duration::ZERO {
            self.silence += self.step;
        }
        if self.speech < MIN_SPEECH {
            if self.silence >= END_SILENCE {
                // Ruído curto seguido de silêncio: descarta e volta a esperar.
                self.speech = Duration::ZERO;
                self.silence = Duration::ZERO;
            }
            return if self.speech > Duration::ZERO { VadState::Speaking } else { VadState::Waiting };
        }
        if self.silence >= END_SILENCE { VadState::Ended } else { VadState::Speaking }
    }
}

/// PCM16 mono 16 kHz → WAV em memória (o whisper-server aceita WAV).
pub fn wav16k(pcm16: &[u8]) -> Vec<u8> {
    let mut w = Vec::with_capacity(44 + pcm16.len());
    let data = pcm16.len() as u32;
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&16_000u32.to_le_bytes());
    w.extend_from_slice(&32_000u32.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    w.extend_from_slice(pcm16);
    w
}

/// Em ruído o whisper inventa marcações como "[Música]", "(aplausos)" ou "*risos*": não são fala.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let (mut depth, mut star) = (0u32, false);
    for c in text.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '*' => star = !star,
            _ if depth == 0 && !star => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    const STEP: Duration = Duration::from_millis(100);

    fn run(v: &mut Vad, levels: &[f32]) -> VadState {
        levels.iter().map(|&l| v.push(l)).last().unwrap()
    }

    #[test]
    fn fala_seguida_de_silencio_termina() {
        let mut v = Vad::new(0.5, STEP);
        assert_eq!(run(&mut v, &[0.1, 0.1]), VadState::Waiting);
        assert_eq!(run(&mut v, &[0.8; 10]), VadState::Speaking);
        assert_eq!(run(&mut v, &[0.1; 7]), VadState::Speaking, "pausa curta no meio da frase");
        assert_eq!(run(&mut v, &[0.8, 0.8]), VadState::Speaking);
        assert_eq!(run(&mut v, &[0.1; 8]), VadState::Ended);
    }

    #[test]
    fn estalo_curto_e_ignorado() {
        let mut v = Vad::new(0.5, STEP);
        assert_eq!(run(&mut v, &[0.9, 0.9]), VadState::Speaking);
        assert_eq!(run(&mut v, &[0.1; 8]), VadState::Waiting, "200 ms não é fala");
    }

    #[test]
    fn wav_tem_cabecalho_correto() {
        let w = wav16k(&[0u8; 3200]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 3200);
        assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u32::from_le_bytes(w[40..44].try_into().unwrap()), 3200);
    }

    #[test]
    fn ruido_nao_vira_fala() {
        assert_eq!(clean(" [Música] (aplausos) *risos* "), "");
        assert_eq!(clean("[BLANK_AUDIO]\n Que horas são? "), "Que horas são?");
    }
}
