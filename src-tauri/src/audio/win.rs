//! Backend real: Windows Core Audio (MMDevice, EndpointVolume, sessões) e Kernel Streaming
//! (reconexão Bluetooth documentada em ksmedia.h: `KSPROPSETID_BtAudio`).

use super::executor::{AppSession, AudioBackend};
use super::model::{Bus, Endpoint, EndpointState, Flow, FormFactor};
use super::policy_config;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::{
    PKEY_DeviceInterface_FriendlyName, PKEY_Device_ContainerId, PKEY_Device_EnumeratorName, PKEY_Device_FriendlyName,
};
use windows::Win32::Foundation::{CloseHandle, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateExpired, EDataFlow, IAudioSessionControl2,
    IAudioSessionManager2, IConnector, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart, ISimpleAudioVolume,
    MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED, PKEY_AudioEndpoint_FormFactor,
};
use windows::Win32::Media::KernelStreaming::{
    IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT,
    KSPROPERTY_TYPE_GET, KSPROPSETID_BtAudio,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToGUID, PropVariantToStringAlloc, PropVariantToUInt32};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;

fn err(e: windows::core::Error) -> String {
    format!("{} (0x{:08X})", e.message().trim(), e.code().0 as u32)
}

/// Inicializa COM (MTA) na thread atual enquanto viver.
pub struct ComGuard(bool);

impl ComGuard {
    pub fn new() -> Self {
        // S_OK/S_FALSE: inicializado por nós; RPC_E_CHANGED_MODE: já em STA, serve do mesmo jeito.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        ComGuard(hr.is_ok())
    }
}

impl Default for ComGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub fn enumerator() -> Result<IMMDeviceEnumerator, String> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(err)
}

pub fn pwstr_take(p: PWSTR) -> String {
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as _)) };
    s
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn prop_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    let pv = unsafe { store.GetValue(key) }.ok()?;
    let p = unsafe { PropVariantToStringAlloc(&pv) }.ok()?;
    Some(pwstr_take(p)).filter(|s| !s.is_empty())
}

fn device_id(dev: &IMMDevice) -> Result<String, String> {
    Ok(pwstr_take(unsafe { dev.GetId() }.map_err(err)?))
}

fn data_flow(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Render => eRender,
        Flow::Capture => eCapture,
    }
}

/// Campos são liberados na ordem declarada: o enumerador antes de `CoUninitialize`.
pub struct WinBackend {
    en: IMMDeviceEnumerator,
    _com: ComGuard,
}

impl WinBackend {
    pub fn new() -> Result<Self, String> {
        let com = ComGuard::new();
        Ok(Self { en: enumerator()?, _com: com })
    }

    fn device(&self, id: &str) -> Result<IMMDevice, String> {
        let w = wide(id);
        unsafe { self.en.GetDevice(PCWSTR(w.as_ptr())) }.map_err(err)
    }

