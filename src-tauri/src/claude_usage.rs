//! Uso da assinatura Claude (janelas de 5 h e semanal), pelo meio oficial: o Claude Code entrega
//! `rate_limits` ao comando da barra de status. O JARVIS só cria o próprio script; quem liga é o Davi.
//! Sem dado, diz que não tem (nada de estimativa).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SCRIPT: &str = "claude-uso.ps1";
pub const DATA: &str = "claude-uso.json";
pub const THRESHOLDS: [u32; 5] = [70, 85, 90, 95, 100];

const SCRIPT_BODY: &str = r#"# Barra de status do Claude Code: guarda o uso para o JARVIS avisar.
$entrada = [Console]::In.ReadToEnd()
try {
  $j = $entrada | ConvertFrom-Json
  if ($j.rate_limits) {
    $j.rate_limits | ConvertTo-Json -Depth 4 | Set-Content -Path (Join-Path $PSScriptRoot "claude-uso.json") -Encoding UTF8
    "Claude: 5h $([int]$j.rate_limits.five_hour.used_percentage)% | semana $([int]$j.rate_limits.seven_day.used_percentage)%"
  }
} catch {}
"#;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Window {
    #[serde(default)]
    pub used_percentage: f64,
    #[serde(default)]
    pub resets_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Usage {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

pub fn parse(body: &str) -> Option<Usage> {
    let u: Usage = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    (u.five_hour.is_some() || u.seven_day.is_some()).then_some(u)
}

/// Janela que já zerou não conta mais.
fn live(w: Option<Window>, now_epoch: i64) -> Option<Window> {
    w.filter(|w| w.resets_at == 0 || w.resets_at > now_epoch)
}

pub fn describe(u: Option<Usage>, now_epoch: i64) -> String {
    let parts: Vec<String> = u
        .map(|u| {
            [("na janela de 5 horas", live(u.five_hour, now_epoch)), ("na semana", live(u.seven_day, now_epoch))]
                .into_iter()
                .filter_map(|(n, w)| w.map(|w| format!("{:.0}% {n}", w.used_percentage)))
                .collect()
        })
        .unwrap_or_default();
    if parts.is_empty() {
        "Não tenho dado de uso do Claude agora. Ele só chega com o monitor ligado e o Claude Code em uso no terminal.".into()
    } else {
        format!("Você usou {} do Claude.", parts.join(" e "))
    }
}

/// Lembra o último nível avisado de cada janela.
#[derive(Default)]
pub struct Alerts {
    seen: [(i64, u32); 2],
}

impl Alerts {
    /// Frases novas a falar (no máximo uma por janela por nível).
    pub fn check(&mut self, u: Usage, now_epoch: i64) -> Vec<String> {
        let mut out = Vec::new();
        for (i, (name, w)) in [("da janela de 5 horas", u.five_hour), ("semanal", u.seven_day)].into_iter().enumerate() {
            let Some(w) = live(w, now_epoch) else { continue };
            if self.seen[i].0 != w.resets_at {
                self.seen[i] = (w.resets_at, 0);
            }
            let level = THRESHOLDS.iter().rev().find(|t| w.used_percentage >= **t as f64).copied().unwrap_or(0);
            if level > self.seen[i].1 {
                self.seen[i].1 = level;
                out.push(format!("Seu Claude chegou a {level}% do limite {name}."));
            }
        }
        out
    }
}

pub fn script_path(config_dir: &Path) -> PathBuf {
    config_dir.join(SCRIPT)
}

/// Grava o script e devolve o pedido que o Davi cola no Claude para ligar o monitor.
pub fn prepare(config_dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
    let path = script_path(config_dir);
    std::fs::write(&path, SCRIPT_BODY).map_err(|e| e.to_string())?;
    Ok(format!(
        "Configure a barra de status do meu Claude Code (statusLine do tipo command) com: \
         powershell -NoProfile -ExecutionPolicy Bypass -File \"{}\". Se eu já tiver uma barra de status, \
         me mostre antes de trocar.",
        path.display()
    ))
}

pub fn read(config_dir: &Path) -> Option<Usage> {
    parse(&std::fs::read_to_string(config_dir.join(DATA)).ok()?)
}

pub fn now_epoch() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "quanto eu usei do claude?"
pub fn asks(text: &str) -> bool {
    let t = crate::audio::resolve::fold(text);
    let has = |w: &[&str]| t.split_whitespace().any(|x| w.contains(&x));
    // A transcrição às vezes escreve "cloud": aí só vale falando de uso ou limite.
    has(&["claude"]) && has(&["quanto", "uso", "limite", "usei", "usado", "gastei"]) || has(&["cloud"]) && has(&["uso", "limite"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(f: f64, s: f64, reset: i64) -> Usage {
        Usage { five_hour: Some(Window { used_percentage: f, resets_at: reset }), seven_day: Some(Window { used_percentage: s, resets_at: reset }) }
    }

    #[test]
    fn le_o_json_do_claude_code() {
        let body = "\u{feff}{\"five_hour\":{\"used_percentage\":41.5,\"resets_at\":9999999999},\"seven_day\":null}";
        let got = parse(body).unwrap();
        assert!(describe(Some(got), 1).contains("42% na janela de 5 horas") || describe(Some(got), 1).contains("41% na janela"));
        assert!(parse("{}").is_none() && parse("lixo").is_none());
        assert!(describe(None, 1).contains("Não tenho dado"));
        assert!(describe(Some(u(50.0, 50.0, 10)), 11).contains("Não tenho dado"), "janela que já zerou");
    }

    #[test]
    fn avisa_uma_vez_por_nivel_e_de_novo_na_janela_nova() {
        let mut a = Alerts::default();
        assert!(a.check(u(50.0, 10.0, 100), 1).is_empty());
        assert_eq!(a.check(u(91.0, 10.0, 100), 1), vec!["Seu Claude chegou a 90% do limite da janela de 5 horas."]);
        assert!(a.check(u(92.0, 10.0, 100), 1).is_empty());
        assert_eq!(a.check(u(96.0, 90.0, 100), 1).len(), 2);
        assert_eq!(a.check(u(72.0, 10.0, 200), 1), vec!["Seu Claude chegou a 70% do limite da janela de 5 horas."]);
    }

    #[test]
    fn script_vai_para_a_pasta_do_jarvis() {
        let d = std::env::temp_dir().join(format!("jarvis-uso-{}", std::process::id()));
        let pedido = prepare(&d).unwrap();
        assert!(pedido.contains(SCRIPT) && script_path(&d).is_file());
        assert!(asks("quanto eu já usei do Claude?"));
        assert!(!asks("abre no Claude"));
        assert!(!asks("quanto custa o cloud storage?"));
        assert!(!asks("o Claude ficou confuso"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
