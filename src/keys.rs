use enigo::Key;

use crate::{Error, Result};

/// Parses a human-friendly key name (e.g. `"enter"`, `"ctrl"`, `"f5"`, `"a"`)
/// into an [`enigo::Key`].
pub fn parse_key(name: &str) -> Result<Key> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidKey("key name cannot be empty".into()));
    }

    // Single character shortcuts (preserve original case for Unicode letters/symbols).
    let mut chars = trimmed.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        return Ok(match ch {
            '\n' | '\r' => Key::Return,
            '\t' => Key::Tab,
            ' ' => Key::Space,
            _ => Key::Unicode(ch),
        });
    }

    let normalized = trimmed.to_ascii_lowercase().replace(['-', ' '], "_");
    let key = match normalized.as_str() {
        "enter" | "return" => Key::Return,
        "tab" => Key::Tab,
        "space" | "spacebar" => Key::Space,
        "backspace" | "bksp" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "esc" | "escape" => Key::Escape,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "page_up" | "pgup" => Key::PageUp,
        "pagedown" | "page_down" | "pgdn" => Key::PageDown,
        "up" | "up_arrow" | "uparrow" => Key::UpArrow,
        "down" | "down_arrow" | "downarrow" => Key::DownArrow,
        "left" | "left_arrow" | "leftarrow" => Key::LeftArrow,
        "right" | "right_arrow" | "rightarrow" => Key::RightArrow,
        "capslock" | "caps_lock" => Key::CapsLock,

        // Modifiers
        "ctrl" | "control" => Key::Control,
        "lctrl" | "lcontrol" | "left_ctrl" | "left_control" => Key::LControl,
        "rctrl" | "rcontrol" | "right_ctrl" | "right_control" => Key::RControl,
        "shift" => Key::Shift,
        "lshift" | "left_shift" => Key::LShift,
        "rshift" | "right_shift" => Key::RShift,
        "alt" | "option" | "lalt" | "left_alt" => Key::Alt,
        "meta" | "win" | "windows" | "cmd" | "command" | "super" => Key::Meta,

        // Function keys
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "f13" => Key::F13,
        "f14" => Key::F14,
        "f15" => Key::F15,
        "f16" => Key::F16,
        "f17" => Key::F17,
        "f18" => Key::F18,
        "f19" => Key::F19,
        "f20" => Key::F20,

        // Media keys
        "volume_up" | "volumeup" => Key::VolumeUp,
        "volume_down" | "volumedown" => Key::VolumeDown,
        "volume_mute" | "volumemute" | "mute" => Key::VolumeMute,
        "media_play_pause" | "play_pause" | "playpause" => Key::MediaPlayPause,
        "media_next" | "media_next_track" | "next_track" => Key::MediaNextTrack,
        "media_prev" | "media_prev_track" | "prev_track" => Key::MediaPrevTrack,

        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "insert" | "ins" => Key::Insert,
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "pause" => Key::Pause,
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "print" | "printscr" | "print_screen" | "prtsc" => Key::PrintScr,
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "numlock" | "num_lock" => Key::Numlock,

        _ => return Err(Error::InvalidKey(format!("unknown key '{name}'"))),
    };

    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_keys_and_aliases() {
        assert_eq!(parse_key("enter").unwrap(), Key::Return);
        assert_eq!(parse_key("RETURN").unwrap(), Key::Return);
        assert_eq!(parse_key("ctrl").unwrap(), Key::Control);
        assert_eq!(parse_key("cmd").unwrap(), Key::Meta);
        assert_eq!(parse_key("Page-Up").unwrap(), Key::PageUp);
        assert_eq!(parse_key("f12").unwrap(), Key::F12);
        assert_eq!(parse_key("a").unwrap(), Key::Unicode('a'));
        assert_eq!(parse_key("A").unwrap(), Key::Unicode('A'));
        assert!(parse_key("").is_err());
        assert!(parse_key("definitely_not_a_key").is_err());
    }
}
