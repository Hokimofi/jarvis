//! Configurações do JARVIS: valores validados, padrões seguros e gravação atômica.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE_NAME: &str = "settings.json";
pub const CORRUPT_NAME: &str = "settings.corrompido.json";
pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+J";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Corner {
    #[default]
    TopCenter,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub version: u32,
    pub hotkey: String,
    pub autostart: bool,
    pub corner: Corner,
    pub monitor: Option<String>,
    pub width: u32,
    pub height: u32,
    pub opacity: f32,
    pub display_seconds: u32,
    pub destroy_after_seconds: u32,
    pub mascot_always_visible: bool,
    pub eyes_follow_cursor: bool,
    pub economy_mode: bool,
    pub private_mode: bool,
    /// Ativação por voz ("Ei, JARVIS"); só funciona com o modelo baixado.
    pub wake_enabled: bool,
    /// Limiar do detector (0,05–0,99): menor = mais sensível, mais ativações acidentais.
    pub wake_threshold: f32,
    /// ID real do modelo Live escolhido (vem de `models.list`).
    pub gemini_model: Option<String>,
    pub voice_name: String,
    /// Conversa contínua: depois de responder, volta a ouvir (até ficar em silêncio).
    pub continuous: bool,
    /// Mostrar o texto do que foi dito e respondido na cápsula.
    pub transcription: bool,
    pub user_name: String,
    /// Fase 4: por onde conversar (Gemini, local, só comandos) e troca automática para o local.
    pub ai_preference: crate::voice::route::Preference,
    pub auto_switch: bool,
    /// Pasta de dados do JARVIS; `None` = `Documentos\JARVIS`.
    pub data_dir: Option<String>,
    /// Barulhinho quando um download termina.
    pub download_sound: bool,
    /// Cidade para a previsão do tempo (vazia = não consulta).
    pub city: String,
    /// O assistente inicial (diagnóstico) já foi mostrado.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
            hotkey: DEFAULT_HOTKEY.into(),
            autostart: false,
            corner: Corner::TopCenter,
            monitor: None,
            width: 200,
            height: 64,
            opacity: 0.96,
            display_seconds: 8,
            destroy_after_seconds: 60,
            mascot_always_visible: false,
            eyes_follow_cursor: true,
            economy_mode: false,
            private_mode: false,
            wake_enabled: false,
            wake_threshold: 0.5,
            gemini_model: None,
            voice_name: "Charon".into(),
            continuous: true,
            transcription: false,
            user_name: "Davi".into(),
            ai_preference: crate::voice::route::Preference::Auto,
            auto_switch: true,
            data_dir: None,
            download_sound: true,
            city: String::new(),
            welcomed: false,
        }
    }
}

impl Settings {
    /// Limita cada valor à sua faixa válida.
    pub fn sanitized(mut self) -> Settings {
        let d = Settings::default();
        self.version = d.version;
        let hk = self.hotkey.trim();
        self.hotkey = if hk.is_empty() { d.hotkey } else { hk.to_string() };
        self.monitor = self.monitor.filter(|m| !m.trim().is_empty());
        self.width = self.width.clamp(150, 480);
        self.height = self.height.clamp(48, 160);
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.5, 1.0) } else { d.opacity };
        self.display_seconds = self.display_seconds.clamp(2, 60);
        self.destroy_after_seconds = self.destroy_after_seconds.min(600);
        self.wake_threshold = if self.wake_threshold.is_finite() { self.wake_threshold.clamp(0.05, 0.99) } else { d.wake_threshold };
        self.city = self.city.trim().chars().take(80).collect();
        self.data_dir = self.data_dir.filter(|d| std::path::Path::new(d.trim()).is_absolute());
        self.gemini_model = self.gemini_model.filter(|m| m.starts_with("models/") && m.len() < 200);
        let voice = self.voice_name.trim();
        self.voice_name = if voice.is_empty() || voice.len() > 40 { d.voice_name.clone() } else { voice.to_string() };
        let name = self.user_name.trim();
        self.user_name = if name.is_empty() || name.chars().count() > 40 { d.user_name.clone() } else { name.to_string() };
        self
    }
}

