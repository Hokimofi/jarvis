//! Palavra de ativação local (openWakeWord: melspectrogram → embedding → "hey_jarvis"), em Rust puro
//! com tract. O áudio fica só em memória, em blocos de 80 ms; nada é enviado antes da ativação.
//! Pesos do classificador: CC BY-NC-SA 4.0 (uso pessoal); front-end: Apache-2.0. Download voluntário.

use super::resample::Resampler;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tract_onnx::prelude::*;

pub struct ModelFile {
    pub name: &'static str,
    pub sha256: &'static str,
    pub size: u64,
}

const BASE_URL: &str = "https://github.com/dscripka/openWakeWord/releases/download/v0.5.1";
pub const MODELS: [ModelFile; 3] = [
    ModelFile { name: "melspectrogram.onnx", sha256: "ba2b0e0f8b7b875369a2c89cb13360ff53bac436f2895cced9f479fa65eb176f", size: 1_087_958 },
    ModelFile { name: "embedding_model.onnx", sha256: "70d164290c1d095d1d4ee149bc5e00543250a7316b59f31d056cff7bd3075c1f", size: 1_326_578 },
    ModelFile { name: "hey_jarvis_v0.1.onnx", sha256: "94a13cfe60075b132f6a472e7e462e8123ee70861bc3fb58434a73712ee0d2cb", size: 1_271_370 },
];
pub const LICENSE_NOTE: &str = "Modelos openWakeWord v0.5.1 (David Scripka). Classificador \"hey jarvis\": \
    CC BY-NC-SA 4.0, só uso pessoal não comercial. Melspectrogram e embedding: Apache-2.0. Cerca de 3,7 MB.";

const CHUNK: usize = 1280; // 80 ms a 16 kHz
const RATE: u32 = 16_000;
/// Depois de uma ativação, ignora novas por este tempo (a mesma fala não dispara duas vezes).
const COOLDOWN: Duration = Duration::from_secs(2);

pub fn models_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("modelos").join("openwakeword")
}

