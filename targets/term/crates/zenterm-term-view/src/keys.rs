//! Keystroke routing: which key presses the terminal encodes itself (xterm bytes via
//! `encode_key`) and which are left to the platform text input (IME, dead keys, plain
//! characters) or to app shortcuts (`Cmd+…`).
use gpui::Keystroke;
use zenterm_vt::encode_key;

/// Named keys the terminal always encodes.
const NAMED: &[&str] = &[
    "enter",
    "tab",
    "backspace",
    "escape",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
    "insert",
    "delete",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "f13",
    "f14",
    "f15",
    "f16",
    "f17",
    "f18",
    "f19",
    "f20",
];

/// Encode `k` for the PTY, or `None` to let it continue to bindings / text input.
///
/// * `Cmd+…` is never consumed (app shortcuts: copy, paste, find, tabs).
/// * Named keys (Enter, arrows, F-keys, …) and `Ctrl+…` are encoded.
/// * `Alt+char` is encoded as Meta only when `option_as_meta`; otherwise macOS composes the
///   character and the text input delivers it.
/// * Plain characters return `None`: they arrive through the input handler so IMEs work.
pub fn encode_keystroke(k: &Keystroke, app_cursor: bool, option_as_meta: bool) -> Option<Vec<u8>> {
    let m = &k.modifiers;
    if m.platform {
        return None;
    }
    let key = k.key.as_str();
    if NAMED.contains(&key) {
        return encode_key(key, m.control, m.alt, m.shift, app_cursor);
    }
    if key == "space" {
        return (m.control || (m.alt && option_as_meta))
            .then(|| encode_key("space", m.control, m.alt, false, false))
            .flatten();
    }
    if m.control || (m.alt && option_as_meta) {
        return encode_key(key, m.control, m.alt && option_as_meta, m.shift, app_cursor);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ks(s: &str) -> Keystroke {
        Keystroke::parse(s).expect("keystroke")
    }

    #[test]
    fn routes_keys() {
        assert_eq!(encode_keystroke(&ks("enter"), false, false), Some(b"\r".to_vec()));
        assert_eq!(encode_keystroke(&ks("up"), true, false), Some(b"\x1bOA".to_vec()));
        assert_eq!(encode_keystroke(&ks("ctrl-c"), false, false), Some(vec![0x03]));
        assert_eq!(
            encode_keystroke(&ks("shift-tab"), false, false),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(encode_keystroke(&ks("ctrl-space"), false, false), Some(vec![0]));
        assert_eq!(
            encode_keystroke(&ks("a"), false, false),
            None,
            "plain text goes through IME"
        );
        assert_eq!(encode_keystroke(&ks("space"), false, false), None);
        assert_eq!(encode_keystroke(&ks("cmd-c"), false, false), None, "app shortcut");
        assert_eq!(
            encode_keystroke(&ks("alt-b"), false, false),
            None,
            "option composes"
        );
        assert_eq!(
            encode_keystroke(&ks("alt-b"), false, true),
            Some(b"\x1bb".to_vec())
        );
    }
}
