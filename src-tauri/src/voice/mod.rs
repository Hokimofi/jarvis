//! Fase 3: voz (Gemini Live) e ativação local.

#[cfg(windows)]
pub mod secret;
pub mod resample;
pub mod live_proto;
pub mod gemini;
pub mod player;
pub mod wake;
#[cfg(windows)]
pub mod session;
#[cfg(windows)]
pub mod commands;
pub mod turn;
pub mod quota;
pub mod route;
#[cfg(windows)]
pub mod net;
#[cfg(windows)]
pub mod router;
pub mod gain;
