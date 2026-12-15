//! Voz local (Piper, voz `pt_BR-faber-medium`, vozes MIT; programa GPL-3.0 usado como processo
//! separado). Medido: RTF 0,12 na CPU. Saída crua 22 050 Hz PCM16 → 24 kHz para o reprodutor da voz.

use super::runtime::ascii_path;
use crate::voice::resample::{f32_to_pcm16, pcm16_to_f32, Resampler};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub const PIPER_RATE: u32 = 22_050;
pub const OUT_RATE: u32 = 24_000;

/// Texto falado: uma linha, sem quebras (o Piper lê uma frase por linha).
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// PCM16 22 050 Hz → PCM16 24 kHz (formato que o `Player` recebe).
pub fn to_player_rate(raw: &[u8]) -> Vec<u8> {
    let mut rs = Resampler::new(PIPER_RATE, OUT_RATE);
    f32_to_pcm16(&rs.process(&pcm16_to_f32(raw)))
}

/// Sintetiza `text` e devolve PCM16 24 kHz. Processo curto, sem janela.
pub fn speak(piper: &Path, voice: &Path, text: &str) -> Result<Vec<u8>, String> {
    use std::os::windows::process::CommandExt;
    ascii_path(piper)?;
    ascii_path(voice)?;
    let mut child = Command::new(piper)
        .arg("-m")
        .arg(voice)
        .arg("--output_raw")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("Não consegui iniciar a voz local: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("voz local sem entrada")?
        .write_all(format!("{}\n", one_line(text)).as_bytes())
        .map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("A voz local não gerou áudio.".into());
    }
    Ok(to_player_rate(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uma_linha_so() {
        assert_eq!(one_line("Olá,\n  Davi.\tTudo  certo?"), "Olá, Davi. Tudo certo?");
    }

    #[test]
    fn converte_taxa() {
        let raw = vec![0u8; PIPER_RATE as usize * 2]; // 1 s
        let out = to_player_rate(&raw);
        assert!((out.len() as i64 / 2 - OUT_RATE as i64).abs() <= 2);
    }

    /// Com os componentes em %APPDATA%\JARVIS\local: gera fala de verdade.
    #[test]
    #[ignore]
    fn fala_real() {
        let base = std::path::PathBuf::from(std::env::var("APPDATA").unwrap()).join(r"JARVIS\local");
        let pcm = speak(&base.join(r"piper\piper\piper.exe"), &base.join(r"voz\pt_BR-faber-medium.onnx"), "Sistemas online, Davi.").unwrap();
        assert!(pcm.len() > OUT_RATE as usize, "menos de 0,5 s de fala: {}", pcm.len());
    }
}
