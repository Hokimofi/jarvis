//! Reprodução da voz do JARVIS no dispositivo escolhido (rota da Fase 2), com fila limitada,
//! corte imediato ao interromper e nível real da saída para a esfera reagir à fala.

use super::live_proto::OUTPUT_RATE;
use super::resample::{pcm16_to_f32, Resampler};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// No máximo 60 s de fala na fila; acima disso o mais antigo é descartado.
const MAX_SECONDS: usize = 60;
const LEVEL_EVERY_MS: u128 = 33;

struct Shared {
    queue: VecDeque<f32>,
    cap: usize,
}

pub struct Player {
    _stream: cpal::Stream,
    shared: Arc<Mutex<Shared>>,
    resampler: Resampler,
}

/// Fila com limite: descarta o início quando passa do teto.
fn push_limited(q: &mut VecDeque<f32>, cap: usize, samples: &[f32]) {
    q.extend(samples.iter().copied());
    let excess = q.len().saturating_sub(cap);
    q.drain(..excess);
}

impl Player {
    /// `device`: ID do endpoint; `None`/inexistente → saída padrão do Windows.
    /// `on_error`: a saída caiu (aparelho desligado etc.); a conversa encerra avisando.
    pub fn open(
        device: Option<&str>,
        on_level: impl Fn(f32) + Send + 'static,
        on_error: impl Fn(String) + Send + 'static,
    ) -> Result<Self, String> {
        let host = cpal::default_host();
        let chosen = device
            .and_then(|id| format!("wasapi:{id}").parse::<cpal::DeviceId>().ok())
            .and_then(|id| host.device_by_id(&id));
        let dev = match chosen {
            Some(d) => d,
            None => host.default_output_device().ok_or("Nenhuma saída de áudio disponível.")?,
        };
        let sup = dev.default_output_config().map_err(|e| format!("Saída de áudio indisponível: {e}"))?;
        if sup.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("Formato de saída sem suporte: {:?}", sup.sample_format()));
        }
        let config: cpal::StreamConfig = sup.config();
        let rate = config.sample_rate;
        let channels = config.channels as usize;
        let shared = Arc::new(Mutex::new(Shared { queue: VecDeque::new(), cap: rate as usize * MAX_SECONDS }));
        let s2 = shared.clone();
        let mut last = Instant::now();
        let stream = dev
            .build_output_stream(
                config,
                move |data: &mut [f32], _| {
                    let mut sum = 0.0f32;
                    let mut n = 0usize;
                    {
                        let mut sh = s2.lock().unwrap();
                        for frame in data.chunks_mut(channels) {
                            let v = sh.queue.pop_front().unwrap_or(0.0);
                            frame.iter_mut().for_each(|x| *x = v);
                            sum += v * v;
                            n += 1;
                        }
                    }
                    if last.elapsed().as_millis() >= LEVEL_EVERY_MS {
                        last = Instant::now();
                        let rms = if n == 0 { 0.0 } else { (sum / n as f32).sqrt() };
                        on_level(crate::mic_level::level_from_rms(rms));
                    }
                },
                move |e| on_error(e.to_string()),
                None,
            )
            .map_err(|e| format!("Não consegui abrir a saída de áudio: {e}"))?;
        stream.play().map_err(|e| format!("Não consegui iniciar a saída de áudio: {e}"))?;
        Ok(Self { _stream: stream, shared, resampler: Resampler::new(OUTPUT_RATE, rate) })
    }

    /// Acrescenta PCM16 24 kHz vindo do Gemini.
    pub fn push_pcm16(&mut self, bytes: &[u8]) {
        let samples = self.resampler.process(&pcm16_to_f32(bytes));
        let mut sh = self.shared.lock().unwrap();
        let cap = sh.cap;
        push_limited(&mut sh.queue, cap, &samples);
    }

    /// Interrupção: corta a fala na hora.
    pub fn clear(&self) {
        self.shared.lock().unwrap().queue.clear();
    }

    pub fn is_idle(&self) -> bool {
        self.shared.lock().unwrap().queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fila_nunca_passa_do_teto() {
        let mut q = VecDeque::new();
        push_limited(&mut q, 5, &[1.0, 2.0, 3.0]);
        push_limited(&mut q, 5, &[4.0, 5.0, 6.0, 7.0]);
        assert_eq!(q.into_iter().collect::<Vec<_>>(), vec![3.0, 4.0, 5.0, 6.0, 7.0]);
    }
}
