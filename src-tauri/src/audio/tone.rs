//! Som de teste curto e discreto (dois toques suaves), tocado num endpoint específico.
//! Abrir o stream no aparelho é também a verificação de que a rota de áudio funciona.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, FromSample, SizedSample};
use std::time::Duration;

const NOTES: [(f32, f32); 2] = [(660.0, 0.14), (880.0, 0.20)];
const AMP: f32 = 0.16;

/// Amostra do toque no instante `t` (segundos); zero depois do fim.
pub fn sample_at(t: f32) -> f32 {
    let mut start = 0.0;
    for (freq, dur) in NOTES {
        if t < start + dur {
            let local = t - start;
            let env = (local / 0.01).min(1.0) * ((dur - local) / 0.06).clamp(0.0, 1.0);
            return (std::f32::consts::TAU * freq * local).sin() * AMP * env;
        }
        start += dur;
    }
    0.0
}

pub fn total_secs() -> f32 {
    NOTES.iter().map(|n| n.1).sum()
}

fn run<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: &cpal::StreamConfig) -> Result<cpal::Stream, String> {
    let rate = config.sample_rate as f32;
    let channels = config.channels as usize;
    let mut n: u64 = 0;
    device
        .build_output_stream(
            *config,
            move |data: &mut [T], _| {
                for frame in data.chunks_mut(channels) {
                    let v = T::from_sample(sample_at(n as f32 / rate));
                    frame.iter_mut().for_each(|s| *s = v);
                    n += 1;
                }
            },
            |_| {},
            None,
        )
        .map_err(|e| e.to_string())
}

pub fn play(endpoint_id: &str) -> Result<(), String> {
    let host = cpal::default_host();
    let id: DeviceId = format!("wasapi:{endpoint_id}").parse().map_err(|_| "identificador inválido".to_string())?;
    let device = host.device_by_id(&id).ok_or("dispositivo não encontrado")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let config: cpal::StreamConfig = supported.config();
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => run::<f32>(&device, &config)?,
        cpal::SampleFormat::I16 => run::<i16>(&device, &config)?,
        cpal::SampleFormat::I32 => run::<i32>(&device, &config)?,
        cpal::SampleFormat::U16 => run::<u16>(&device, &config)?,
        other => return Err(format!("formato de áudio sem suporte: {other:?}")),
    };
    stream.play().map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_secs_f32(total_secs() + 0.12));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toque_suave_e_finito() {
        let peak = (0..((total_secs() * 48_000.0) as usize))
            .map(|i| sample_at(i as f32 / 48_000.0).abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.1 && peak <= AMP + 1e-6, "pico {peak}");
        assert_eq!(sample_at(0.0), 0.0, "começa sem estalo");
        assert_eq!(sample_at(total_secs() + 0.01), 0.0);
    }
}
