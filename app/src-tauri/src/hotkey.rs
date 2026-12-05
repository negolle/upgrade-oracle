//! The "analyse this item" hotkey.
//!
//! With the mouse over an item in the game, the player presses the hotkey (Alt+P by default).
//! We send the game's own advanced copy shortcut (Ctrl+Alt+C) once, read the item text from
//! the clipboard and put back whatever was there before. One key press, one copy: no reading of
//! the game's memory and no other automation, the same approach trade tools use.

use anyhow::{Result, anyhow};
use std::time::Duration;

/// Title of the game window. Only send the copy shortcut there.
const GAME_TITLES: &[&str] = &["Path of Exile 2", "Path of Exile"];

/// True when the focused window is the game (always true on systems where we can't tell).
pub fn game_focused() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return false;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n <= 0 {
                return false;
            }
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            return GAME_TITLES.iter().any(|t| title.trim() == *t);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = GAME_TITLES;
        true
    }
}

/// Sends Ctrl+Alt+C to the focused window and returns the copied text.
/// The previous clipboard text is restored afterwards.
pub fn copy_item() -> Result<String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let mut clip = arboard::Clipboard::new().map_err(|e| anyhow!("área de transferência indisponível: {e}"))?;
    let previous = clip.get_text().ok();
    // Clear it so we can tell a fresh copy from old text.
    let _ = clip.set_text(String::new());

    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| anyhow!("não foi possível enviar teclas: {e}"))?;
    #[cfg(windows)]
    let c = Key::C;
    #[cfg(not(windows))]
    let c = Key::Unicode('c');
    // The player is usually still holding Alt from the hotkey; pressing it again is harmless.
    let send = |enigo: &mut Enigo| -> Result<()> {
        enigo.key(Key::Control, Direction::Press)?;
        enigo.key(Key::Alt, Direction::Press)?;
        enigo.key(c, Direction::Click)?;
        enigo.key(Key::Alt, Direction::Release)?;
        enigo.key(Key::Control, Direction::Release)?;
        Ok(())
    };
    send(&mut enigo).map_err(|e| anyhow!("falha ao enviar Ctrl+Alt+C: {e}"))?;

    // The game fills the clipboard within a few frames.
    let mut text = String::new();
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(25));
        if let Ok(t) = clip.get_text() {
            if !t.trim().is_empty() {
                text = t;
                break;
            }
        }
    }
    match previous {
        Some(p) if !p.is_empty() => {
            let _ = clip.set_text(p);
        }
        _ => {}
    }
    if text.trim().is_empty() {
        return Err(anyhow!("nada foi copiado: deixe o mouse em cima de um item no jogo"));
    }
    Ok(text)
}

/// Item texts begin with the item class and rarity lines in every language we read.
pub fn looks_like_item(text: &str) -> bool {
    crate::i18n::detect(text).is_some()
}
