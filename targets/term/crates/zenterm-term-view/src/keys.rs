//! Keystroke routing: which key presses the terminal encodes itself (xterm bytes via
//! `encode_key`), which are pane actions (prompt jumps, scrollback, font zoom, Linux
//! clipboard chords), and which are left to the platform text input (IME, dead keys, plain
//! characters) or to app shortcuts (unbound `Cmd+…`).
//!
//! The classic macOS editing chords follow iTerm2's "Natural Text Editing" preset and
//! WaveTerm's `term-model.ts` (`blueprints/V12_FIXES_SPEC.md` §2, pane table).
use gpui::Keystroke;
use zenterm_vt::{PromptMark, encode_key};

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

/// Terminal modes that change how keys are encoded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModes {
    /// Application cursor keys (DECCKM).
    pub app_cursor: bool,
    /// Option is Meta (ESC prefix) instead of composing characters.
    pub option_as_meta: bool,
    /// The application enabled kitty keyboard disambiguation (`CSI > 1 u`).
    pub kitty_disambiguate: bool,
}

/// Scrollback target of `⇧Home`/`⇧End`/`⌘Home`/`⌘End`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollTo {
    /// Oldest scrollback line.
    Top,
    /// Live screen.
    Bottom,
}

/// Direction of a `⌘↑`/`⌘↓` prompt jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptDir {
    /// Towards older output.
    Prev,
    /// Towards newer output.
    Next,
}

/// Font zoom step of `⌘=`/`⌘-`/`⌘0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    /// One point larger.
    In,
    /// One point smaller.
    Out,
    /// Back to the theme size.
    Reset,
}

/// What a key press does in the pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneKey {
    /// Write these bytes to the PTY.
    Bytes(Vec<u8>),
    /// Scroll the viewport (no bytes).
    Scroll(ScrollTo),
    /// Scroll to the previous / next prompt mark (no bytes).
    Prompt(PromptDir),
    /// Change the pane font size.
    Zoom(Zoom),
    /// Copy the selection (Linux/Windows `Ctrl+Shift+C`).
    Copy,
    /// Paste the clipboard (Linux/Windows `Ctrl+V`, `Ctrl+Shift+V`, `Shift+Insert`).
    Paste,
}

/// Classify `k` for the pane, or `None` to let it continue to bindings / text input.
///
/// See [`classify`]; the non-macOS `Ctrl` / `Ctrl+Shift` / `Shift+Insert` pane chords apply on
/// Linux and Windows.
pub fn pane_key(k: &Keystroke, modes: KeyModes) -> Option<PaneKey> {
    classify(k, modes, !cfg!(target_os = "macos"))
}

