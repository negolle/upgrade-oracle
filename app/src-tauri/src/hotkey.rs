//! The "analyse this item" hotkey.
//!
//! With the mouse over an item in the game, the player presses the hotkey (Alt+D by default,
//! pressed with the left hand alone while the right one stays on the mouse).
//! We send the game's own advanced copy shortcut (Ctrl+Alt+C) once, read the item text from
//! the clipboard and put back the previous text. One key press, one copy: no reading of
//! the game's memory and no other automation, the same approach trade tools use.

use anyhow::{Result, anyhow};
use std::time::Duration;

/// Title of the game window. Only send the copy shortcut there.
const GAME_TITLE: &str = "Path of Exile";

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
            return title.contains(GAME_TITLE);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = GAME_TITLE;
        true
    }
}

/// Sends Ctrl+Alt+C to the focused window and returns the copied text.
/// The previous clipboard text is restored afterwards.
pub fn copy_item() -> Result<String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    if !game_focused() {
        return Err(anyhow!("a janela do jogo perdeu o foco antes da cópia"));
    }
    let mut clip = arboard::Clipboard::new().map_err(|e| anyhow!("área de transferência indisponível: {e}"))?;
    let previous = match clip.get_text() {
        Ok(text) => Some(text),
        Err(arboard::Error::ContentNotAvailable) => None,
        Err(e) => return Err(anyhow!("não foi possível ler a área de transferência: {e}")),
    };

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
    let sequence = clipboard_sequence();
    let sent = send(&mut enigo);
    drop(enigo);

    // Even a partially sent shortcut can copy an item a few frames later.
    let mut text = None;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(25));
        let current_sequence = clipboard_sequence();
        if let Ok(t) = clip.get_text() {
            let fresh = match (sequence, current_sequence) {
                (Some(before), Some(after)) => before != after,
                _ => previous.as_deref() != Some(t.as_str()),
            };
            if fresh && !t.trim().is_empty() {
                text = Some(t);
                break;
            }
        }
    }
    if let Some(previous) = previous {
        let changed = match (sequence, clipboard_sequence()) {
            (Some(before), Some(after)) => before != after,
            _ => clip.get_text().ok().as_deref() != Some(previous.as_str()),
        };
        if changed {
            clip.set_text(previous).map_err(|e| anyhow!("não foi possível restaurar a área de transferência: {e}"))?;
        }
    }
    sent.map_err(|e| anyhow!("falha ao enviar Ctrl+Alt+C: {e}"))?;
    text.ok_or_else(|| anyhow!("nada foi copiado: deixe o mouse em cima de um item no jogo"))
}

fn clipboard_sequence() -> Option<u32> {
    #[cfg(windows)]
    {
        // A zero sequence means Windows could not read it.
        let sequence = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        (sequence != 0).then_some(sequence)
    }
    #[cfg(not(windows))]
    None
}

/// Item texts begin with the item class and rarity lines in every language we read.
pub fn looks_like_item(text: &str) -> bool {
    crate::i18n::detect(text).is_some()
}

/// Keys the left hand reaches while resting on WASD (the right hand stays on the mouse).
const LEFT_HAND: &[&str] = &[
    "`", "1", "2", "3", "4", "5", "6", "Q", "W", "E", "R", "T", "A", "S", "D", "F", "G", "Z", "X", "C", "V", "B",
    "TAB", "SPACE", "CAPSLOCK", "F1", "F2", "F3", "F4", "F5", "ESCAPE", "ESC",
];

fn parts(combo: &str) -> (Vec<String>, String) {
    let mut mods = Vec::new();
    let mut key = String::new();
    for p in combo.split('+').map(|p| p.trim().to_ascii_uppercase()).filter(|p| !p.is_empty()) {
        match p.as_str() {
            "CTRL" | "CONTROL" | "COMMANDORCONTROL" | "CMDORCTRL" => mods.push("CTRL".to_string()),
            "ALT" | "OPTION" => mods.push("ALT".to_string()),
            "SHIFT" => mods.push("SHIFT".to_string()),
            "SUPER" | "META" | "CMD" | "COMMAND" | "WIN" => mods.push("SUPER".to_string()),
            _ => key = p.strip_prefix("KEY").map(String::from).unwrap_or(p),
        }
    }
    mods.sort();
    mods.dedup();
    (mods, key)
}

/// Ctrl+Alt+C or Ctrl+C: the hotkey would swallow the copy it sends to the game.
pub fn is_game_copy(combo: &str) -> bool {
    let (mods, key) = parts(combo);
    key == "C" && mods.contains(&"CTRL".to_string()) && !mods.contains(&"SHIFT".to_string())
}

/// What may go wrong with a hotkey, in the words shown next to the setting.
pub fn warnings(combo: &str) -> Vec<String> {
    let (mods, key) = parts(combo);
    let mut out = Vec::new();
    if key.is_empty() {
        out.push("falta a tecla principal (ex.: Alt+D)".into());
        return out;
    }
    if is_game_copy(combo) {
        out.push("é a cópia do próprio jogo: o atalho não funcionaria".into());
    }
    if mods.is_empty() {
        out.push("sem Ctrl ou Alt o jogo perde essa tecla enquanto o app estiver aberto".into());
    }
    if mods.contains(&"SUPER".to_string()) {
        out.push("a tecla Windows costuma abrir menus do sistema".into());
    }
    if !LEFT_HAND.contains(&key.as_str()) {
        out.push(format!("{key} fica do lado direito do teclado: precisa das duas mãos (a direita está no mouse)"));
    }
    if key == "D" && mods == ["CTRL"] {
        out.push("Ctrl+D é o atalho de preço do Exiled Exchange 2; se ele estiver aberto, um dos dois não recebe".into());
    }
    if key == "F4" && mods.contains(&"ALT".to_string()) {
        out.push("Alt+F4 fecha o jogo".into());
    }
    if key == "TAB" && mods.contains(&"ALT".to_string()) {
        out.push("Alt+Tab troca de janela".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_one_handed_and_clean() {
        assert!(warnings(crate::oracle::DEFAULT_HOTKEY).is_empty());
        assert!(warnings("Ctrl+Shift+S").is_empty());
    }

    #[test]
    fn flags_two_handed_and_clashing_keys() {
        assert_eq!(warnings("Alt+P").len(), 1);
        assert!(warnings("Alt+P")[0].contains("duas mãos"));
        assert!(warnings("Ctrl+D").iter().any(|w| w.contains("Exiled Exchange")));
        assert!(warnings("D").iter().any(|w| w.contains("perde essa tecla")));
        assert!(is_game_copy("Ctrl+Alt+C"));
        assert!(is_game_copy("control+c"));
        assert!(!is_game_copy("Alt+C"));
        assert!(warnings("Alt+F4").iter().any(|w| w.contains("fecha o jogo")));
        assert_eq!(warnings("Alt+")[0], "falta a tecla principal (ex.: Alt+D)");
    }

    #[test]
    fn migrates_the_old_default() {
        let o = crate::oracle::OracleOptions { hotkey: "Alt+P".into(), ..Default::default() }.migrate();
        assert_eq!(o.hotkey, "Alt+D");
        let o = crate::oracle::OracleOptions { hotkey: "Ctrl+Q".into(), ..Default::default() }.migrate();
        assert_eq!(o.hotkey, "Ctrl+Q");
    }
}
