//! Reamostragem em streaming para fala (mono): taxa do microfone → 16 kHz para a API,
//! 24 kHz da API → taxa da saída. Interpolação linear com média móvel antes de reduzir a taxa
//! (evita serrilhado audível na voz). Estado preservado entre blocos.

pub struct Resampler {
    step: f64,
    pos: f64,
    prev: f32,
    box_len: usize,
    hist: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = from as f64 / to as f64;
        let box_len = if step > 1.0 { step.round().max(1.0) as usize } else { 1 };
        Self { step, pos: 0.0, prev: 0.0, box_len, hist: Vec::new() }
    }

    /// Converte um bloco; a saída tem ≈ entrada × to/from amostras.
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        // Filtro passa-baixa simples (média móvel) só quando reduz a taxa.
        let filtered: Vec<f32> = if self.box_len > 1 {
            let mut out = Vec::with_capacity(input.len());
            for &x in input {
                self.hist.push(x);
                if self.hist.len() > self.box_len {
                    self.hist.remove(0);
                }
                out.push(self.hist.iter().sum::<f32>() / self.hist.len() as f32);
            }
            out
        } else {
            input.to_vec()
        };
        // Índice 0 = última amostra do bloco anterior; assim a interpolação atravessa blocos sem salto.
        let mut ext = Vec::with_capacity(filtered.len() + 1);
        ext.push(self.prev);
        ext.extend_from_slice(&filtered);
        let mut out = Vec::with_capacity((filtered.len() as f64 / self.step) as usize + 2);
        while self.pos + 1.0 < ext.len() as f64 {
            let i = self.pos.floor() as usize;
            let frac = (self.pos - i as f64) as f32;
            out.push(ext[i] + (ext[i + 1] - ext[i]) * frac);
            self.pos += self.step;
        }
        self.pos -= filtered.len() as f64;
        self.prev = *ext.last().expect("não vazio");
        out
    }
}

/// i16 PCM little-endian → f32 −1..1.
pub fn pcm16_to_f32(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect()
}

/// f32 −1..1 → i16 PCM little-endian.
pub fn f32_to_pcm16(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|&s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, secs: f32) -> Vec<f32> {
        (0..(rate as f32 * secs) as usize).map(|i| (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin() * 0.5).collect()
    }

    /// Frequência estimada por cruzamentos de zero.
    fn freq(x: &[f32], rate: u32) -> f32 {
        let z = x.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
        z as f32 * rate as f32 / x.len() as f32
    }

    #[test]
    fn tamanhos_corretos_em_blocos() {
        for (from, to) in [(48_000, 16_000), (44_100, 16_000), (24_000, 48_000), (16_000, 16_000)] {
            let mut r = Resampler::new(from, to);
            let x = sine(440.0, from, 1.0);
            let y: Vec<f32> = x.chunks(480).flat_map(|c| r.process(c)).collect();
            let want = to as f32;
            assert!((y.len() as f32 - want).abs() <= 2.0, "{from}->{to}: {}", y.len());
        }
    }

    #[test]
    fn preserva_o_tom() {
        let mut r = Resampler::new(48_000, 16_000);
        let y = r.process(&sine(440.0, 48_000, 1.0));
        assert!((freq(&y, 16_000) - 440.0).abs() < 5.0);
        let mut r = Resampler::new(24_000, 48_000);
        let y: Vec<f32> = sine(300.0, 24_000, 1.0).chunks(240).flat_map(|c| r.process(c)).collect();
        assert!((freq(&y, 48_000) - 300.0).abs() < 5.0);
        // Continuidade entre blocos: nenhum salto grande.
        assert!(y.windows(2).all(|w| (w[1] - w[0]).abs() < 0.1));
    }

    #[test]
    fn pcm_ida_e_volta() {
        let x = [0.0, 0.5, -0.5, 1.0, -1.0];
        let y = pcm16_to_f32(&f32_to_pcm16(&x));
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-3));
    }
}