/// [`pane_key`] with the platform made explicit (`non_macos` enables `Ctrl+V`, `Ctrl+Shift+C/V`,
/// `Shift+Insert`, `Ctrl+Shift+Up/Down`, and `Ctrl+=`/`Ctrl++`/`Ctrl+-`/`Ctrl+0` while leaving
/// other bare `Ctrl+<letter>` sequences such as `Ctrl+C`/`Ctrl+D` untouched for the PTY).
///
/// * `Cmd` chords: `⌘←/→` line start/end, `⌘⌫` kill to line start, `⌘⌦` kill to line end,
///   `⌘↑/↓` prompt jumps, `⌘Home/End` scrollback, `⌘=`/`⌘+`/`⌘-`/`⌘0` zoom. Every other
///   `Cmd` chord returns `None` (app shortcuts).
/// * `⌥←/→/⌫/⌦`: word motions and deletes, whether or not Option is Meta.
/// * `⇧↩`: LF (kitty `CSI 13;2u` under disambiguation); `⇧Home/End`: scrollback.
/// * Everything else: [`encode_keystroke`].
pub fn classify(k: &Keystroke, modes: KeyModes, non_macos: bool) -> Option<PaneKey> {
    let m = &k.modifiers;
    let key = k.key.as_str();
    let only_cmd = m.platform && !m.control && !m.alt && !m.shift && !m.function;
    let only_alt = m.alt && !m.platform && !m.control && !m.shift;
    let only_shift = m.shift && !m.platform && !m.control && !m.alt;
    let bytes = |b: &[u8]| Some(PaneKey::Bytes(b.to_vec()));
    if m.platform {
        if m.control || m.alt {
            return None;
        }
        // `⌘+` arrives as `cmd-+` (US layouts) or `cmd-shift-=`.
        if key == "+" || key == "=" {
            return Some(PaneKey::Zoom(Zoom::In));
        }
        if m.shift {
            return None;
        }
        return match key {
            "left" => bytes(b"\x01"),
            "right" => bytes(b"\x05"),
            "backspace" => bytes(b"\x15"),
            "delete" => bytes(b"\x0b"),
            "up" => Some(PaneKey::Prompt(PromptDir::Prev)),
            "down" => Some(PaneKey::Prompt(PromptDir::Next)),
            "home" => Some(PaneKey::Scroll(ScrollTo::Top)),
            "end" => Some(PaneKey::Scroll(ScrollTo::Bottom)),
            "-" if only_cmd => Some(PaneKey::Zoom(Zoom::Out)),
            "0" if only_cmd => Some(PaneKey::Zoom(Zoom::Reset)),
            _ => None,
        };
    }
    if only_alt {
        match key {
            "left" => return bytes(b"\x1bb"),
            "right" => return bytes(b"\x1bf"),
            "backspace" => return bytes(b"\x17"),
            "delete" => return bytes(b"\x1bd"),
            _ => {}
        }
    }
    if only_shift {
        match key {
            "enter" if modes.kitty_disambiguate => return bytes(b"\x1b[13;2u"),
            "enter" => return bytes(b"\n"),
            "home" => return Some(PaneKey::Scroll(ScrollTo::Top)),
            "end" => return Some(PaneKey::Scroll(ScrollTo::Bottom)),
            "insert" if non_macos => return Some(PaneKey::Paste),
            _ => {}
        }
    }
    if non_macos && m.control && !m.alt && !m.platform {
        if key == "+" || key == "=" {
            return Some(PaneKey::Zoom(Zoom::In));
        }
        if m.shift {
            if key.eq_ignore_ascii_case("c") {
                return Some(PaneKey::Copy);
            }
            if key.eq_ignore_ascii_case("v") {
                return Some(PaneKey::Paste);
            }
            if key == "up" {
                return Some(PaneKey::Prompt(PromptDir::Prev));
            }
            if key == "down" {
                return Some(PaneKey::Prompt(PromptDir::Next));
            }
        } else if key.eq_ignore_ascii_case("v") {
            return Some(PaneKey::Paste);
        } else if key == "-" {
            return Some(PaneKey::Zoom(Zoom::Out));
        } else if key == "0" {
            return Some(PaneKey::Zoom(Zoom::Reset));
        }
    }
    encode_keystroke(k, modes.app_cursor, modes.option_as_meta).map(PaneKey::Bytes)
}

/// Encode `k` for the PTY with plain xterm rules, or `None` to let it continue to bindings /
/// text input (the pane uses [`pane_key`], which layers the macOS chords on top).
///
/// * `Cmd+…` is never consumed here.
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