/// Carrega as configurações; arquivo ausente ou inválido nunca impede o JARVIS de iniciar.
pub fn load(dir: &Path) -> Settings {
    load_report(dir).0
}

/// Decodifica UTF-8 (com ou sem BOM) e UTF-16 com BOM (padrão do `>` no PowerShell 5).
fn decode(bytes: &[u8]) -> Option<String> {
    let utf16 = |be: bool| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| if be { u16::from_be_bytes(c) } else { u16::from_le_bytes(c) })
            .collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8(bytes.to_vec()).ok().map(|t| t.trim_start_matches('\u{feff}').to_string()),
    }
}

/// Como `load`, informando se o arquivo existia mas tinha conteúdo inválido (total ou parcial).
/// Campos válidos são aproveitados um a um: um campo ruim não desfaz o modo privado, por exemplo.
pub fn load_report(dir: &Path) -> (Settings, bool) {
    let (s, bad) = load_merged::<Settings>(dir, FILE_NAME, CORRUPT_NAME);
    (s.sanitized(), bad)
}

/// Lê um JSON de configuração campo a campo sobre os padrões de `T`. Arquivo inválido (total ou
/// parcial) é copiado para `corrupt` e o retorno indica `true`. Ausente → padrões, `false`.
pub fn load_merged<T>(dir: &Path, file: &str, corrupt: &str) -> (T, bool)
where
    T: Serialize + serde::de::DeserializeOwned + Default,
{
    let Ok(bytes) = std::fs::read(dir.join(file)) else {
        return (T::default(), false);
    };
    let backup = || {
        let _ = std::fs::write(dir.join(corrupt), &bytes);
    };
    let parsed = decode(&bytes).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
    let Some(serde_json::Value::Object(fields)) = parsed else {
        backup();
        return (T::default(), true);
    };
    let mut merged = serde_json::to_value(T::default()).expect("padrões serializáveis");
    let mut bad = false;
    for (key, value) in fields {
        let mut trial = merged.clone();
        trial[key.as_str()] = value;
        if serde_json::from_value::<T>(trial.clone()).is_ok() {
            merged = trial;
        } else {
            bad = true;
        }
    }
    if bad {
        backup();
    }
    (serde_json::from_value::<T>(merged).unwrap_or_default(), bad)
}

/// Grava de forma atômica: arquivo temporário, `sync_all` e renomeação por cima.
pub fn save(dir: &Path, s: &Settings) -> std::io::Result<()> {
    save_json(dir, FILE_NAME, s)
}

