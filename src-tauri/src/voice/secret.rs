//! Chave da API no Gerenciador de Credenciais do Windows (protegida pelo login do usuário via DPAPI).
//! Nunca vai para arquivo, log, frontend ou Git.

use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
};

pub const GEMINI_TARGET: &str = "JARVIS/gemini";
/// Limite do Windows para credencial genérica (5 * 512 bytes).
const MAX_BLOB: usize = 2560;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn set(target: &str, secret: &str) -> Result<(), String> {
    let secret = secret.trim();
    if secret.is_empty() {
        return Err("chave vazia".into());
    }
    if secret.len() > MAX_BLOB {
        return Err("chave longa demais".into());
    }
    let mut t = wide(target);
    let mut user = wide("JARVIS");
    let mut blob = secret.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: windows::core::PWSTR(t.as_mut_ptr()),
        Comment: windows::core::PWSTR::null(),
        LastWritten: FILETIME::default(),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: windows::core::PWSTR::null(),
        UserName: windows::core::PWSTR(user.as_mut_ptr()),
    };
    let r = unsafe { CredWriteW(&cred, 0) };
    blob.iter_mut().for_each(|b| *b = 0);
    r.map_err(|e| format!("não consegui guardar a chave: {}", e.message()))
}

pub fn get(target: &str) -> Option<String> {
    let t = wide(target);
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe { CredReadW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut p) }.ok()?;
    let out = unsafe {
        let c = &*p;
        let s = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
            None
        } else {
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            String::from_utf8(bytes.to_vec()).ok()
        };
        CredFree(p as *const _);
        s
    };
    out.filter(|s| !s.is_empty())
}

pub fn delete(target: &str) -> Result<(), String> {
    let t = wide(target);
    match unsafe { CredDeleteW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None) } {
        Ok(()) => Ok(()),
        Err(e) if get(target).is_none() => {
            let _ = e;
            Ok(())
        }
        Err(e) => Err(e.message().to_string()),
    }
}

/// Mostra só o fim da chave, para o usuário reconhecer qual está salva.
pub fn masked(secret: &str) -> String {
    let n = secret.chars().count();
    let tail: String = secret.chars().skip(n.saturating_sub(4)).collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ida_e_volta_no_gerenciador_de_credenciais() {
        let target = format!("JARVIS/teste-{}", std::process::id());
        assert_eq!(get(&target), None);
        set(&target, "  abc123XYZ  ").unwrap();
        assert_eq!(get(&target).as_deref(), Some("abc123XYZ"));
        set(&target, "outra").unwrap();
        assert_eq!(get(&target).as_deref(), Some("outra"));
        delete(&target).unwrap();
        assert_eq!(get(&target), None);
        delete(&target).unwrap(); // apagar o que não existe não é erro
        assert!(set(&target, "   ").is_err());
    }

    #[test]
    fn mascara() {
        assert_eq!(masked("AIzaSyABCDEF1234"), "••••1234");
        assert_eq!(masked("ab"), "••••ab");
    }
}
