//! "Tem internet?" pela própria detecção do Windows (instantânea, sem tocar em nenhum servidor).

use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Na dúvida (COM falhou), considera online: a sessão falhará com aviso claro se não for.
pub fn is_online() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    // A resposta vale por alguns segundos: ativar a cápsula não deve pagar a chamada do Windows toda vez.
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = *last
        && at.elapsed() < Duration::from_secs(5)
    {
        return v;
    }
    let v = query();
    *last = Some((Instant::now(), v));
    v
}

fn query() -> bool {
    let _com = crate::audio::win::ComGuard::new();
    unsafe { CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL).and_then(|m| m.IsConnectedToInternet()) }
        .map(|v| v.as_bool())
        .unwrap_or(true)
}
