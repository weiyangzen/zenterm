//! xterm mouse reporting (X10/normal and SGR 1006 encodings) for applications that enable it
//! (vim, htop, less with `--mouse`), plus alternate-scroll arrow keys.

/// A reportable mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButtonCode {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    /// Motion with the button held (drag).
    Drag,
}

/// Modifier bits carried in the report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseMods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// Encode a report for cell `(row, col)` (0-based). `None` when the normal encoding cannot
/// represent the position (beyond column/row 222).
pub fn encode_mouse(
    button: MouseButtonCode,
    action: MouseAction,
    row: usize,
    col: usize,
    mods: MouseMods,
    sgr: bool,
) -> Option<Vec<u8>> {
    let mut code: u32 = match button {
        MouseButtonCode::Left => 0,
        MouseButtonCode::Middle => 1,
        MouseButtonCode::Right => 2,
        MouseButtonCode::WheelUp => 64,
        MouseButtonCode::WheelDown => 65,
    };
    if action == MouseAction::Drag {
        code += 32;
    }
    code += 4 * u32::from(mods.shift) + 8 * u32::from(mods.alt) + 16 * u32::from(mods.ctrl);
    let (x, y) = (col + 1, row + 1);
    if sgr {
        let end = if action == MouseAction::Release { 'm' } else { 'M' };
        return Some(format!("\x1b[<{code};{x};{y}{end}").into_bytes());
    }
    if action == MouseAction::Release {
        code = (code & !0b11) | 3;
    }
    if x > 222 || y > 222 {
        return None;
    }
    Some(vec![
        0x1b,
        b'[',
        b'M',
        (32 + code) as u8,
        (32 + x) as u8,
        (32 + y) as u8,
    ])
}

/// Alternate-scroll: wheel in the alternate screen becomes cursor keys.
pub fn alternate_scroll(lines: i32, app_cursor: bool) -> Vec<u8> {
    let key: &[u8] = match (lines > 0, app_cursor) {
        (true, true) => b"\x1bOA",
        (true, false) => b"\x1b[A",
        (false, true) => b"\x1bOB",
        (false, false) => b"\x1b[B",
    };
    key.repeat(lines.unsigned_abs() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_and_normal_encodings() {
        let m = MouseMods::default();
        assert_eq!(
            encode_mouse(MouseButtonCode::Left, MouseAction::Press, 0, 0, m, true),
            Some(b"\x1b[<0;1;1M".to_vec())
        );
        assert_eq!(
            encode_mouse(MouseButtonCode::Left, MouseAction::Release, 4, 9, m, true),
            Some(b"\x1b[<0;10;5m".to_vec())
        );
        let ctrl = MouseMods { ctrl: true, ..m };
        assert_eq!(
            encode_mouse(MouseButtonCode::WheelUp, MouseAction::Press, 1, 1, ctrl, true),
            Some(b"\x1b[<80;2;2M".to_vec())
        );
        assert_eq!(
            encode_mouse(MouseButtonCode::Left, MouseAction::Drag, 0, 0, m, true),
            Some(b"\x1b[<32;1;1M".to_vec())
        );
        assert_eq!(
            encode_mouse(MouseButtonCode::Right, MouseAction::Press, 0, 0, m, false),
            Some(vec![0x1b, b'[', b'M', 34, 33, 33])
        );
        assert_eq!(
            encode_mouse(MouseButtonCode::Left, MouseAction::Release, 0, 0, m, false),
            Some(vec![0x1b, b'[', b'M', 35, 33, 33])
        );
        assert_eq!(
            encode_mouse(MouseButtonCode::Left, MouseAction::Press, 0, 300, m, false),
            None
        );
    }

    #[test]
    fn alternate_scroll_keys() {
        assert_eq!(alternate_scroll(2, false), b"\x1b[A\x1b[A");
        assert_eq!(alternate_scroll(-1, true), b"\x1bOB");
    }
}
