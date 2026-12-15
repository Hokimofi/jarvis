//! Preferências de áudio (`audio.json`): apelidos, rota só-JARVIS, histórico e alternativas.

use super::journal::VolumeJournal;
use super::model::Flow;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE_NAME: &str = "audio.json";
pub const CORRUPT_NAME: &str = "audio.corrompido.json";
pub const HISTORY_MAX: usize = 5;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alias {
    pub name: String,
    pub endpoint_id: String,
    pub flow: Flow,
}

/// Padrões do Windows antes de uma troca feita pelo JARVIS.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DefaultsSnapshot {
    pub render_console: Option<String>,
    pub render_comms: Option<String>,
    pub capture_console: Option<String>,
    pub capture_comms: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioPrefs {
    pub version: u32,
    pub aliases: Vec<Alias>,
    /// Saída usada só pela voz do JARVIS (None = segue o padrão do Windows).
    pub jarvis_output: Option<String>,
    /// Entrada usada só pelo JARVIS (None = segue o padrão do Windows).
    pub jarvis_input: Option<String>,
    /// Pilha de padrões anteriores (mais recente por último).
    pub history: Vec<DefaultsSnapshot>,
    /// Último dispositivo que o JARVIS tornou padrão em cada fluxo (para fallback só do que é dele).
    pub owned_render: Option<String>,
    pub owned_capture: Option<String>,
    /// Alternativas autorizadas, em ordem de preferência.
    pub fallback_render: Vec<String>,
    pub fallback_capture: Vec<String>,
    /// Teto para comandos de volume (não se aplica ao controle deslizante manual).
    pub max_volume: u8,
    /// "Diminui o volume de tudo" leva o volume a este percentual do atual.
    pub reduce_to: u8,
    /// Ao trocar a saída/entrada global, trocar também o dispositivo de comunicação.
    pub change_comms: bool,
    pub journal: VolumeJournal,
}

impl Default for AudioPrefs {
    fn default() -> Self {
        Self {
            version: 1,
            aliases: Vec::new(),
            jarvis_output: None,
            jarvis_input: None,
            history: Vec::new(),
            owned_render: None,
            owned_capture: None,
            fallback_render: Vec::new(),
            fallback_capture: Vec::new(),
            max_volume: 80,
            reduce_to: 50,
            change_comms: true,
            journal: VolumeJournal::default(),
        }
    }
}

impl AudioPrefs {
    pub fn sanitized(mut self) -> Self {
        self.version = 1;
        self.max_volume = self.max_volume.clamp(10, 100);
        self.reduce_to = self.reduce_to.clamp(5, 95);
        self.aliases.retain(|a| !a.name.trim().is_empty() && !a.endpoint_id.is_empty());
        for a in &mut self.aliases {
            a.name = a.name.trim().to_string();
        }
        let keep = self.history.len().saturating_sub(HISTORY_MAX);
        self.history.drain(..keep);
        self.jarvis_output = self.jarvis_output.filter(|s| !s.is_empty());
        self.jarvis_input = self.jarvis_input.filter(|s| !s.is_empty());
        self
    }

    pub fn push_history(&mut self, snap: DefaultsSnapshot) {
        self.history.push(snap);
        let keep = self.history.len().saturating_sub(HISTORY_MAX);
        self.history.drain(..keep);
    }

    pub fn jarvis_route(&self, flow: Flow) -> Option<&String> {
        match flow {
            Flow::Render => self.jarvis_output.as_ref(),
            Flow::Capture => self.jarvis_input.as_ref(),
        }
    }

    pub fn set_jarvis_route(&mut self, flow: Flow, id: Option<String>) {
        match flow {
            Flow::Render => self.jarvis_output = id,
            Flow::Capture => self.jarvis_input = id,
        }
    }

    pub fn owned(&self, flow: Flow) -> Option<&String> {
        match flow {
            Flow::Render => self.owned_render.as_ref(),
            Flow::Capture => self.owned_capture.as_ref(),
        }
    }

    pub fn set_owned(&mut self, flow: Flow, id: Option<String>) {
        match flow {
            Flow::Render => self.owned_render = id,
            Flow::Capture => self.owned_capture = id,
        }
    }

    pub fn fallbacks(&self, flow: Flow) -> &[String] {
        match flow {
            Flow::Render => &self.fallback_render,
            Flow::Capture => &self.fallback_capture,
        }
    }

    /// Algo para vigiar mesmo antes do primeiro uso de áudio na sessão.
    pub fn needs_watch(&self) -> bool {
        self.jarvis_output.is_some()
            || self.jarvis_input.is_some()
            || self.owned_render.is_some()
            || self.owned_capture.is_some()
    }
}

pub fn load_report(dir: &Path) -> (AudioPrefs, bool) {
    let (p, bad) = crate::settings::load_merged::<AudioPrefs>(dir, FILE_NAME, CORRUPT_NAME);
    (p.sanitized(), bad)
}

pub fn save(dir: &Path, p: &AudioPrefs) -> std::io::Result<()> {
    crate::settings::save_json(dir, FILE_NAME, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padroes() {
        let p = AudioPrefs::default();
        assert_eq!(p.max_volume, 80);
        assert_eq!(p.reduce_to, 50);
        assert!(p.change_comms);
        assert!(!p.needs_watch());
    }

    #[test]
    fn ida_e_volta() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = AudioPrefs::default();
        p.aliases.push(Alias { name: "JBL".into(), endpoint_id: "id1".into(), flow: Flow::Render });
        p.jarvis_output = Some("id1".into());
        save(dir.path(), &p).unwrap();
        let (q, bad) = load_report(dir.path());
        assert!(!bad);
        assert_eq!(q, p);
        assert!(q.needs_watch());
    }

    #[test]
    fn corrompido_vira_padrao_com_backup() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), b"{ nada").unwrap();
        let (p, bad) = load_report(dir.path());
        assert!(bad);
        assert_eq!(p, AudioPrefs::default());
        assert!(dir.path().join(CORRUPT_NAME).exists());
    }

    #[test]
    fn campo_ruim_preserva_os_bons_e_limita_faixas() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), br#"{"maxVolume": 300, "reduceTo": "x", "jarvisInput": "m1"}"#).unwrap();
        let (p, bad) = load_report(dir.path());
        assert!(bad);
        assert_eq!(p.jarvis_input.as_deref(), Some("m1"));
        assert_eq!(p.reduce_to, 50);
        // 300 não cabe em u8: campo inválido → padrão.
        assert_eq!(p.max_volume, 80);
    }

    #[test]
    fn historico_limitado() {
        let mut p = AudioPrefs::default();
        for i in 0..8 {
            p.push_history(DefaultsSnapshot { render_console: Some(format!("r{i}")), ..Default::default() });
        }
        assert_eq!(p.history.len(), HISTORY_MAX);
        assert_eq!(p.history.last().unwrap().render_console.as_deref(), Some("r7"));
    }
}
