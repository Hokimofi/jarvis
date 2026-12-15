//! Copia texto para a área de transferência do Windows.

use windows::Win32::Foundation::{GlobalFree, HANDLE};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT: u32 = 13;

pub fn set_text(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    let err = |e: windows::core::Error| format!("Não consegui copiar: {}", e.message());
    unsafe {
        OpenClipboard(None).map_err(err)?;
        let out = (|| {
            EmptyClipboard().map_err(err)?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).map_err(err)?;
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                let _ = GlobalFree(Some(mem));
                return Err("Não consegui copiar.".to_string());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(mem);
            // Depois de aceito, o Windows passa a ser dono da memória.
            if let Err(e) = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))) {
                let _ = GlobalFree(Some(mem));
                return Err(err(e));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        out
    }
}
