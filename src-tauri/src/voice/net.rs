//! "Tem internet?" pela própria detecção do Windows (instantânea, sem tocar em nenhum servidor).

use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Na dúvida (COM falhou), considera online: a sessão falhará com aviso claro se não for.
pub fn is_online() -> bool {
    let _com = crate::audio::win::ComGuard::new();
    unsafe { CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL).and_then(|m| m.IsConnectedToInternet()) }
        .map(|v| v.as_bool())
        .unwrap_or(true)
}
