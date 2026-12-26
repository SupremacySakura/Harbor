use gpui_kit::{Keystroke, Modifiers};

/// Encode a GPUI [`Keystroke`] into raw VT/xterm bytes suitable for writing to a remote PTY.
///
/// Returns `None` when the keystroke should not be sent to the shell (for example,
/// platform/Command shortcuts or unrecognized non-printable keys).
pub fn encode_keystroke(keystroke: &Keystroke) -> Option<Vec<u8>> {
    let modifiers = keystroke.modifiers;

    // Leave Command/Super/Win shortcuts for the host window / view actions.
    if modifiers.platform {
        return None;
    }

    let key = keystroke.key.as_str();
    let lower = key.to_ascii_lowercase();

    match lower.as_str() {
        "enter" | "return" => return Some(prefix_alt(b"\r", modifiers.alt)),
        "backspace" => return Some(prefix_alt(&[0x7f], modifiers.alt)),
        "tab" => {
            if modifiers.shift {
                return Some(b"\x1b[Z".to_vec());
            }
            return Some(prefix_alt(b"\t", modifiers.alt));
        }
        "escape" | "esc" => return Some(b"\x1b".to_vec()),
        "up" => return Some(encode_csi_final(b'A', modifiers)),
        "down" => return Some(encode_csi_final(b'B', modifiers)),
        "right" => return Some(encode_csi_final(b'C', modifiers)),
        "left" => return Some(encode_csi_final(b'D', modifiers)),
        "home" => return Some(encode_csi_final(b'H', modifiers)),
        "end" => return Some(encode_csi_final(b'F', modifiers)),
        "insert" => return Some(encode_csi_tilde(2, modifiers)),
        "delete" => return Some(encode_csi_tilde(3, modifiers)),
        "pageup" => return Some(encode_csi_tilde(5, modifiers)),
        "pagedown" => return Some(encode_csi_tilde(6, modifiers)),
        "f1" => return Some(encode_ss3_or_csi(b'P', modifiers)),
        "f2" => return Some(encode_ss3_or_csi(b'Q', modifiers)),
        "f3" => return Some(encode_ss3_or_csi(b'R', modifiers)),
        "f4" => return Some(encode_ss3_or_csi(b'S', modifiers)),
        "f5" => return Some(encode_csi_tilde(15, modifiers)),
        "f6" => return Some(encode_csi_tilde(17, modifiers)),
        "f7" => return Some(encode_csi_tilde(18, modifiers)),
        "f8" => return Some(encode_csi_tilde(19, modifiers)),
        "f9" => return Some(encode_csi_tilde(20, modifiers)),
        "f10" => return Some(encode_csi_tilde(21, modifiers)),
        "f11" => return Some(encode_csi_tilde(23, modifiers)),
        "f12" => return Some(encode_csi_tilde(24, modifiers)),
        _ => {}
    }

    if modifiers.control {
        let ctrl_byte = encode_control_byte(&lower)?;
        return Some(prefix_alt(&[ctrl_byte], modifiers.alt));
    }

    if modifiers.alt {
        let text = key_for_alt(key, modifiers.shift)?;
        return Some(prefix_alt(text.as_bytes(), true));
    }

    if let Some(key_char) = keystroke.key_char.as_deref()
        && !key_char.is_empty()
    {
        return Some(key_char.as_bytes().to_vec());
    }

    if lower == "space" {
        return Some(b" ".to_vec());
    }

    if key.chars().count() == 1 {
        let ch = key.chars().next()?;
        let out = if modifiers.shift && ch.is_ascii_alphabetic() {
            ch.to_ascii_uppercase().to_string()
        } else {
            ch.to_string()
        };
        return Some(out.into_bytes());
    }

    None
}

fn encode_control_byte(lower_key: &str) -> Option<u8> {
    if lower_key == "space" {
        return Some(0x00);
    }
    if lower_key.len() != 1 {
        return None;
    }
    let byte = lower_key.as_bytes()[0];
    match byte {
        b'a'..=b'z' => Some(byte - b'a' + 1),
        b'@' | b'2' | b' ' => Some(0x00),
        b'[' => Some(0x1b),
        b'\\' => Some(0x1c),
        b']' => Some(0x1d),
        b'^' | b'6' => Some(0x1e),
        b'_' | b'/' => Some(0x1f),
        b'?' => Some(0x7f),
        _ => None,
    }
}

fn key_for_alt(key: &str, shift: bool) -> Option<String> {
    if key.eq_ignore_ascii_case("space") {
        return Some(" ".to_owned());
    }
    if key.chars().count() == 1 {
        let ch = key.chars().next()?;
        if ch.is_ascii() {
            let out = if shift && ch.is_ascii_alphabetic() {
                ch.to_ascii_uppercase()
            } else {
                ch
            };
            return Some(out.to_string());
        }
    }
    None
}

