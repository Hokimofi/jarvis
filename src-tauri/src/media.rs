//! Teclas de mídia (as mesmas do teclado) e reconhecimento dos pedidos.

use crate::audio::resolve::fold;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Media {
    PlayPause,
    Next,
    Previous,
}

/// Só frases curtas e exatas, para não confundir com conversa ("qual o próximo passo?").
pub fn parse(text: &str) -> Option<Media> {
    let t = fold(text);
    let t = t.strip_prefix("ei jarvis ").or_else(|| t.strip_prefix("jarvis ")).unwrap_or(&t);
    let t = t.strip_suffix(" por favor").unwrap_or(t);
    match t {
        "pausa" | "pausa a musica" | "pausa o video" | "continua a musica" | "da play" | "play" | "despausa" | "para a musica" => {
            Some(Media::PlayPause)
        }
        "proxima musica" | "pula a musica" | "passa a musica" | "proxima faixa" => Some(Media::Next),
        "musica anterior" | "volta a musica" | "faixa anterior" => Some(Media::Previous),
        _ => None,
    }
}

#[cfg(windows)]
pub fn send(m: Media) -> Result<&'static str, String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY,
        VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    };
    let (vk, said) = match m {
        Media::PlayPause => (VK_MEDIA_PLAY_PAUSE, "Pronto."),
        Media::Next => (VK_MEDIA_NEXT_TRACK, "Próxima."),
        Media::Previous => (VK_MEDIA_PREV_TRACK, "Voltei."),
    };
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    };
    let keys = [key(vk, KEYBD_EVENT_FLAGS(0)), key(vk, KEYEVENTF_KEYUP)];
    if unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) } == 2 {
        Ok(said)
    } else {
        Err("O Windows não aceitou a tecla de mídia.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_pedidos_claros() {
        assert_eq!(parse("Jarvis, pausa a música, por favor."), Some(Media::PlayPause));
        assert_eq!(parse("próxima música"), Some(Media::Next));
        assert_eq!(parse("música anterior"), Some(Media::Previous));
        assert_eq!(parse("qual o próximo passo?"), None);
        assert_eq!(parse("pausa para o café amanhã"), None);
    }
}