pub fn installed(dir: &Path) -> bool {
    MODELS.iter().all(|m| std::fs::metadata(dir.join(m.name)).is_ok_and(|md| md.len() == m.size))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Baixa os três arquivos oficiais, confere tamanho e SHA-256 e só então grava (atômico por arquivo).
pub fn download(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for m in &MODELS {
        if std::fs::metadata(dir.join(m.name)).is_ok_and(|md| md.len() == m.size) {
            continue;
        }
        let resp = ureq::get(&format!("{BASE_URL}/{}", m.name))
            .config()
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .call()
            .map_err(|_| "Não consegui baixar o modelo de ativação (sem conexão?).".to_string())?;
        let mut bytes = Vec::with_capacity(m.size as usize);
        resp.into_body()
            .into_reader()
            .take(m.size + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 != m.size || sha256_hex(&bytes) != m.sha256 {
            return Err(format!("O arquivo {} veio diferente do oficial; não instalei.", m.name));
        }
        let tmp = dir.join(format!("{}.tmp", m.name));
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(m.name)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Confere o SHA-256 dos arquivos instalados (antes de carregar; ~4 MB).
pub fn verify(dir: &Path) -> Result<(), String> {
    for m in &MODELS {
        let bytes = std::fs::read(dir.join(m.name)).map_err(|_| "Modelo de ativação ausente; baixe de novo.".to_string())?;
        if sha256_hex(&bytes) != m.sha256 {
            return Err(format!("O arquivo {} foi alterado; baixe o modelo de ativação de novo.", m.name));
        }
    }
    Ok(())
}

type Plan = SimplePlan<TypedFact, Box<dyn TypedOp>, Graph<TypedFact, Box<dyn TypedOp>>>;

fn load(path: &Path, shape: &[usize]) -> TractResult<Plan> {
    tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact(shape).into())?.into_optimized()?.into_runnable()
}

/// Detector em streaming: um escore (0..1) por bloco de 80 ms.
pub struct Detector {
    mel: Plan,
    emb: Plan,
    cls: Plan,
    raw: Vec<f32>,
    mels: Vec<[f32; 32]>,
    feats: Vec<[f32; 96]>,
}

impl Detector {
    pub fn new(dir: &Path) -> Result<Self, String> {
        let e = |x: TractError| format!("modelo de ativação inválido: {x}");
        let mut d = Self {
            mel: load(&dir.join(MODELS[0].name), &[1, CHUNK + 480]).map_err(e)?,
            emb: load(&dir.join(MODELS[1].name), &[1, 76, 32, 1]).map_err(e)?,
            cls: load(&dir.join(MODELS[2].name), &[1, 16, 96]).map_err(e)?,
            raw: vec![0.0; 480],
            mels: vec![[1.0; 32]; 76],
            feats: Vec::new(),
        };
        // Aquecimento com ruído baixo (como o openWakeWord), para as janelas começarem cheias.
        let mut seed = 1u32;
        for _ in 0..16 {
            let noise: Vec<i16> = (0..CHUNK)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    ((seed >> 16) % 2000) as i16 - 1000
                })
                .collect();
            d.push(&noise).map_err(e)?;
        }
        Ok(d)
    }

    pub fn push(&mut self, chunk: &[i16]) -> TractResult<f32> {
        self.raw.extend(chunk.iter().map(|&s| s as f32));
        let start = self.raw.len() - (CHUNK + 480);
        let input = tract_ndarray::Array2::from_shape_vec((1, CHUNK + 480), self.raw[start..].to_vec())?;
        self.raw.drain(..start);
        let out = self.mel.run(tvec!(input.into_tensor().into()))?;
        let flat: Vec<f32> = out[0].to_array_view::<f32>()?.iter().copied().collect();
        for f in flat.as_chunks::<32>().0 {
            let mut row = [0f32; 32];
            row.iter_mut().zip(f).for_each(|(r, v)| *r = v / 10.0 + 2.0);
            self.mels.push(row);
        }
        let keep = self.mels.len().saturating_sub(120);
        self.mels.drain(..keep);
        let win: Vec<f32> = self.mels[self.mels.len() - 76..].iter().flat_map(|r| r.iter().copied()).collect();
        let out = self.emb.run(tvec!(tract_ndarray::Array4::from_shape_vec((1, 76, 32, 1), win)?.into_tensor().into()))?;
        let e: Vec<f32> = out[0].to_array_view::<f32>()?.iter().copied().collect();
        let mut row = [0f32; 96];
        row.copy_from_slice(&e[..96]);
        self.feats.push(row);
        let keep = self.feats.len().saturating_sub(32);
        self.feats.drain(..keep);
        if self.feats.len() < 16 {
            return Ok(0.0);
        }
        let win: Vec<f32> = self.feats[self.feats.len() - 16..].iter().flat_map(|r| r.iter().copied()).collect();
        let out = self.cls.run(tvec!(tract_ndarray::Array3::from_shape_vec((1, 16, 96), win)?.into_tensor().into()))?;
        Ok(out[0].to_array_view::<f32>()?.iter().copied().next().unwrap_or(0.0))
    }
}

/// Decide a ativação: escore acima do limiar, respeitando o intervalo anti-repetição.
pub struct Trigger {
    threshold: f32,
    last: Option<Instant>,
}

impl Trigger {
    pub fn new(threshold: f32) -> Self {
        Self { threshold: threshold.clamp(0.05, 0.99), last: None }
    }
    pub fn check(&mut self, score: f32, now: Instant) -> bool {
        if score < self.threshold || self.last.is_some_and(|t| now.duration_since(t) < COOLDOWN) {
            return false;
        }
        self.last = Some(now);
        true
    }
}

/// Escuta contínua com o microfone escolhido. Para ao ser descartada.
pub struct WakeListener {
    _stream: cpal::Stream,
}

impl WakeListener {
    /// `on_score` recebe todo escore (calibração/diagnóstico); `on_wake` só quando ativa.
    pub fn start(
        models: &Path,
        device: Option<&str>,
        threshold: f32,
        on_score: impl Fn(f32) + Send + 'static,
        on_wake: impl Fn() + Send + 'static,
        on_error: impl Fn(String) + Send + 'static,
    ) -> Result<Self, String> {
        let mut det = Detector::new(models)?;
        let host = cpal::default_host();
        let chosen = device
            .and_then(|id| format!("wasapi:{id}").parse::<cpal::DeviceId>().ok())
            .and_then(|id| host.device_by_id(&id));
        let dev = match chosen {
            Some(d) => d,
            None => host.default_input_device().ok_or("Nenhum microfone disponível.")?,
        };
        let sup = dev.default_input_config().map_err(|e| format!("Microfone indisponível: {e}"))?;
        if sup.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!("Formato de microfone sem suporte: {:?}", sup.sample_format()));
        }
        let config: cpal::StreamConfig = sup.config();
        let channels = config.channels as usize;
        let mut rs = Resampler::new(config.sample_rate, RATE);
        // Fila limitada (~2 s): se o processamento atrasar, blocos antigos são descartados.
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(25);
        let stream = dev
            .build_input_stream(
                config,
                move |data: &[f32], _| {
                    let mono: Vec<f32> = data.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
                    let _ = tx.try_send(rs.process(&mono));
                },
                move |e| on_error(format!("{e}")),
                None,
            )
            .map_err(|e| format!("Não consegui abrir o microfone: {e}"))?;
        std::thread::Builder::new()
            .name("jarvis-wake".into())
            .spawn(move || {
                let mut trig = Trigger::new(threshold);
                let mut gain = super::gain::Gain::default();
                let mut pending: Vec<i16> = Vec::with_capacity(CHUNK * 2);
                while let Ok(mut block) = rx.recv() {
                    gain.apply(&mut block);
                    pending.extend(block.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16));
                    while pending.len() >= CHUNK {
                        let chunk: Vec<i16> = pending.drain(..CHUNK).collect();
                        let Ok(score) = det.push(&chunk) else { continue };
                        on_score(score);
                        if trig.check(score, Instant::now()) {
                            on_wake();
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| format!("Não consegui iniciar o microfone: {e}"))?;
        Ok(Self { _stream: stream })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiar_e_intervalo_anti_repeticao() {
        let t0 = Instant::now();
        let mut t = Trigger::new(0.5);
        assert!(!t.check(0.4, t0));
        assert!(t.check(0.9, t0));
        assert!(!t.check(0.95, t0 + Duration::from_millis(500)), "mesma fala não dispara duas vezes");
        assert!(t.check(0.95, t0 + Duration::from_millis(2100)));
        assert_eq!(Trigger::new(5.0).threshold, 0.99);
    }

    #[test]
    fn hash_conhecido() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    /// Com os modelos instalados em %APPDATA%\JARVIS (ou na pasta do protótipo): silêncio não ativa.
    #[test]
    #[ignore]
    fn silencio_nao_ativa_real() {
        let dir = std::env::var("JARVIS_WAKE_MODELS").map(PathBuf::from).expect("JARVIS_WAKE_MODELS");
        let mut d = Detector::new(&dir).unwrap();
        let max = (0..50).map(|_| d.push(&[0i16; CHUNK]).unwrap()).fold(0f32, f32::max);
        assert!(max < 0.1, "{max}");
    }

    /// Frases gravadas (WAV 16 kHz mono, separadas por `;` em `JARVIS_WAKE_WAV`): cada uma ativa.
    #[test]
    #[ignore]
    fn frase_ativa_real() {
        let dir = std::env::var("JARVIS_WAKE_MODELS").map(PathBuf::from).expect("JARVIS_WAKE_MODELS");
        for f in std::env::var("JARVIS_WAKE_WAV").expect("JARVIS_WAKE_WAV").split(';') {
            let mut d = Detector::new(&dir).unwrap();
            let bytes = std::fs::read(f).unwrap();
            let mut pcm: Vec<i16> = bytes[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
            pcm.extend(vec![0i16; CHUNK * 12]);
            let max = pcm.as_chunks::<CHUNK>().0.iter().map(|c| d.push(c).unwrap()).fold(0f32, f32::max);
            println!("ESCORE {f} {max:.3}");
            assert!(max > 0.5, "{f}: {max}");
        }
    }
}
