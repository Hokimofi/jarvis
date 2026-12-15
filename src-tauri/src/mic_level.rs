//! Nível do microfone, calculado localmente. Nenhuma amostra é gravada ou enviada.

use std::fmt;
use std::time::{Duration, Instant};

/// Intervalo mínimo entre entregas de nível (≈ 30 Hz).
pub const EMIT_INTERVAL_MS: u64 = 33;

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|&x| (x as f64) * (x as f64)).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// Converte RMS em 0..1 numa escala de −60 dBFS (0) a 0 dBFS (1).
pub fn level_from_rms(rms: f32) -> f32 {
    if !rms.is_finite() || rms <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * rms.log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, PartialEq)]
pub enum MicError {
    NoDevice,
    AccessDenied,
    Busy,
    Other(String),
}

impl fmt::Display for MicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MicError::NoDevice => write!(f, "Nenhum microfone encontrado"),
            MicError::AccessDenied => write!(
                f,
                "O Windows bloqueou o acesso ao microfone (Configurações > Privacidade > Microfone)"
            ),
            MicError::Busy => write!(f, "O microfone está em uso exclusivo por outro programa"),
            MicError::Other(m) => write!(f, "Erro no microfone: {m}"),
        }
    }
}

impl MicError {
    /// Texto curto para a cápsula (o completo fica no Diagnóstico).
    pub fn short(&self) -> &'static str {
        match self {
            MicError::NoDevice => "Sem microfone",
            MicError::AccessDenied => "Microfone bloqueado",
            MicError::Busy => "Microfone em uso",
            MicError::Other(_) => "Erro no microfone",
        }
    }
}

/// Erros genéricos do backend: o WASAPI informa bloqueio de privacidade como E_ACCESSDENIED.
pub fn classify_backend(msg: &str) -> MicError {
    let m = msg.to_lowercase();
    if ["0x80070005", "acesso negado", "access is denied", "access denied"].iter().any(|k| m.contains(k)) {
        MicError::AccessDenied
    } else {
        MicError::Other(msg.to_string())
    }
}

/// Bloqueio pela privacidade do Windows (Configurações > Privacidade > Microfone), lido antes de abrir.
#[cfg(windows)]
pub fn consent_denied() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
    let read = |root, sub: &str| -> Option<String> {
        let key: Vec<u16> = sub.encode_utf16().chain([0]).collect();
        let name: Vec<u16> = "Value".encode_utf16().chain([0]).collect();
        let mut buf = [0u16; 32];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
        };
        ok.is_ok().then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
    };
    let deny = |v: Option<String>| v.is_some_and(|v| v.eq_ignore_ascii_case("Deny"));
    deny(read(HKEY_LOCAL_MACHINE, BASE))
        || deny(read(HKEY_CURRENT_USER, BASE))
        || deny(read(HKEY_CURRENT_USER, &format!(r"{BASE}\NonPackaged")))
}

#[cfg(not(windows))]
pub fn consent_denied() -> bool {
    false
}

fn map_err(e: cpal::Error) -> MicError {
    use cpal::ErrorKind as K;
    match e.kind() {
        K::PermissionDenied => MicError::AccessDenied,
        K::DeviceBusy => MicError::Busy,
        K::DeviceNotAvailable | K::DeviceChanged => MicError::NoDevice,
        _ => classify_backend(&e.to_string()),
    }
}

/// Acumula energia do sinal e entrega o nível no máximo a cada `EMIT_INTERVAL_MS`.
struct Accum {
    sum: f64,
    count: usize,
    last: Instant,
}

impl Accum {
    fn push(&mut self, it: impl Iterator<Item = f32>, on_level: &dyn Fn(f32)) {
        for x in it {
            self.sum += (x as f64) * (x as f64);
            self.count += 1;
        }
        if self.count > 0 && self.last.elapsed() >= Duration::from_millis(EMIT_INTERVAL_MS) {
            let r = (self.sum / self.count as f64).sqrt() as f32;
            on_level(level_from_rms(r));
            self.sum = 0.0;
            self.count = 0;
            self.last = Instant::now();
        }
    }
}

/// Microfone aberto só enquanto este valor existir; `stop` (ou drop) fecha o dispositivo.
pub struct MicMonitor {
    _stream: cpal::Stream,
}

