//! Fase 2: dispositivos de áudio, Bluetooth pareado, volume e comandos locais.

pub mod command;
pub mod executor;
pub mod fallback;
pub mod journal;
pub mod model;
pub mod prefs;
pub mod resolve;
pub mod tone;

#[cfg(windows)]
pub mod policy_config;
#[cfg(windows)]
pub mod win;
#[cfg(windows)]
pub mod service;
#[cfg(windows)]
pub mod watch;