/// Serializa `value` e grava atomicamente em `dir/file`.
pub fn save_json<T: Serialize>(dir: &Path, file: &str, value: &T) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{file}.tmp"));
    let json = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, dir.join(file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn voice_fields_sanitized() {
        let s = Settings {
            wake_threshold: 7.0,
            gemini_model: Some("../etc".into()),
            voice_name: "  ".into(),
            user_name: " Davi ".into(),
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.wake_threshold, 0.99);
        assert_eq!(s.gemini_model, None);
        assert_eq!(s.voice_name, "Charon");
        assert_eq!(s.user_name, "Davi");
        let nan = Settings { wake_threshold: f32::NAN, gemini_model: Some("models/x".into()), ..Settings::default() }.sanitized();
        assert_eq!(nan.wake_threshold, 0.5);
        assert_eq!(nan.gemini_model.as_deref(), Some("models/x"));
        assert!(!Settings::default().wake_enabled, "ativação por voz começa desligada");
        let d = Settings::default();
        assert_eq!(d.ai_preference, crate::voice::route::Preference::Auto);
        assert!(d.auto_switch);
        let j = serde_json::to_value(&d).unwrap();
        assert_eq!(j["aiPreference"], "auto");
    }

    #[test]
    fn defaults_match_spec() {
        let s = Settings::default();
        assert_eq!(s.version, 1);
        assert_eq!(s.hotkey, "Ctrl+Alt+J");
        assert!(!s.autostart);
        assert_eq!(s.corner, Corner::TopCenter);
        assert_eq!(s.monitor, None);
        assert_eq!((s.width, s.height), (200, 64));
        assert!((s.opacity - 0.96).abs() < f32::EPSILON);
        assert_eq!(s.display_seconds, 8);
        assert_eq!(s.destroy_after_seconds, 60);
        assert!(!s.mascot_always_visible);
        assert!(s.eyes_follow_cursor);
        assert!(!s.economy_mode);
        assert!(!s.private_mode);
    }

    #[test]
    fn sanitize_clamps() {
        let s = Settings {
            width: 9999,
            height: 1,
            opacity: 0.1,
            hotkey: "  ".into(),
            display_seconds: 0,
            destroy_after_seconds: 99_999,
            monitor: Some("".into()),
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.width, 480);
        assert_eq!(s.height, 48);
        assert!((s.opacity - 0.5).abs() < f32::EPSILON);
        assert_eq!(s.hotkey, "Ctrl+Alt+J");
        assert_eq!(s.display_seconds, 2);
        assert_eq!(s.destroy_after_seconds, 600);
        assert_eq!(s.monitor, None);
        let nan = Settings { opacity: f32::NAN, ..Settings::default() }.sanitized();
        assert!((nan.opacity - 0.96).abs() < f32::EPSILON);
    }

    #[test]
    fn load_missing_returns_default() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(d.path()), Settings::default());
    }

    #[test]
    fn load_corrupt_keeps_backup() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), "{x").unwrap();
        assert_eq!(load(d.path()), Settings::default());
        assert_eq!(fs::read_to_string(d.path().join(CORRUPT_NAME)).unwrap(), "{x");
    }

    #[test]
    fn load_out_of_range_is_sanitized() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), r#"{"width": 5000}"#).unwrap();
        assert_eq!(load(d.path()).width, 480);
    }

    #[test]
    fn save_is_atomic_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let s = Settings { width: 300, corner: Corner::TopLeft, ..Settings::default() };
        save(d.path(), &s).unwrap();
        save(d.path(), &s).unwrap();
        assert_eq!(load(d.path()), s);
        let names: Vec<_> = fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from(FILE_NAME)]);
    }

    #[test]
    fn load_with_utf8_bom() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), "\u{feff}{\"privateMode\": true, \"displaySeconds\": 3}").unwrap();
        let s = load(d.path());
        assert!(s.private_mode);
        assert_eq!(s.display_seconds, 3);
        assert!(!d.path().join(CORRUPT_NAME).exists());
    }

    #[test]
    fn load_utf16_le_with_bom() {
        let d = tempfile::tempdir().unwrap();
        let mut bytes = vec![0xFF, 0xFE];
        for u in r#"{"privateMode": true}"#.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        fs::write(d.path().join(FILE_NAME), bytes).unwrap();
        let (s, bad) = load_report(d.path());
        assert!(s.private_mode);
        assert!(!bad);
    }

    #[test]
    fn one_invalid_field_keeps_the_others() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), r#"{"privateMode": true, "corner": "center", "width": 300}"#).unwrap();
        let (s, bad) = load_report(d.path());
        assert!(s.private_mode, "um campo inválido não pode desligar o modo privado");
        assert_eq!(s.corner, Corner::TopCenter);
        assert_eq!(s.width, 300);
        assert!(bad);
        assert!(d.path().join(CORRUPT_NAME).exists());
    }

    #[test]
    fn non_utf8_bytes_are_backed_up() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), [0x80u8, 0x81, 0x7b]).unwrap();
        let (s, bad) = load_report(d.path());
        assert_eq!(s, Settings::default());
        assert!(bad);
        assert_eq!(fs::read(d.path().join(CORRUPT_NAME)).unwrap(), vec![0x80u8, 0x81, 0x7b]);
    }

    #[test]
    fn load_unknown_fields_ignored() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join(FILE_NAME), r#"{"futuro": 1, "economyMode": true}"#).unwrap();
        let s = load(d.path());
        assert!(s.economy_mode);
        assert_eq!(s.hotkey, DEFAULT_HOTKEY);
    }
}
