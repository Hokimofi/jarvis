//! Ganho automático do microfone: voz baixa é amplificada antes de ir para o reconhecimento, sem
//! aumentar o ruído de fundo quando ninguém fala.

/// Abaixo disto é fundo (≈ −38 dBFS): não conta como voz e o ganho não muda.
const FLOOR: f32 = 0.012;
/// Nível de fala desejado (≈ −20 dBFS).
const TARGET: f32 = 0.1;
const MAX: f32 = 5.0;

pub struct Gain {
    value: f32,
}

impl Default for Gain {
    fn default() -> Self {
        // Começa já reforçando um pouco, para não perder a primeira palavra.
        Gain { value: 2.0 }
    }
}

impl Gain {
    /// Amplifica o bloco e diz se ele parece voz (medido **antes** do ganho, para ruído não virar fala).
    pub fn apply(&mut self, block: &mut [f32]) -> bool {
        if block.is_empty() {
            return false;
        }
        let rms = (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt();
        if rms > FLOOR {
            let want = (TARGET / rms).clamp(1.0, MAX);
            // Baixa rápido (grito não estoura), sobe devagar.
            let k = if want < self.value { 0.5 } else { 0.1 };
            self.value += (want - self.value) * k;
        }
        for s in block {
            *s = (*s * self.value).clamp(-1.0, 1.0);
        }
        rms > FLOOR
    }

    pub fn value(&self) -> f32 {
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(amp: f32) -> Vec<f32> {
        (0..480).map(|i| (i as f32 * 0.3).sin() * amp).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn reforca_voz_baixa_sem_estourar_a_alta() {
        let mut g = Gain::default();
        let mut last = tone(0.02);
        for _ in 0..80 {
            last = tone(0.02);
            g.apply(&mut last);
        }
        assert!(rms(&last) > 0.06, "{}", rms(&last));
        assert!(Gain::default().apply(&mut tone(0.02)), "voz baixa conta");
        for _ in 0..10 {
            last = tone(0.9);
            g.apply(&mut last);
        }
        assert!(g.value() < 1.2 && last.iter().all(|s| s.abs() <= 1.0), "{}", g.value());
    }

    #[test]
    fn silencio_nao_aumenta_o_ganho() {
        let mut g = Gain::default();
        for _ in 0..100 {
            assert!(!g.apply(&mut tone(0.003)));
            assert!(!g.apply(&mut tone(0.011)), "ruído de ambiente não é voz");
        }
        assert_eq!(g.value(), 2.0);
    }
}
