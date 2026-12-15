//! Registro de depuração opcional (variável de ambiente `JARVIS_DEBUG=1`), sem dados sensíveis.

use std::io::Write;
use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Instant> = OnceLock::new();

pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("JARVIS_DEBUG").is_ok_and(|v| v == "1"))
}

pub fn log(msg: &str) {
    if !enabled() {
        return;
    }
    let t = START.get_or_init(Instant::now).elapsed().as_millis();
    let path = std::env::temp_dir().join("jarvis-debug.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{t:>8} ms  {msg}");
    }
}