    fn endpoint_volume(&self, id: &str) -> Result<IAudioEndpointVolume, String> {
        unsafe { self.device(id)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.map_err(err)
    }

    fn default_id(&self, flow: Flow, console: bool) -> Option<String> {
        let role = if console { eConsole } else { eCommunications };
        let dev = unsafe { self.en.GetDefaultAudioEndpoint(data_flow(flow), role) }.ok()?;
        device_id(&dev).ok()
    }

    /// Sessões de áudio por aplicativo em todas as saídas ativas, com o volume de cada uma.
    fn session_controls(&self) -> Result<Vec<(String, ISimpleAudioVolume)>, String> {
        let mut out = Vec::new();
        let col = unsafe { self.en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }.map_err(err)?;
        for i in 0..unsafe { col.GetCount() }.map_err(err)? {
            let Ok(dev) = (unsafe { col.Item(i) }) else { continue };
            let Ok(mgr) = (unsafe { dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else { continue };
            let Ok(list) = (unsafe { mgr.GetSessionEnumerator() }) else { continue };
            for j in 0..unsafe { list.GetCount() }.unwrap_or(0) {
                let Ok(ctl) = (unsafe { list.GetSession(j) }) else { continue };
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                if unsafe { ctl2.IsSystemSoundsSession() } == windows::Win32::Foundation::S_OK {
                    continue;
                }
                if unsafe { ctl2.GetState() }.is_ok_and(|s| s == AudioSessionStateExpired) {
                    continue;
                }
                let pid = unsafe { ctl2.GetProcessId() }.unwrap_or(0);
                let Some(name) = process_name(pid) else { continue };
                let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
                out.push((name, vol));
            }
        }
        Ok(out)
    }

    /// Caminho até o filtro KS do aparelho Bluetooth, onde fica `KSPROPSETID_BtAudio`.
    fn ks_control(&self, id: &str) -> Result<IKsControl, String> {
        unsafe {
            let topo = self.device(id)?.Activate::<IDeviceTopology>(CLSCTX_ALL, None).map_err(err)?;
            let conn: IConnector = topo.GetConnector(0).map_err(err)?;
            let other: IConnector = conn.GetConnectedTo().map_err(err)?;
            let part: IPart = other.cast().map_err(err)?;
            let mut raw: *mut std::ffi::c_void = std::ptr::null_mut();
            part.Activate(CLSCTX_INPROC_SERVER.0, &IKsControl::IID, Some(&mut raw)).map_err(err)?;
            if raw.is_null() {
                return Err("driver Bluetooth sem controle de conexão".into());
            }
            Ok(IKsControl::from_raw(raw))
        }
    }
}

fn process_name(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = std::path::Path::new(&path).file_stem()?.to_string_lossy().to_lowercase();
        Some(stem)
    }
}

impl AudioBackend for WinBackend {
    fn endpoints(&mut self) -> Result<Vec<Endpoint>, String> {
        let mut out = Vec::new();
        for flow in [Flow::Render, Flow::Capture] {
            let dc = self.default_id(flow, true);
            let dm = self.default_id(flow, false);
            let mask = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0 | DEVICE_STATE_DISABLED.0);
            let col = unsafe { self.en.EnumAudioEndpoints(data_flow(flow), mask) }.map_err(err)?;
            for i in 0..unsafe { col.GetCount() }.map_err(err)? {
                let Ok(dev) = (unsafe { col.Item(i) }) else { continue };
                let Ok(id) = device_id(&dev) else { continue };
                let state = unsafe { dev.GetState() }.map(|s| EndpointState::from_raw(s.0)).unwrap_or(EndpointState::NotPresent);
                let Ok(store) = (unsafe { dev.OpenPropertyStore(STGM_READ) }) else { continue };
                let name = prop_string(&store, &PKEY_Device_FriendlyName).unwrap_or_else(|| "Dispositivo sem nome".into());
                let device = prop_string(&store, &PKEY_DeviceInterface_FriendlyName).unwrap_or_default();
                let bus = prop_string(&store, &PKEY_Device_EnumeratorName).map(|s| Bus::from_enumerator(&s)).unwrap_or(Bus::Unknown);
                let form = unsafe { store.GetValue(&PKEY_AudioEndpoint_FormFactor) }
                    .ok()
                    .and_then(|pv| unsafe { PropVariantToUInt32(&pv) }.ok())
                    .map(FormFactor::from_raw)
                    .unwrap_or(FormFactor::Unknown);
                let container = unsafe { store.GetValue(&PKEY_Device_ContainerId) }
                    .ok()
                    .and_then(|pv| unsafe { PropVariantToGUID(&pv) }.ok())
                    // GUID nulo e o "contêiner genérico" dos drivers virtuais não identificam aparelho.
                    .filter(|g| *g != GUID::zeroed() && *g != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff))
                    .map(|g| format!("{g:?}"));
                out.push(Endpoint {
                    default_console: dc.as_deref() == Some(id.as_str()),
                    default_comms: dm.as_deref() == Some(id.as_str()),
                    id,
                    name,
                    device,
                    flow,
                    state,
                    bus,
                    form,
                    container,
                });
            }
        }
        Ok(out)
    }

    fn set_default(&mut self, id: &str, console: bool, comms: bool) -> Result<(), String> {
        let mut roles = Vec::new();
        if console {
            roles.extend([eConsole, eMultimedia]);
        }
        if comms {
            roles.push(eCommunications);
        }
        policy_config::set_default_endpoint(id, &roles)
    }

    fn volume(&mut self, id: &str) -> Result<(f32, bool), String> {
        let v = self.endpoint_volume(id)?;
        unsafe { Ok((v.GetMasterVolumeLevelScalar().map_err(err)?, v.GetMute().map_err(err)?.as_bool())) }
    }

