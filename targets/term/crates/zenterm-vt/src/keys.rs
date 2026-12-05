//! xterm keyboard encoding (legacy mode with `modifyOtherKeys`-free modifier parameters).

/// xterm modifier parameter: `1 + shift + 2·alt + 4·ctrl`.
fn modifier_param(ctrl: bool, alt: bool, shift: bool) -> u8 {
    1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl)
}

/// Encode a key press as the bytes an xterm-compatible terminal sends.
///
/// `key` is a single character (`"a"`, `"é"`, `"["`) or a key name (case-insensitive):
/// `enter`/`return`, `tab`, `backspace`, `escape`/`esc`, `space`, `up`/`down`/`left`/`right`,
/// `home`, `end`, `insert`, `delete`, `pageup`, `pagedown`, `f1`–`f20`.
/// Ctrl maps letters and `@[\]^_?` (and the digit aliases `2`–`8`) to C0; Alt prefixes ESC;
/// cursor keys honour application-cursor mode (DECCKM) when unmodified and use
/// `CSI 1 ; <mod> X` when modified. Returns `None` for keys with no byte encoding.
pub fn encode_key(key: &str, ctrl: bool, alt: bool, shift: bool, app_cursor: bool) -> Option<Vec<u8>> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        return Some(encode_char(c, ctrl, alt, shift));
    }
    let name = key.to_ascii_lowercase();
    let modified = ctrl || alt || shift;
    let m = modifier_param(ctrl, alt, shift);
    let with_alt = |bytes: &[u8]| -> Vec<u8> {
        let mut v = Vec::with_capacity(bytes.len() + 1);
        if alt {
            v.push(0x1b);
        }
        v.extend_from_slice(bytes);
        v
    };
    let cursor = |letter: u8| -> Vec<u8> {
        if modified {
            format!("\x1b[1;{m}{}", letter as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };
    let tilde = |code: u8| -> Vec<u8> {
        if modified {
            format!("\x1b[{code};{m}~")
        } else {
            format!("\x1b[{code}~")
        }
        .into_bytes()
    };
    let ss3_function = |letter: u8| -> Vec<u8> {
        if modified {
            format!("\x1b[1;{m}{}", letter as char).into_bytes()
        } else {
            vec![0x1b, b'O', letter]
        }
    };
    let bytes = match name.as_str() {
        "enter" | "return" => with_alt(b"\r"),
        "tab" if shift => b"\x1b[Z".to_vec(),
        "tab" => with_alt(b"\t"),
        "backspace" => with_alt(if ctrl { b"\x08" } else { b"\x7f" }),
        "escape" | "esc" => with_alt(b"\x1b"),
        "space" => return Some(encode_char(' ', ctrl, alt, shift)),
        "up" => cursor(b'A'),
        "down" => cursor(b'B'),
        "right" => cursor(b'C'),
        "left" => cursor(b'D'),
        "home" => cursor(b'H'),
        "end" => cursor(b'F'),
        "insert" => tilde(2),
        "delete" => tilde(3),
        "pageup" => tilde(5),
        "pagedown" => tilde(6),
        "f1" => ss3_function(b'P'),
        "f2" => ss3_function(b'Q'),
        "f3" => ss3_function(b'R'),
        "f4" => ss3_function(b'S'),
        "f5" => tilde(15),
        "f6" => tilde(17),
        "f7" => tilde(18),
        "f8" => tilde(19),
        "f9" => tilde(20),
        "f10" => tilde(21),
        "f11" => tilde(23),
        "f12" => tilde(24),
        "f13" => tilde(25),
        "f14" => tilde(26),
        "f15" => tilde(28),
        "f16" => tilde(29),
        "f17" => tilde(31),
        "f18" => tilde(32),
        "f19" => tilde(33),
        "f20" => tilde(34),
        _ => return None,
    };
    Some(bytes)
}

/// Encode a printable character with modifiers.
fn encode_char(c: char, ctrl: bool, alt: bool, shift: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(5);
    if alt {
        out.push(0x1b);
    }
    if ctrl && let Some(byte) = ctrl_byte(c) {
        out.push(byte);
        return out;
    }
    let c = if shift && c.is_lowercase() {
        c.to_uppercase().next().unwrap_or(c)
    } else {
        c
    };
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    out
}

/// The C0 byte Ctrl+`c` produces, if any.
fn ctrl_byte(c: char) -> Option<u8> {
    let b = u8::try_from(c).ok()?;
    Some(match b.to_ascii_lowercase() {
        b'a'..=b'z' => b.to_ascii_lowercase() - b'a' + 1,
        b'@' | b' ' | b'2' => 0x00,
        b'[' | b'3' => 0x1b,
        b'\\' | b'4' => 0x1c,
        b']' | b'5' => 0x1d,
        b'^' | b'6' | b'~' => 0x1e,
        b'_' | b'7' | b'/' | b'-' => 0x1f,
        b'?' | b'8' => 0x7f,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(key: &str, ctrl: bool, alt: bool, shift: bool, app: bool) -> Vec<u8> {
        encode_key(key, ctrl, alt, shift, app).expect("encodable")
    }

    #[test]
    fn printable_and_ctrl() {
        assert_eq!(k("a", false, false, false, false), b"a");
        assert_eq!(k("a", false, false, true, false), b"A");
        assert_eq!(k("a", true, false, false, false), [0x01]);
        assert_eq!(k("C", true, false, true, false), [0x03]);
        assert_eq!(k("z", true, false, false, false), [0x1a]);
        assert_eq!(k("[", true, false, false, false), [0x1b]);
        assert_eq!(k("space", true, false, false, false), [0x00]);
        assert_eq!(k("space", false, false, false, false), b" ");
        assert_eq!(k("é", false, false, false, false), "é".as_bytes());
        assert_eq!(
            k("é", true, false, false, false),
            "é".as_bytes(),
            "no C0 for non-ASCII"
        );
    }

    #[test]
    fn alt_prefixes_escape() {
        assert_eq!(k("x", false, true, false, false), b"\x1bx");
        assert_eq!(k("a", true, true, false, false), b"\x1b\x01");
        assert_eq!(k("backspace", false, true, false, false), b"\x1b\x7f");
        assert_eq!(k("enter", false, true, false, false), b"\x1b\r");
    }

    #[test]
    fn named_keys() {
        assert_eq!(k("enter", false, false, false, false), b"\r");
        assert_eq!(k("Return", false, false, false, false), b"\r");
        assert_eq!(k("tab", false, false, false, false), b"\t");
        assert_eq!(k("tab", false, false, true, false), b"\x1b[Z");
        assert_eq!(k("backspace", false, false, false, false), b"\x7f");
        assert_eq!(k("backspace", true, false, false, false), b"\x08");
        assert_eq!(k("escape", false, false, false, false), b"\x1b");
        assert_eq!(encode_key("capslock", false, false, false, false), None);
    }

    #[test]
    fn cursor_keys_and_modes() {
        assert_eq!(k("up", false, false, false, false), b"\x1b[A");
        assert_eq!(k("up", false, false, false, true), b"\x1bOA");
        assert_eq!(k("left", true, false, false, true), b"\x1b[1;5D");
        assert_eq!(k("right", false, true, true, false), b"\x1b[1;4C");
        assert_eq!(k("home", false, false, false, true), b"\x1bOH");
        assert_eq!(k("end", false, false, false, false), b"\x1b[F");
    }

    #[test]
    fn editing_and_function_keys() {
        assert_eq!(k("delete", false, false, false, false), b"\x1b[3~");
        assert_eq!(k("pageup", false, false, true, false), b"\x1b[5;2~");
        assert_eq!(k("f1", false, false, false, false), b"\x1bOP");
        assert_eq!(k("f1", true, false, false, false), b"\x1b[1;5P");
        assert_eq!(k("f5", false, false, false, false), b"\x1b[15~");
        assert_eq!(k("F12", false, true, false, false), b"\x1b[24;3~");
        assert_eq!(k("f20", false, false, false, false), b"\x1b[34~");
    }
}
