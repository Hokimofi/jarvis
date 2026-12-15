//! Notificações do Windows sobre dispositivos de áudio (IMMNotificationClient).
//! Uma thread leve, iniciada só quando o áudio passa a ser usado, recebe os eventos,
//! agrupa rajadas e chama `on_change`.

use super::win::{enumerator, ComGuard};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::{implement, Result as WinResult, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    EDataFlow, ERole, IMMNotificationClient, IMMNotificationClient_Impl, DEVICE_STATE,
};

/// Rajadas de eventos (conectar um fone gera vários) viram uma só verificação.
const DEBOUNCE: Duration = Duration::from_millis(400);

#[implement(IMMNotificationClient)]
struct Client {
    tx: Sender<()>,
}

impl IMMNotificationClient_Impl for Client_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> WinResult<()> {
        let _ = self.tx.send(());
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> WinResult<()> {
        let _ = self.tx.send(());
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> WinResult<()> {
        let _ = self.tx.send(());
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _flow: EDataFlow, _role: ERole, _id: &PCWSTR) -> WinResult<()> {
        let _ = self.tx.send(());
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> WinResult<()> {
        Ok(()) // muito frequente e irrelevante aqui
    }
}

/// Inicia a vigilância numa thread própria. Fica ativa até o fim do processo.
pub fn start(on_change: impl Fn() + Send + 'static) -> std::result::Result<(), String> {
    let (ready_tx, ready_rx) = channel::<std::result::Result<(), String>>();
    std::thread::Builder::new()
        .name("jarvis-audio-watch".into())
        .spawn(move || {
            let _com = ComGuard::new();
            let (tx, rx) = channel::<()>();
            let en = match enumerator() {
                Ok(e) => e,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let client: IMMNotificationClient = Client { tx }.into();
            if let Err(e) = unsafe { en.RegisterEndpointNotificationCallback(&client) } {
                let _ = ready_tx.send(Err(e.message().to_string()));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            while rx.recv().is_ok() {
                loop {
                    match rx.recv_timeout(DEBOUNCE) {
                        Ok(()) => continue,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                on_change();
            }
        })
        .map_err(|e| e.to_string())?;
    ready_rx.recv_timeout(Duration::from_secs(5)).map_err(|_| "vigilância de áudio não respondeu".to_string())?
}