/// The display offset a prompt jump scrolls to, or `None` when there is no prompt that way.
///
/// `marks` are `(grid line, mark)` as [`zenterm_vt::Terminal::prompt_marks`] returns them
/// (scrollback lines negative, `0` = top of the screen); the viewport top is grid line
/// `-offset`. Prompt starts (OSC 133 `A`, OSC 16162 `ready`) are the targets; without any,
/// every mark is. The target prompt is placed at the top of the viewport (clamped to the
/// scrollback); `Next` past the last prompt returns to the live screen.
pub fn prompt_jump(
    marks: &[(i32, PromptMark)],
    offset: usize,
    history: usize,
    dir: PromptDir,
) -> Option<usize> {
    let starts = marks.iter().filter(|(_, m)| *m == PromptMark::PromptStart);
    let mut lines: Vec<i32> = if marks.iter().any(|(_, m)| *m == PromptMark::PromptStart) {
        starts.map(|(l, _)| *l).collect()
    } else {
        marks.iter().map(|(l, _)| *l).collect()
    };
    lines.sort_unstable();
    lines.dedup();
    let top = -(offset as i32);
    let to_offset = |line: i32| usize::try_from(-line).unwrap_or(0).min(history);
    match dir {
        PromptDir::Prev => lines.iter().rev().find(|l| **l < top).map(|l| to_offset(*l)),
        PromptDir::Next => match lines.iter().find(|l| **l > top) {
            Some(l) => Some(to_offset(*l)),
            None => (offset > 0).then_some(0),
        },
    }
    .filter(|target| *target != offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ks(s: &str) -> Keystroke {
        Keystroke::parse(s).expect("keystroke")
    }

    fn key(s: &str) -> Option<PaneKey> {
        classify(&ks(s), KeyModes::default(), false)
    }

    fn bytes(b: &[u8]) -> Option<PaneKey> {
        Some(PaneKey::Bytes(b.to_vec()))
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

    #[test]
    fn pane_key_keeps_the_xterm_routes() {
        assert_eq!(key("enter"), bytes(b"\r"));
        assert_eq!(key("ctrl-c"), bytes(&[0x03]));
        assert_eq!(key("left"), bytes(b"\x1b[D"));
        assert_eq!(key("ctrl-left"), bytes(b"\x1b[1;5D"));
        assert_eq!(key("alt-shift-right"), bytes(b"\x1b[1;4C"));
        assert_eq!(key("a"), None, "plain text goes through IME");
        assert_eq!(key("alt-b"), None, "option composes");
        assert_eq!(key("shift-pageup"), bytes(b"\x1b[5;2~"));
    }

    // ── One test per row of the V12_FIXES_SPEC §2 pane table ──────────────────────────────

    #[test]
    fn row_cmd_left_right_line_start_end() {
        assert_eq!(key("cmd-left"), bytes(&[0x01]));
        assert_eq!(key("cmd-right"), bytes(&[0x05]));
        // Same bytes whatever the cursor mode (primary and alternate screen alike).
        let app = KeyModes {
            app_cursor: true,
            ..KeyModes::default()
        };
        assert_eq!(classify(&ks("cmd-left"), app, false), bytes(&[0x01]));
    }

    #[test]
    fn row_alt_left_right_word_motion() {
        for meta in [false, true] {
            let modes = KeyModes {
                option_as_meta: meta,
                ..KeyModes::default()
            };
            assert_eq!(classify(&ks("alt-left"), modes, false), bytes(b"\x1bb"));
            assert_eq!(classify(&ks("alt-right"), modes, false), bytes(b"\x1bf"));
        }
    }

    #[test]
    fn row_cmd_backspace_kills_to_line_start() {
        assert_eq!(key("cmd-backspace"), bytes(&[0x15]));
    }

    #[test]
    fn row_alt_backspace_deletes_previous_word() {
        for meta in [false, true] {
            let modes = KeyModes {
                option_as_meta: meta,
                ..KeyModes::default()
            };
            assert_eq!(classify(&ks("alt-backspace"), modes, false), bytes(&[0x17]));
        }
    }

    #[test]
    fn row_cmd_delete_kills_to_line_end() {
        assert_eq!(key("cmd-delete"), bytes(&[0x0b]));
    }

    #[test]
    fn row_alt_delete_deletes_next_word() {
        for meta in [false, true] {
            let modes = KeyModes {
                option_as_meta: meta,
                ..KeyModes::default()
            };
            assert_eq!(classify(&ks("alt-delete"), modes, false), bytes(b"\x1bd"));
        }
    }

    #[test]
    fn row_shift_enter_inserts_newline() {
        assert_eq!(key("shift-enter"), bytes(b"\n"));
        let kitty = KeyModes {
            kitty_disambiguate: true,
            ..KeyModes::default()
        };
        assert_eq!(classify(&ks("shift-enter"), kitty, false), bytes(b"\x1b[13;2u"));
        assert_eq!(key("enter"), bytes(b"\r"), "plain Enter is still CR");
    }

    #[test]
    fn row_cmd_up_down_prompt_jumps() {
        assert_eq!(key("cmd-up"), Some(PaneKey::Prompt(PromptDir::Prev)));
        assert_eq!(key("cmd-down"), Some(PaneKey::Prompt(PromptDir::Next)));
    }

    #[test]
    fn row_scrollback_top_bottom_sends_no_bytes() {
        assert_eq!(key("shift-home"), Some(PaneKey::Scroll(ScrollTo::Top)));
        assert_eq!(key("shift-end"), Some(PaneKey::Scroll(ScrollTo::Bottom)));
        assert_eq!(key("cmd-home"), Some(PaneKey::Scroll(ScrollTo::Top)));
        assert_eq!(key("cmd-end"), Some(PaneKey::Scroll(ScrollTo::Bottom)));
    }

    #[test]
    fn row_font_zoom_chords() {
        assert_eq!(key("cmd-="), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(key("cmd-shift-="), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(key("cmd-+"), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(key("cmd-shift-+"), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(key("cmd--"), Some(PaneKey::Zoom(Zoom::Out)));
        assert_eq!(key("cmd-0"), Some(PaneKey::Zoom(Zoom::Reset)));
        assert_eq!(key("cmd-alt-0"), None, "not a zoom chord");
    }

    #[test]
    fn row_linux_ctrl_shift_copy_paste() {
        let m = KeyModes::default();
        assert_eq!(classify(&ks("ctrl-shift-c"), m, true), Some(PaneKey::Copy));
        assert_eq!(classify(&ks("ctrl-shift-v"), m, true), Some(PaneKey::Paste));
        assert_eq!(classify(&ks("ctrl-v"), m, true), Some(PaneKey::Paste));
        assert_eq!(classify(&ks("shift-insert"), m, true), Some(PaneKey::Paste));
        // macOS: Ctrl+Shift+C and Ctrl+V stay control bytes for the shell (`Cmd+V` pastes).
        assert_eq!(classify(&ks("ctrl-shift-c"), m, false), bytes(&[0x03]));
        assert_eq!(classify(&ks("ctrl-v"), m, false), bytes(&[0x16]));
        assert_eq!(
            classify(&ks("ctrl-c"), m, true),
            bytes(&[0x03]),
            "plain Ctrl+C is SIGINT"
        );
        assert_eq!(classify(&ks("ctrl-="), m, true), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(
            classify(&ks("ctrl-shift-="), m, true),
            Some(PaneKey::Zoom(Zoom::In))
        );
        assert_eq!(classify(&ks("ctrl-+"), m, true), Some(PaneKey::Zoom(Zoom::In)));
        assert_eq!(classify(&ks("ctrl--"), m, true), Some(PaneKey::Zoom(Zoom::Out)));
        assert_eq!(classify(&ks("ctrl-0"), m, true), Some(PaneKey::Zoom(Zoom::Reset)));
        assert_eq!(
            classify(&ks("ctrl-shift-up"), m, true),
            Some(PaneKey::Prompt(PromptDir::Prev))
        );
        assert_eq!(
            classify(&ks("ctrl-shift-down"), m, true),
            Some(PaneKey::Prompt(PromptDir::Next))
        );
        for (chord, expected) in [
            ("ctrl-c", 0x03u8),
            ("ctrl-d", 0x04),
            ("ctrl-w", 0x17),
            ("ctrl-k", 0x0b),
            ("ctrl-a", 0x01),
            ("ctrl-e", 0x05),
            ("ctrl-r", 0x12),
            ("ctrl-l", 0x0c),
            ("ctrl-z", 0x1a),
            ("ctrl-\\", 0x1c),
        ] {
            assert_eq!(
                classify(&ks(chord), m, true),
                bytes(&[expected]),
                "{chord} must keep reaching the PTY"
            );
        }
        assert_eq!(
            pane_key(&ks("ctrl-shift-c"), m) == Some(PaneKey::Copy),
            !cfg!(target_os = "macos")
        );
    }

    #[test]
    fn unbound_cmd_chords_stay_app_shortcuts() {
        for s in [
            "cmd-c",
            "cmd-v",
            "cmd-k",
            "cmd-a",
            "cmd-f",
            "cmd-t",
            "cmd-w",
            "cmd-q",
            "cmd-z",
            "cmd-1",
            "cmd-enter",
            "cmd-shift-left",
            "cmd-alt-left",
            "cmd-ctrl-left",
            "cmd-shift-up",
            "cmd-alt-up",
            "cmd-tab",
            "cmd-escape",
            "cmd-space",
        ] {
            assert_eq!(key(s), None, "{s} must not reach the PTY");
        }
    }

    // ── Prompt jump targets ──────────────────────────────────────────────────────────────

    #[test]
    fn prompt_jump_walks_prompt_starts() {
        use PromptMark::{OutputStart, PromptStart};
        // Prompts at grid lines -50, -20 and 3 (on screen); 60 lines of scrollback.
        let marks = [
            (-50, PromptStart),
            (-49, OutputStart),
            (-20, PromptStart),
            (-19, OutputStart),
            (3, PromptStart),
        ];
        assert_eq!(prompt_jump(&marks, 0, 60, PromptDir::Prev), Some(20));
        assert_eq!(prompt_jump(&marks, 20, 60, PromptDir::Prev), Some(50));
        assert_eq!(
            prompt_jump(&marks, 50, 60, PromptDir::Prev),
            None,
            "oldest prompt"
        );
        assert_eq!(prompt_jump(&marks, 50, 60, PromptDir::Next), Some(20));
        assert_eq!(
            prompt_jump(&marks, 20, 60, PromptDir::Next),
            Some(0),
            "live screen"
        );
        assert_eq!(prompt_jump(&marks, 0, 60, PromptDir::Next), None, "already live");
        // Mid-way between prompts.
        assert_eq!(prompt_jump(&marks, 35, 60, PromptDir::Prev), Some(50));
        assert_eq!(prompt_jump(&marks, 35, 60, PromptDir::Next), Some(20));
        // Clamped to the scrollback.
        assert_eq!(
            prompt_jump(&[(-80, PromptStart)], 0, 60, PromptDir::Prev),
            Some(60)
        );
        // Without prompt starts every mark is a target; no marks, no jump.
        assert_eq!(prompt_jump(&[(-7, OutputStart)], 0, 60, PromptDir::Prev), Some(7));
        assert_eq!(prompt_jump(&[], 0, 60, PromptDir::Prev), None);
        assert_eq!(prompt_jump(&[], 9, 60, PromptDir::Next), Some(0));
    }

    /// Jump through a real VT core's OSC 133 / OSC 16162 prompt index, as the pane does.
    #[test]
    fn prompt_jump_over_real_terminal_marks() {
        use zenterm_vt::{SanitizerPolicy, Terminal};
        let mut t = Terminal::new(6, 30, 500, SanitizerPolicy::default());
        let mut out = String::new();
        for (i, intro) in ["\x1b]133;A\x07", "\x1b]16162;ready\x07", "\x1b]133;A\x07"]
            .iter()
            .enumerate()
        {
            out.push_str(&format!("{intro}$ cmd{i}\r\n"));
            for n in 0..20 {
                out.push_str(&format!("out{i}-{n}\r\n"));
            }
        }
        out.push_str("\x1b]133;A\x07$ ");
        t.advance(out.as_bytes());
        let jump = |t: &mut Terminal, dir| {
            let offset = t.display_offset();
            let target = prompt_jump(&t.prompt_marks(), offset, t.history_size(), dir)?;
            t.scroll_display(target as i32 - offset as i32);
            Some(t.line_text(0))
        };
        assert_eq!(jump(&mut t, PromptDir::Prev).as_deref(), Some("$ cmd2"));
        assert_eq!(
            jump(&mut t, PromptDir::Prev).as_deref(),
            Some("$ cmd1"),
            "OSC 16162"
        );
        assert_eq!(jump(&mut t, PromptDir::Prev).as_deref(), Some("$ cmd0"));
        assert_eq!(jump(&mut t, PromptDir::Prev), None, "no older prompt");
        assert_eq!(jump(&mut t, PromptDir::Next).as_deref(), Some("$ cmd1"));
        assert_eq!(jump(&mut t, PromptDir::Next).as_deref(), Some("$ cmd2"));
        jump(&mut t, PromptDir::Next).expect("back to the live screen");
        assert_eq!(t.display_offset(), 0);
        assert_eq!(jump(&mut t, PromptDir::Next), None);
    }
}