impl MicMonitor {
    /// `device`: ID do endpoint (MMDevice) escolhido para o JARVIS; `None` ou ausente → padrão do Windows.
    pub fn start(
        device: Option<&str>,
        on_level: impl Fn(f32) + Send + 'static,
        on_error: impl Fn(MicError) + Send + 'static,
    ) -> Result<MicMonitor, MicError> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::SampleFormat as F;
        if consent_denied() {
            return Err(MicError::AccessDenied);
        }
        let host = cpal::default_host();
        let chosen = device
            .and_then(|id| format!("wasapi:{id}").parse::<cpal::DeviceId>().ok())
            .and_then(|id| host.device_by_id(&id));
        let dev = match chosen {
            Some(d) => d,
            None => host.default_input_device().ok_or(MicError::NoDevice)?,
        };
        let sup = dev.default_input_config().map_err(map_err)?;
        let fmt = sup.sample_format();
        let mut acc = Accum { sum: 0.0, count: 0, last: Instant::now() };
        let stream = dev
            .build_input_stream_raw(
                sup.config(),
                fmt,
                move |data, _| match fmt {
                    F::F32 => {
                        if let Some(s) = data.as_slice::<f32>() {
                            acc.push(s.iter().copied(), &on_level)
                        }
                    }
                    F::I16 => {
                        if let Some(s) = data.as_slice::<i16>() {
                            acc.push(s.iter().map(|&v| v as f32 / 32768.0), &on_level)
                        }
                    }
                    F::U16 => {
                        if let Some(s) = data.as_slice::<u16>() {
                            acc.push(s.iter().map(|&v| (v as f32 - 32768.0) / 32768.0), &on_level)
                        }
                    }
                    F::I32 => {
                        if let Some(s) = data.as_slice::<i32>() {
                            acc.push(s.iter().map(|&v| v as f32 / 2_147_483_648.0), &on_level)
                        }
                    }
                    _ => {}
                },
                move |e| on_error(map_err(e)),
                None,
            )
            .map_err(map_err)?;
        stream.play().map_err(map_err)?;
        Ok(MicMonitor { _stream: stream })
    }

    pub fn stop(self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rms_of_silence_is_zero() {
        assert_eq!(rms(&[0.0; 64]), 0.0);
        assert_eq!(rms(&[]), 0.0);
    }

    #[test]
    fn rms_of_full_square_is_one() {
        let s: Vec<f32> = (0..64).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        assert!((rms(&s) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn level_bounds() {
        assert_eq!(level_from_rms(0.0), 0.0);
        assert!((level_from_rms(1.0) - 1.0).abs() < 1e-6);
        assert!(level_from_rms(0.001) < 0.01);
        assert_eq!(level_from_rms(2.0), 1.0);
        assert_eq!(level_from_rms(f32::NAN), 0.0);
        let mid = level_from_rms(0.031_622_776); // −30 dBFS
        assert!((mid - 0.5).abs() < 0.01);
    }

    #[test]
    fn short_labels_fit_the_capsule() {
        assert_eq!(MicError::NoDevice.short(), "Sem microfone");
        assert_eq!(MicError::AccessDenied.short(), "Microfone bloqueado");
        assert_eq!(MicError::Busy.short(), "Microfone em uso");
        assert_eq!(MicError::Other("x".into()).short(), "Erro no microfone");
        for e in [MicError::NoDevice, MicError::AccessDenied, MicError::Busy, MicError::Other("x".into())] {
            assert!(e.short().chars().count() <= 20);
        }
    }

    #[test]
    fn access_denied_detected_from_backend_message() {
        assert_eq!(classify_backend("Acesso negado. (0x80070005)"), MicError::AccessDenied);
        assert_eq!(classify_backend("Access is denied."), MicError::AccessDenied);
        assert_eq!(classify_backend("HRESULT 0x80070005"), MicError::AccessDenied);
        assert_eq!(classify_backend("algo"), MicError::Other("algo".into()));
    }

    #[test]
    fn mic_error_messages_pt() {
        assert_eq!(MicError::NoDevice.to_string(), "Nenhum microfone encontrado");
        assert_eq!(
            MicError::AccessDenied.to_string(),
            "O Windows bloqueou o acesso ao microfone (Configurações > Privacidade > Microfone)"
        );
        assert_eq!(MicError::Busy.to_string(), "O microfone está em uso exclusivo por outro programa");
        assert_eq!(MicError::Other("x".into()).to_string(), "Erro no microfone: x");
    }
}

#[cfg(all(test, windows))]
mod real {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::{Arc, Mutex};

    /// Volume de gravação de cada microfone no Windows.
    #[test]
    #[ignore]
    fn volume_dos_microfones() {
        use crate::audio::executor::AudioBackend;
        let mut b = crate::audio::win::WinBackend::new().unwrap();
        for e in b.endpoints().unwrap().into_iter().filter(|e| e.flow == crate::audio::model::Flow::Capture && e.is_active()) {
            println!("VOL {}{}: {:?}", e.name, if e.default_console { " [padrão]" } else { "" }, b.volume(&e.id));
        }
    }

    /// Diagnóstico: nível de cada microfone por 3 s (nada é guardado). `cargo test --lib nivel_dos_microfones -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn nivel_dos_microfones() {
        let host = cpal::default_host();
        let padrao = host.default_input_device().and_then(|d| d.description().ok()).map(|d| d.name().to_string());
        for dev in host.input_devices().unwrap() {
            let nome = dev.description().map(|d| d.name().to_string()).unwrap_or_default();
            let Ok(sup) = dev.default_input_config() else { continue };
            if sup.sample_format() != cpal::SampleFormat::F32 {
                continue;
            }
            let acc = Arc::new(Mutex::new((0.0f64, 0usize, 0.0f32)));
            let a = acc.clone();
            let Ok(stream) = dev.build_input_stream(
                sup.config(),
                move |d: &[f32], _| {
                    let mut x = a.lock().unwrap();
                    for &s in d {
                        x.0 += (s * s) as f64;
                        x.1 += 1;
                        x.2 = x.2.max(s.abs());
                    }
                },
                |_| {},
                None,
            ) else {
                continue;
            };
            let _ = stream.play();
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(stream);
            let x = acc.lock().unwrap();
            let rms = (x.0 / x.1.max(1) as f64).sqrt();
            let marca = if Some(&nome) == padrao.as_ref() { " [padrão]" } else { "" };
            println!("MIC {nome}{marca}: amostras {} rms {:.1} dB pico {:.1} dB", x.1, 20.0 * rms.max(1e-9).log10(), 20.0 * (x.2 as f64).max(1e-9).log10());
        }
    }
}
