//! Fase 4: programas locais sob demanda (reconhecimento de fala, modelo de linguagem, voz).

#[cfg(windows)]
pub mod runtime;
pub mod llm;
pub mod stt;
#[cfg(windows)]
pub mod tts;
pub mod manifest;
#[cfg(windows)]
pub mod servers;
#[cfg(windows)]
pub mod session;
#[cfg(windows)]
pub mod install;
#[cfg(windows)]
pub mod commands;