    fn set_volume(&mut self, id: &str, v: f32) -> Result<(), String> {
        let ev = self.endpoint_volume(id)?;
        unsafe { ev.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()) }.map_err(err)
    }

    fn set_mute(&mut self, id: &str, mute: bool) -> Result<(), String> {
        let ev = self.endpoint_volume(id)?;
        unsafe { ev.SetMute(mute, std::ptr::null()) }.map_err(err)
    }

    fn sessions(&mut self) -> Result<Vec<AppSession>, String> {
        let mut out: Vec<AppSession> = Vec::new();
        for (process, vol) in self.session_controls()? {
            let volume = unsafe { vol.GetMasterVolume() }.unwrap_or(0.0);
            let muted = unsafe { vol.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
            // Um app pode ter várias sessões (abas, saídas): mostra uma linha por app.
            if !out.iter().any(|s| s.process == process) {
                out.push(AppSession { display: process.clone(), process, volume, muted });
            }
        }
        out.sort_by(|a, b| a.process.cmp(&b.process));
        Ok(out)
    }

    fn set_session_volume(&mut self, process: &str, v: f32) -> Result<(), String> {
        let mut found = false;
        for (p, vol) in self.session_controls()? {
            if p == process {
                unsafe { vol.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null()) }.map_err(err)?;
                found = true;
            }
        }
        if found { Ok(()) } else { Err("aplicativo sem som aberto".into()) }
    }

    fn set_session_mute(&mut self, process: &str, mute: bool) -> Result<(), String> {
        let mut found = false;
        for (p, vol) in self.session_controls()? {
            if p == process {
                unsafe { vol.SetMute(mute, std::ptr::null()) }.map_err(err)?;
                found = true;
            }
        }
        if found { Ok(()) } else { Err("aplicativo sem som aberto".into()) }
    }

    fn bluetooth(&mut self, id: &str, connect: bool) -> Result<(), String> {
        let ks = self.ks_control(id)?;
        let prop = if connect { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
        let ident = KSIDENTIFIER {
            Anonymous: KSIDENTIFIER_0 {
                Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: prop.0 as u32, Flags: KSPROPERTY_TYPE_GET },
            },
        };
        let mut returned = 0u32;
        unsafe {
            ks.KsProperty(&ident, std::mem::size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned)
        }
        .map_err(err)
    }

    fn test_tone(&mut self, id: &str) -> Result<(), String> {
        super::tone::play(id)
    }

    fn open_pairing(&mut self) -> Result<(), String> {
        std::process::Command::new("explorer.exe")
            .arg("ms-settings:bluetooth")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn sleep_ms(&mut self, ms: u64) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

/// Testes no Windows real: `cargo test --lib -- --ignored --test-threads=1 audio::win`.
/// Mudam o volume/padrão por instantes e sempre restauram (inclusive em pânico).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn inventario_real() {
        let mut be = WinBackend::new().unwrap();
        let eps = be.endpoints().unwrap();
        assert!(!eps.is_empty());
        for e in &eps {
            println!("{:?} {:?} {:?} {:?} {} | {} | {:?} def={}", e.flow, e.state, e.bus, e.form, e.name, e.device, e.container, e.default_console);
        }
        assert!(eps.iter().any(|e| e.flow == Flow::Render && e.default_console));
        assert!(eps.iter().all(|e| !e.id.is_empty()));
        // Inventário estável: IDs persistentes.
        let again: Vec<String> = be.endpoints().unwrap().into_iter().map(|e| e.id).collect();
        assert_eq!(eps.iter().map(|e| e.id.clone()).collect::<Vec<_>>(), again);
    }

    #[test]
    #[ignore]
    fn volume_ida_e_volta_real() {
        let mut be = WinBackend::new().unwrap();
        let id = be.default_id(Flow::Render, true).unwrap();
        let (orig, muted) = be.volume(&id).unwrap();
        struct Restore(String, f32, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                let mut be = WinBackend::new().unwrap();
                let _ = be.set_volume(&self.0, self.1);
                let _ = be.set_mute(&self.0, self.2);
            }
        }
        let _guard = Restore(id.clone(), orig, muted);
        let target = if orig > 0.5 { orig - 0.1 } else { orig + 0.1 };
        be.set_volume(&id, target).unwrap();
        assert!((be.volume(&id).unwrap().0 - target).abs() < 0.02);
        be.set_mute(&id, !muted).unwrap();
        assert_eq!(be.volume(&id).unwrap().1, !muted);
        println!("sessões: {:?}", be.sessions().unwrap());
    }

    #[test]
    #[ignore]
    fn troca_de_padrao_real() {
        let mut be = WinBackend::new().unwrap();
        let eps = be.endpoints().unwrap();
        let cur = eps.iter().find(|e| e.flow == Flow::Render && e.default_console).unwrap().clone();
        let comms = eps.iter().find(|e| e.flow == Flow::Render && e.default_comms).map(|e| e.id.clone());
        let Some(other) = eps.iter().find(|e| e.flow == Flow::Render && e.is_active() && e.id != cur.id).cloned() else {
            println!("só uma saída ativa: nada a trocar");
            return;
        };
        struct Restore(String, Option<String>);
        impl Drop for Restore {
            fn drop(&mut self) {
                let mut be = WinBackend::new().unwrap();
                let _ = be.set_default(&self.0, true, false);
                if let Some(c) = &self.1 {
                    let _ = be.set_default(c, false, true);
                }
            }
        }
        let _guard = Restore(cur.id.clone(), comms);
        be.set_default(&other.id, true, false).unwrap();
        assert_eq!(be.default_id(Flow::Render, true).as_deref(), Some(other.id.as_str()));
        be.set_default(&cur.id, true, false).unwrap();
        assert_eq!(be.default_id(Flow::Render, true).as_deref(), Some(cur.id.as_str()));
    }
}