fn prefix_alt(bytes: &[u8], alt: bool) -> Vec<u8> {
    if !alt {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len() + 1);
    out.push(0x1b);
    out.extend_from_slice(bytes);
    out
}

fn xterm_modifier(modifiers: Modifiers) -> u8 {
    1 + u8::from(modifiers.shift) + u8::from(modifiers.alt) * 2 + u8::from(modifiers.control) * 4
}

fn encode_csi_final(final_byte: u8, modifiers: Modifiers) -> Vec<u8> {
    let m = xterm_modifier(modifiers);
    if m == 1 {
        vec![0x1b, b'[', final_byte]
    } else {
        format!("\x1b[1;{m}{}", final_byte as char).into_bytes()
    }
}

fn encode_ss3_or_csi(final_byte: u8, modifiers: Modifiers) -> Vec<u8> {
    let m = xterm_modifier(modifiers);
    if m == 1 {
        vec![0x1b, b'O', final_byte]
    } else {
        format!("\x1b[1;{m}{}", final_byte as char).into_bytes()
    }
}

fn encode_csi_tilde(code: u8, modifiers: Modifiers) -> Vec<u8> {
    let m = xterm_modifier(modifiers);
    if m == 1 {
        format!("\x1b[{code}~").into_bytes()
    } else {
        format!("\x1b[{code};{m}~").into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Keystroke {
        Keystroke {
            key: name.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn encodes_navigation_and_control_keys() {
        assert_eq!(encode_keystroke(&key("enter")), Some(b"\r".to_vec()));
        assert_eq!(encode_keystroke(&key("backspace")), Some(vec![0x7f]));
        assert_eq!(encode_keystroke(&key("tab")), Some(b"\t".to_vec()));
        assert_eq!(
            encode_keystroke(&Keystroke::parse("shift-tab").unwrap()),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(encode_keystroke(&key("escape")), Some(vec![0x1b]));
        assert_eq!(encode_keystroke(&key("up")), Some(b"\x1b[A".to_vec()));
        assert_eq!(encode_keystroke(&key("down")), Some(b"\x1b[B".to_vec()));
        assert_eq!(encode_keystroke(&key("right")), Some(b"\x1b[C".to_vec()));
        assert_eq!(encode_keystroke(&key("left")), Some(b"\x1b[D".to_vec()));
        assert_eq!(encode_keystroke(&key("home")), Some(b"\x1b[H".to_vec()));
        assert_eq!(encode_keystroke(&key("end")), Some(b"\x1b[F".to_vec()));
        assert_eq!(encode_keystroke(&key("pageup")), Some(b"\x1b[5~".to_vec()));
        assert_eq!(
            encode_keystroke(&key("pagedown")),
            Some(b"\x1b[6~".to_vec())
        );
        assert_eq!(encode_keystroke(&key("delete")), Some(b"\x1b[3~".to_vec()));
        assert_eq!(encode_keystroke(&key("f1")), Some(b"\x1bOP".to_vec()));
        assert_eq!(encode_keystroke(&key("f12")), Some(b"\x1b[24~".to_vec()));
        assert_eq!(
            encode_keystroke(&Keystroke::parse("ctrl-up").unwrap()),
            Some(b"\x1b[1;5A".to_vec())
        );
    }

    #[test]
    fn encodes_ctrl_alt_and_ignores_platform_shortcuts() {
        assert_eq!(
            encode_keystroke(&Keystroke::parse("ctrl-c").unwrap()),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_keystroke(&Keystroke::parse("ctrl-a").unwrap()),
            Some(vec![0x01])
        );
        assert_eq!(
            encode_keystroke(&Keystroke::parse("ctrl-z").unwrap()),
            Some(vec![0x1a])
        );
        assert_eq!(
            encode_keystroke(&Keystroke::parse("alt-b").unwrap()),
            Some(b"\x1bb".to_vec())
        );
        assert_eq!(encode_keystroke(&Keystroke::parse("cmd-c").unwrap()), None);
        assert_eq!(encode_keystroke(&Keystroke::parse("cmd-v").unwrap()), None);
    }

    #[test]
    fn encodes_utf8_key_char() {
        let ks = Keystroke {
            key: "a".to_owned(),
            key_char: Some("你好".to_owned()),
            ..Default::default()
        };
        assert_eq!(encode_keystroke(&ks), Some("你好".as_bytes().to_vec()));
    }
}
