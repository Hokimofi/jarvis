//! ADAPTADOR NÃO DOCUMENTADO — `IPolicyConfig` (CPolicyConfigClient).
//!
//! O Windows não oferece API pública para trocar o dispositivo de áudio padrão do sistema.
//! Esta interface interna é a mesma usada pelo Painel de Som; está estável do Windows 7 ao 11,
//! mas a Microsoft pode alterá-la sem aviso. Por isso fica isolada aqui, só a entrada
//! `SetDefaultEndpoint` é usada, e toda troca é verificada por releitura (`GetDefaultAudioEndpoint`)
//! antes de o JARVIS anunciar sucesso. Se falhar, nada além desta função precisa mudar.

#![allow(non_snake_case)]

use std::ffi::c_void;
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR};
use windows::Win32::Media::Audio::ERole;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Só a ordem e a quantidade de entradas da vtable importam até `SetDefaultEndpoint` (13ª).
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self, id: PCWSTR, fmt: *mut *mut c_void) -> HRESULT;
    fn GetDeviceFormat(&self, id: PCWSTR, default: i32, fmt: *mut *mut c_void) -> HRESULT;
    fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
    fn SetDeviceFormat(&self, id: PCWSTR, endpoint: *mut c_void, mix: *mut c_void) -> HRESULT;
    fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, def: *mut i64, min: *mut i64) -> HRESULT;
    fn SetProcessingPeriod(&self, id: PCWSTR, period: *mut i64) -> HRESULT;
    fn GetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn SetShareMode(&self, id: PCWSTR, mode: *mut c_void) -> HRESULT;
    fn GetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetPropertyValue(&self, id: PCWSTR, key: *const c_void, value: *mut c_void) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
}

/// Torna `id` o padrão do Windows nos papéis indicados. COM já deve estar inicializado.
pub fn set_default_endpoint(id: &str, roles: &[ERole]) -> Result<(), String> {
    let pc: IPolicyConfig = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
        .map_err(|e| format!("interface de troca indisponível neste Windows: {}", e.message()))?;
    let w: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    for role in roles {
        unsafe { pc.SetDefaultEndpoint(PCWSTR(w.as_ptr()), *role) }.ok().map_err(|e| e.message().to_string())?;
    }
    Ok(())
}
