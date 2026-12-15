//! Foto da tela (ou da janela da frente) **somente quando pedida**, reduzida e em JPEG.
//! Não grava em disco nem fica em memória depois do envio.

use crate::audio::resolve::fold;

const MAX_WIDTH: i32 = 1600;
const QUALITY: u8 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Screen,
    Window,
}

/// Janelas que não se fotografam sem o Davi fechar ou trocar de janela.
pub fn sensitive(title: &str) -> bool {
    let t = fold(title);
    ["senha", "password", "1password", "bitwarden", "keepass", "lastpass", "internet banking"].iter().any(|w| t.contains(w))
}

/// "olha minha tela", "vê essa janela", "o que você mudaria nessa capa aqui do site?"…
pub fn asks_to_look(text: &str) -> Option<Target> {
    let t = fold(text);
    let words: Vec<&str> = t.split_whitespace().collect();
    let has = |w: &[&str]| words.iter().any(|x| w.contains(x));
    let verb = has(&["olha", "olhe", "olhar", "ve", "veja", "ver", "analisa", "analise", "analisar", "le", "leia"]);
    let pointing = has(&["essa", "esse", "nessa", "nesse", "dessa", "desse", "minha", "na", "aqui"]);
    let target = has(&["tela", "janela"]);
    // "esse erro aqui", "nessa capa aqui desse site": apontando para algo que está à vista.
    let visible = has(&["aqui"]) && has(&["capa", "site", "erro", "bug", "pagina", "codigo", "design", "layout", "imagem"]);
    if !(target && (verb || pointing) || visible) {
        return None;
    }
    Some(if has(&["janela"]) { Target::Window } else { Target::Screen })
}

/// BGRA (de cima para baixo) → JPEG.
fn to_jpeg(bgra: &[u8], w: u16, h: u16) -> Result<Vec<u8>, String> {
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for p in bgra.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, QUALITY)
        .encode(&rgb, w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| format!("Não consegui preparar a imagem: {e}"))?;
    Ok(out)
}

#[cfg(windows)]
pub fn capture(target: Target) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject, SetStretchBltMode,
        StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HALFTONE, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetSystemMetrics, GetWindowRect, GetWindowTextW, SM_CXSCREEN, SM_CYSCREEN};

    let window = unsafe { GetForegroundWindow() };
    let mut title = [0u16; 256];
    let n = unsafe { GetWindowTextW(window, &mut title) }.max(0) as usize;
    if sensitive(&String::from_utf16_lossy(&title[..n])) {
        return Err("A janela da frente parece ter senhas ou dados bancários; não vou olhar.".into());
    }
    let (x, y, w, h) = match target {
        Target::Screen => (0, 0, unsafe { GetSystemMetrics(SM_CXSCREEN) }, unsafe { GetSystemMetrics(SM_CYSCREEN) }),
        Target::Window => {
            let mut r = RECT::default();
            unsafe { GetWindowRect(window, &mut r) }.map_err(|_| "Não achei a janela da frente.".to_string())?;
            (r.left, r.top, r.right - r.left, r.bottom - r.top)
        }
    };
    if w < 8 || h < 8 {
        return Err("Não achei o que capturar.".into());
    }
    let out_w = w.min(MAX_WIDTH);
    let out_h = (h as i64 * out_w as i64 / w as i64) as i32;
    let mut pixels = vec![0u8; out_w as usize * out_h as usize * 4];
    let ok = unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, out_w, out_h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let copied = StretchBlt(mem, 0, 0, out_w, out_h, Some(screen), x, y, w, h, SRCCOPY).as_bool();
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: out_w,
                biHeight: -out_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        SelectObject(mem, old);
        let lines = GetDIBits(mem, bmp, 0, out_h as u32, Some(pixels.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        copied && lines == out_h
    };
    if !ok {
        return Err("Não consegui capturar a tela.".into());
    }
    to_jpeg(&pixels, out_w as u16, out_h as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedidos_e_janelas_sensiveis() {
        assert_eq!(asks_to_look("olha minha tela aí, por que tá dando esse bug?"), Some(Target::Screen));
        assert_eq!(asks_to_look("Jarvis, vê essa janela"), Some(Target::Window));
        assert_eq!(asks_to_look("o que você adicionaria nessa capa aqui desse site?"), Some(Target::Screen));
        assert_eq!(asks_to_look("por que esse erro aqui tá aparecendo?"), Some(Target::Screen));
        assert_eq!(asks_to_look("o que tem na minha tela?"), Some(Target::Screen));
        assert_eq!(asks_to_look("quero comprar uma tela nova"), None);
        assert!(sensitive("Bitwarden - Cofre") && sensitive("Alterar Senha"));
        assert!(!sensitive("index.html - Visual Studio Code"));
    }

    #[cfg(windows)]
    #[test]
    fn captura_real_vira_jpeg() {
        let j = capture(Target::Screen).unwrap();
        assert_eq!(&j[..2], &[0xFF, 0xD8]);
        assert!(j.len() > 1000);
    }
}
