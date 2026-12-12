//! Non-colliding chrome shortcut grammar (`ARCHITECTURE_SPEC.md` §5.2, canon Z-3).
//!
//! * Layer 1 (workspaces) lives on `Cmd+Opt+*` (plus `Cmd+Shift+O`).
//! * Layer 2 (tabs / worktrees) lives on `Cmd+*` / `Cmd+Shift+*`.
//! * Panes live on `Cmd+*` letters, `Cmd+[` / `Cmd+]`, `Cmd+Up/Down` and `Cmd+Opt+Arrows`
//!   (directional focus; Layer 1 only uses `Cmd+Opt+Shift+Left/Right`).
//! * **Terminal supremacy**: every chord without `Cmd`, and every chord that also holds
//!   `Ctrl`, is routed to the PTY untouched by [`route_keystroke`]. Bare `Opt+*` composes
//!   characters / Meta.
//! * **The single Ctrl exception** (`V12_FIXES_SPEC.md` §2, DECIDE
//!   `ctrl_tab_exception=chrome`): `Ctrl+Tab` / `Ctrl+Shift+Tab` switch PAGEs. They live in
//!   [`ctrl_exceptions`] and only [`route_chrome`] (what the window shell uses) honours them;
//!   the legacy terminal encoding cannot tell `Ctrl+Tab` from `Tab`, so no program loses a key.
//!
//! [`bindings`] (plus [`ctrl_exceptions`]) is the single source of truth; [`route_keystroke`]
//! and [`route_chrome`] are exact-match lookups over it (plus shifted-punctuation aliases),
//! so they can never disagree. [`all_bindings`] is the full table `docs/SHORTCUTS.md` lists.

/// A normalized key chord. `key` is lowercase: `"1"`, `"t"`, `"["`, `"left"`, …
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyChord {
    /// Command (⌘) held.
    pub cmd: bool,
    /// Option (⌥) held.
    pub opt: bool,
    /// Control (⌃) held.
    pub ctrl: bool,
    /// Shift (⇧) held.
    pub shift: bool,
    /// Lowercase key name.
    pub key: String,
}

impl KeyChord {
    /// Build a chord; `key` is lowercased.
    pub fn new(cmd: bool, opt: bool, ctrl: bool, shift: bool, key: &str) -> Self {
        Self {
            cmd,
            opt,
            ctrl,
            shift,
            key: key.to_ascii_lowercase(),
        }
    }

    /// Human label in macOS menu order, e.g. `⌃⌥⇧⌘T`.
    pub fn label(&self) -> String {
        let mut s = String::new();
        for (on, glyph) in [
            (self.ctrl, '⌃'),
            (self.opt, '⌥'),
            (self.shift, '⇧'),
            (self.cmd, '⌘'),
        ] {
            if on {
                s.push(glyph);
            }
        }
        match self.key.as_str() {
            "left" => s.push('←'),
            "right" => s.push('→'),
            "up" => s.push('↑'),
            "down" => s.push('↓'),
            "enter" => s.push('↩'),
            "tab" => s.push('⇥'),
            k => s.push_str(&k.to_ascii_uppercase()),
        }
        s
    }
}

/// Layer-1 (workspace) actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum L1Action {
    /// Activate the n-th workspace (0-based).
    Jump(usize),
    /// Previous workspace (wraps).
    Prev,
    /// Next workspace (wraps).
    Next,
    /// Open a folder / SSH workspace (`[+]`).
    OpenFolder,
    /// Move the active workspace one slot left (wraps).
    MoveLeft,
    /// Move the active workspace one slot right (wraps).
    MoveRight,
    /// Close the active workspace (`Cmd+Opt+W`, canon K-04).
    Close,
}

/// Layer-2 (tab / worktree) actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum L2Action {
    /// Activate the n-th tab (0-based).
    Jump(usize),
    /// Previous tab (wraps).
    Prev,
    /// Next tab (wraps).
    Next,
    /// New terminal tab.
    NewTermTab,
    /// New `git worktree` tab.
    NewWorktreeTab,
    /// Close the active pane, then the tab.
    CloseActive,
    /// Close the active tab (PAGE) with all its panes (`Cmd+Shift+W`).
    ClosePage,
    /// Move the active PAGE one slot left (`Cmd+Shift+Left`; `Main` stays first, wraps).
    MoveLeft,
    /// Move the active PAGE one slot right (`Cmd+Shift+Right`; `Main` stays first, wraps).
    MoveRight,
}

/// A direction for pane focus moves (`Cmd+Opt+Arrows`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PaneDir {
    /// Towards the left edge.
    Left,
    /// Towards the right edge.
    Right,
    /// Towards the top edge.
    Up,
    /// Towards the bottom edge.
    Down,
}

/// Pane / canvas actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneAction {
    /// Split right, inheriting the hot CWD.
    SplitRight,
    /// Split down, inheriting the hot CWD.
    SplitDown,
    /// Magnify / zoom the focused pane.
    Magnify,
    /// Open / focus the hot-CWD files view.
    OpenFiles,
    /// Scrollback search.
    Search,
    /// Give every pane of each row / column an equal share (`Shift+Cmd+E`, V13 §2.2).
    Balance,
    /// Jump to the previous OSC 16162 prompt.
    PromptPrev,
    /// Jump to the next OSC 16162 prompt.
    PromptNext,
    /// Focus the next pane in layout order (wraps).
    FocusNext,
    /// Focus the previous pane in layout order (wraps).
    FocusPrev,
    /// Focus the neighbouring pane in a direction.
    FocusDir(PaneDir),
    /// Open the Quick Connect / Command Palette (`Shift+Cmd+K`, V15 §2.4).
    CommandPalette,
}

/// Where a key chord goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChromeRoute {
    /// Layer-1 workspace strip.
    L1(L1Action),
    /// Layer-2 tab strip.
    L2(L2Action),
    /// Pane canvas.
    Pane(PaneAction),
    /// Unbound: deliver to the focused terminal untouched.
    Terminal,
}

/// Modifier shapes used by the grammar.
#[derive(Clone, Copy)]
enum Mods {
    Cmd,
    CmdShift,
    CmdOpt,
    CmdOptShift,
}

fn chord(m: Mods, key: &str) -> KeyChord {
    let (opt, shift) = match m {
        Mods::Cmd => (false, false),
        Mods::CmdShift => (false, true),
        Mods::CmdOpt => (true, false),
        Mods::CmdOptShift => (true, true),
    };
    KeyChord::new(true, opt, false, shift, key)
}

const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// Every `Cmd` chrome binding. Each chord holds `Cmd`, none holds `Ctrl`, and no chord
/// repeats. An action bound twice (`Cmd+Shift+Enter` aliases `Cmd+M`) lists its primary
/// chord first; [`chord_for`] returns that one.
pub fn bindings() -> Vec<(KeyChord, ChromeRoute)> {
    use ChromeRoute::{L1, L2, Pane};
    let mut b = Vec::with_capacity(52);
    for (i, d) in DIGITS.iter().enumerate() {
        b.push((chord(Mods::CmdOpt, d), L1(L1Action::Jump(i))));
    }
    b.extend([
        (chord(Mods::CmdOpt, "["), L1(L1Action::Prev)),
        (chord(Mods::CmdOpt, "]"), L1(L1Action::Next)),
        (chord(Mods::CmdShift, "o"), L1(L1Action::OpenFolder)),
        (chord(Mods::CmdOptShift, "left"), L1(L1Action::MoveLeft)),
        (chord(Mods::CmdOptShift, "right"), L1(L1Action::MoveRight)),
        (chord(Mods::CmdOpt, "w"), L1(L1Action::Close)),
    ]);
    for (i, d) in DIGITS.iter().enumerate() {
        b.push((chord(Mods::Cmd, d), L2(L2Action::Jump(i))));
    }
    b.extend([
        (chord(Mods::CmdShift, "["), L2(L2Action::Prev)),
        (chord(Mods::CmdShift, "]"), L2(L2Action::Next)),
        (chord(Mods::Cmd, "t"), L2(L2Action::NewTermTab)),
        (chord(Mods::CmdShift, "t"), L2(L2Action::NewWorktreeTab)),
        (chord(Mods::Cmd, "w"), L2(L2Action::CloseActive)),
        (chord(Mods::Cmd, "d"), Pane(PaneAction::SplitRight)),
        (chord(Mods::CmdShift, "d"), Pane(PaneAction::SplitDown)),
        (chord(Mods::Cmd, "m"), Pane(PaneAction::Magnify)),
        (chord(Mods::Cmd, "e"), Pane(PaneAction::OpenFiles)),
        (chord(Mods::Cmd, "f"), Pane(PaneAction::Search)),
        (chord(Mods::Cmd, "up"), Pane(PaneAction::PromptPrev)),
        (chord(Mods::Cmd, "down"), Pane(PaneAction::PromptNext)),
        // V12_FIXES_SPEC §2 (CHR-006).
        (chord(Mods::CmdShift, "w"), L2(L2Action::ClosePage)),
        (chord(Mods::Cmd, "]"), Pane(PaneAction::FocusNext)),
        (chord(Mods::Cmd, "["), Pane(PaneAction::FocusPrev)),
        (
            chord(Mods::CmdOpt, "left"),
            Pane(PaneAction::FocusDir(PaneDir::Left)),
        ),
        (
            chord(Mods::CmdOpt, "right"),
            Pane(PaneAction::FocusDir(PaneDir::Right)),
        ),
        (chord(Mods::CmdOpt, "up"), Pane(PaneAction::FocusDir(PaneDir::Up))),
        (
            chord(Mods::CmdOpt, "down"),
            Pane(PaneAction::FocusDir(PaneDir::Down)),
        ),
        (chord(Mods::CmdShift, "enter"), Pane(PaneAction::Magnify)),
        // V13_BENTO_REORDER_SPEC §2 (CHR-008).
        (chord(Mods::CmdShift, "left"), L2(L2Action::MoveLeft)),
        (chord(Mods::CmdShift, "right"), L2(L2Action::MoveRight)),
        (chord(Mods::CmdShift, "e"), Pane(PaneAction::Balance)),
        // V15_TERMIUS_REPLACE_SPEC §2.4 (CHR-014): collision-free next to terminal `Cmd+K`.
        (chord(Mods::CmdShift, "k"), Pane(PaneAction::CommandPalette)),
    ]);
    b
}

/// The Ctrl chords the chrome takes: `Ctrl+Tab` / `Ctrl+Shift+Tab` (next / previous PAGE).
/// Nothing else holding `Ctrl` ever leaves the terminal.
pub fn ctrl_exceptions() -> Vec<(KeyChord, ChromeRoute)> {
    vec![
        (
            KeyChord::new(false, false, true, false, "tab"),
            ChromeRoute::L2(L2Action::Next),
        ),
        (
            KeyChord::new(false, false, true, true, "tab"),
            ChromeRoute::L2(L2Action::Prev),
        ),
    ]
}

/// [`bindings`] followed by [`ctrl_exceptions`]: every chord the chrome takes.
pub fn all_bindings() -> Vec<(KeyChord, ChromeRoute)> {
    let mut b = bindings();
    b.extend(ctrl_exceptions());
    b
}

/// Route a key chord as the window shell does: [`route_keystroke`] plus the
/// [`ctrl_exceptions`] (exact match: `Ctrl+Tab` with `Cmd` or `Opt` stays with the PTY).
pub fn route_chrome(k: &KeyChord) -> ChromeRoute {
    if k.ctrl && !k.cmd && !k.opt {
        let key = canonical_key(&k.key, k.shift);
        return exceptions()
            .iter()
            .find(|(c, _)| c.shift == k.shift && c.key == key)
            .map(|(_, r)| r.clone())
            .unwrap_or(ChromeRoute::Terminal);
    }
    route_keystroke(k)
}

/// Normalize platform key spellings to the grammar's names.
fn canonical_key(key: &str, shift: bool) -> String {
    let k = key.to_ascii_lowercase();
    match k.as_str() {
        "arrowleft" => "left".into(),
        "arrowright" => "right".into(),
        "arrowup" => "up".into(),
        "arrowdown" => "down".into(),
        "return" => "enter".into(),
        // Some layouts report the shifted glyph for Cmd+Shift+[ / ].
        "{" if shift => "[".into(),
        "}" if shift => "]".into(),
        _ => k,
    }
}

/// Route a key chord. Anything without `Cmd`, or holding `Ctrl`, goes to the terminal.
pub fn route_keystroke(k: &KeyChord) -> ChromeRoute {
    if !k.cmd || k.ctrl {
        return ChromeRoute::Terminal;
    }
    let key = canonical_key(&k.key, k.shift);
    table()
        .iter()
        .find(|(c, _)| c.opt == k.opt && c.shift == k.shift && c.key == key)
        .map(|(_, r)| r.clone())
        .unwrap_or(ChromeRoute::Terminal)
}

/// The chord bound to `route`, for menu / tooltip hints.
pub fn chord_for(route: &ChromeRoute) -> Option<KeyChord> {
    table().iter().find(|(_, r)| r == route).map(|(c, _)| c.clone())
}

/// Map a digit key (or US-layout Shift+digit symbol when `allow_shifted` is set) to `0..=8`.
fn digit_slot(key: &str, allow_shifted: bool) -> Option<usize> {
    match key {
        "1" => Some(0),
        "2" => Some(1),
        "3" => Some(2),
        "4" => Some(3),
        "5" => Some(4),
        "6" => Some(5),
        "7" => Some(6),
        "8" => Some(7),
        "9" => Some(8),
        "!" if allow_shifted => Some(0),
        "@" if allow_shifted => Some(1),
        "#" if allow_shifted => Some(2),
        "$" if allow_shifted => Some(3),
        "%" if allow_shifted => Some(4),
        "^" if allow_shifted => Some(5),
        "&" if allow_shifted => Some(6),
        "*" if allow_shifted => Some(7),
        "(" if allow_shifted => Some(8),
        _ => None,
    }
}

/// Collision-free Linux and Windows chrome shortcut router.
///
/// Bare `Ctrl+<letter>` (and bare `Ctrl+\`) ALWAYS returns `None` to preserve terminal
/// supremacy. `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+PageDown`, and `Ctrl+PageUp` switch
/// Layer-2 pages. `Super`/`Win` chords without `Ctrl` still fall back to [`route_chrome`].
pub fn route_non_macos_chord(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> Option<ChromeRoute> {
    use ChromeRoute::{L1, L2, Pane};
    let lower = key.to_ascii_lowercase();
    let k = match lower.as_str() {
        "arrowleft" => "left",
        "arrowright" => "right",
        "arrowup" => "up",
        "arrowdown" => "down",
        "return" => "enter",
        "page_up" => "pageup",
        "page_down" => "pagedown",
        other => other,
    };
    if ctrl && !alt && !platform {
        match (k, shift) {
            ("tab", false) | ("pagedown", false) => return Some(L2(L2Action::Next)),
            ("tab", true) | ("pageup", false) => return Some(L2(L2Action::Prev)),
            _ => {}
        }
    }
    if alt && !ctrl && !shift && !platform {
        return digit_slot(k, false).map(|i| L2(L2Action::Jump(i)));
    }
    if alt && shift && !ctrl && !platform {
        return digit_slot(k, true).map(|i| L1(L1Action::Jump(i)));
    }
    if ctrl && shift && !alt && !platform {
        return match k {
            "o" => Some(L1(L1Action::OpenFolder)),
            "t" => Some(L2(L2Action::NewTermTab)),
            "w" => Some(L2(L2Action::CloseActive)),
            "left" => Some(L2(L2Action::MoveLeft)),
            "right" => Some(L2(L2Action::MoveRight)),
            "d" => Some(Pane(PaneAction::SplitRight)),
            "m" | "enter" => Some(Pane(PaneAction::Magnify)),
            "e" => Some(Pane(PaneAction::OpenFiles)),
            "f" => Some(Pane(PaneAction::Search)),
            "up" => Some(Pane(PaneAction::PromptPrev)),
            "down" => Some(Pane(PaneAction::PromptNext)),
            "]" | "}" => Some(Pane(PaneAction::FocusNext)),
            "[" | "{" => Some(Pane(PaneAction::FocusPrev)),
            "k" | "p" => Some(Pane(PaneAction::CommandPalette)),
            _ => None,
        };
    }
    if ctrl && alt && !shift && !platform {
        return match k {
            "[" => Some(L1(L1Action::Prev)),
            "]" => Some(L1(L1Action::Next)),
            "w" => Some(L1(L1Action::Close)),
            "t" => Some(L2(L2Action::NewWorktreeTab)),
            "d" => Some(Pane(PaneAction::SplitDown)),
            "e" => Some(Pane(PaneAction::Balance)),
            "left" => Some(Pane(PaneAction::FocusDir(PaneDir::Left))),
            "right" => Some(Pane(PaneAction::FocusDir(PaneDir::Right))),
            "up" => Some(Pane(PaneAction::FocusDir(PaneDir::Up))),
            "down" => Some(Pane(PaneAction::FocusDir(PaneDir::Down))),
            _ => None,
        };
    }
    if ctrl && alt && shift && !platform {
        return match k {
            "left" => Some(L1(L1Action::MoveLeft)),
            "right" => Some(L1(L1Action::MoveRight)),
            "w" => Some(L2(L2Action::ClosePage)),
            _ => None,
        };
    }
    if platform && !ctrl {
        return match route_chrome(&KeyChord::new(platform, alt, ctrl, shift, key)) {
            ChromeRoute::Terminal => None,
            route => Some(route),
        };
    }
    None
}

/// Route a GPUI keystroke using the active OS's chrome shortcut grammar.
///
/// Returns `None` when unbound (deliver to the focused terminal / block).
pub fn route_platform_chrome(k: &gpui::Keystroke) -> Option<ChromeRoute> {
    let m = &k.modifiers;
    if cfg!(target_os = "macos") {
        match route_chrome(&KeyChord::new(m.platform, m.alt, m.control, m.shift, &k.key)) {
            ChromeRoute::Terminal => None,
            route => Some(route),
        }
    } else {
        route_non_macos_chord(&k.key, m.control, m.alt, m.shift, m.platform)
    }
}

/// Process-wide binding table (built once; routing a keystroke never allocates a table).
fn table() -> &'static [(KeyChord, ChromeRoute)] {
    static TABLE: std::sync::OnceLock<Vec<(KeyChord, ChromeRoute)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(bindings)
}

/// Process-wide [`ctrl_exceptions`] table.
fn exceptions() -> &'static [(KeyChord, ChromeRoute)] {
    static TABLE: std::sync::OnceLock<Vec<(KeyChord, ChromeRoute)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(ctrl_exceptions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(cmd: bool, opt: bool, ctrl: bool, shift: bool, key: &str) -> KeyChord {
        KeyChord::new(cmd, opt, ctrl, shift, key)
    }

    #[test]
    fn layer_one_lives_on_cmd_opt() {
        assert_eq!(
            route_keystroke(&k(true, true, false, false, "3")),
            ChromeRoute::L1(L1Action::Jump(2))
        );
        assert_eq!(
            route_keystroke(&k(true, true, false, false, "w")),
            ChromeRoute::L1(L1Action::Close)
        );
        assert_eq!(
            route_keystroke(&k(true, true, false, true, "right")),
            ChromeRoute::L1(L1Action::MoveRight)
        );
    }

    #[test]
    fn layer_two_and_panes_live_on_cmd() {
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "9")),
            ChromeRoute::L2(L2Action::Jump(8))
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, true, "[")),
            ChromeRoute::L2(L2Action::Prev)
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "down")),
            ChromeRoute::Pane(PaneAction::PromptNext)
        );
    }

    #[test]
    fn shifted_brace_and_arrow_aliases() {
        assert_eq!(
            route_keystroke(&k(true, false, false, true, "{")),
            ChromeRoute::L2(L2Action::Prev)
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, true, "}")),
            ChromeRoute::L2(L2Action::Next)
        );
        assert_eq!(
            route_keystroke(&k(true, true, false, true, "ArrowLeft")),
            ChromeRoute::L1(L1Action::MoveLeft)
        );
        // `{` without shift is not an alias.
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "{")),
            ChromeRoute::Terminal
        );
    }

    #[test]
    fn ctrl_always_reaches_the_terminal_even_with_cmd() {
        assert_eq!(
            route_keystroke(&k(true, false, true, false, "t")),
            ChromeRoute::Terminal
        );
        assert_eq!(
            route_keystroke(&k(false, false, true, false, "w")),
            ChromeRoute::Terminal
        );
        assert_eq!(
            route_keystroke(&k(false, true, false, false, "1")),
            ChromeRoute::Terminal
        );
    }

    #[test]
    fn unbound_cmd_chords_fall_through() {
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "c")),
            ChromeRoute::Terminal
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "v")),
            ChromeRoute::Terminal
        );
        assert_eq!(
            route_keystroke(&k(true, true, false, false, "t")),
            ChromeRoute::Terminal
        );
    }

    #[test]
    fn bindings_are_unique_cmd_only_and_round_trip() {
        let b = bindings();
        let mut seen = std::collections::HashSet::new();
        for (i, (c, r)) in b.iter().enumerate() {
            assert!(c.cmd && !c.ctrl, "{c:?}");
            assert!(seen.insert(c.clone()), "duplicate {c:?}");
            assert_eq!(&route_keystroke(c), r);
            assert_eq!(&route_chrome(c), r);
            // The first chord of an action is its primary one.
            let primary = b.iter().position(|(_, x)| x == r).expect("listed");
            assert_eq!(chord_for(r).as_ref(), Some(&b[primary].0));
            if primary != i {
                assert_eq!(
                    r,
                    &ChromeRoute::Pane(PaneAction::Magnify),
                    "only Magnify has an alias"
                );
            }
        }
        assert!(b.len() >= 30);
    }

    #[test]
    fn v12_chrome_rows() {
        assert_eq!(
            route_keystroke(&k(true, false, false, true, "w")),
            ChromeRoute::L2(L2Action::ClosePage)
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "]")),
            ChromeRoute::Pane(PaneAction::FocusNext)
        );
        assert_eq!(
            route_keystroke(&k(true, false, false, false, "[")),
            ChromeRoute::Pane(PaneAction::FocusPrev)
        );
        for (key, d) in [
            ("left", PaneDir::Left),
            ("ArrowRight", PaneDir::Right),
            ("up", PaneDir::Up),
            ("down", PaneDir::Down),
        ] {
            assert_eq!(
                route_keystroke(&k(true, true, false, false, key)),
                ChromeRoute::Pane(PaneAction::FocusDir(d))
            );
        }
        assert_eq!(
            route_keystroke(&k(true, false, false, true, "enter")),
            ChromeRoute::Pane(PaneAction::Magnify)
        );
        assert_eq!(
            chord_for(&ChromeRoute::Pane(PaneAction::Magnify)).map(|c| c.label()),
            Some("⌘M".to_owned())
        );
        assert_eq!(k(true, false, false, true, "enter").label(), "⇧⌘↩");
        assert_eq!(k(false, false, true, true, "tab").label(), "⌃⇧⇥");
    }

    #[test]
    fn ctrl_tab_is_the_only_ctrl_exception() {
        assert_eq!(
            route_chrome(&k(false, false, true, false, "tab")),
            ChromeRoute::L2(L2Action::Next)
        );
        assert_eq!(
            route_chrome(&k(false, false, true, true, "tab")),
            ChromeRoute::L2(L2Action::Prev)
        );
        // `route_keystroke` stays the terminal-pure grammar.
        assert_eq!(
            route_keystroke(&k(false, false, true, false, "tab")),
            ChromeRoute::Terminal
        );
        // Exact match only: extra modifiers, or any other Ctrl chord, reach the PTY.
        for (cmd, opt) in [(true, false), (false, true), (true, true)] {
            assert_eq!(
                route_chrome(&k(cmd, opt, true, false, "tab")),
                ChromeRoute::Terminal
            );
        }
        for key in ["c", "d", "w", "[", "]", "left", "enter", "space"] {
            for shift in [false, true] {
                assert_eq!(
                    route_chrome(&k(false, false, true, shift, key)),
                    ChromeRoute::Terminal
                );
            }
        }
        assert_eq!(all_bindings().len(), bindings().len() + ctrl_exceptions().len());
    }

    #[test]
    fn labels_read_like_macos_menus() {
        assert_eq!(k(true, true, false, true, "left").label(), "⌥⇧⌘←");
        assert_eq!(k(true, false, false, false, "t").label(), "⌘T");
    }

    #[test]
    fn non_macos_bare_ctrl_never_stolen() {
        for key in [
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
            "t", "u", "v", "w", "x", "y", "z", "\\", "[", "]",
        ] {
            assert_eq!(
                route_non_macos_chord(key, true, false, false, false),
                None,
                "bare Ctrl+{key} must stay with the terminal"
            );
        }
        // Terminal clipboard chords pass through.
        assert_eq!(route_non_macos_chord("c", true, false, true, false), None);
        assert_eq!(route_non_macos_chord("v", true, false, true, false), None);
    }

    #[test]
    fn non_macos_routes_and_uniqueness() {
        use ChromeRoute::{L1, L2, Pane};
        type RouteCase = ((&'static str, bool, bool, bool, bool), ChromeRoute);
        let cases: &[RouteCase] = &[
            (("tab", true, false, false, false), L2(L2Action::Next)),
            (("tab", true, false, true, false), L2(L2Action::Prev)),
            (("pagedown", true, false, false, false), L2(L2Action::Next)),
            (("pageup", true, false, false, false), L2(L2Action::Prev)),
            (("1", false, true, false, false), L2(L2Action::Jump(0))),
            (("9", false, true, false, false), L2(L2Action::Jump(8))),
            (("1", false, true, true, false), L1(L1Action::Jump(0))),
            (("!", false, true, true, false), L1(L1Action::Jump(0))),
            (("(", false, true, true, false), L1(L1Action::Jump(8))),
            (("o", true, false, true, false), L1(L1Action::OpenFolder)),
            (("t", true, false, true, false), L2(L2Action::NewTermTab)),
            (("w", true, false, true, false), L2(L2Action::CloseActive)),
            (("left", true, false, true, false), L2(L2Action::MoveLeft)),
            (("right", true, false, true, false), L2(L2Action::MoveRight)),
            (("d", true, false, true, false), Pane(PaneAction::SplitRight)),
            (("m", true, false, true, false), Pane(PaneAction::Magnify)),
            (("enter", true, false, true, false), Pane(PaneAction::Magnify)),
            (("return", true, false, true, false), Pane(PaneAction::Magnify)),
            (("e", true, false, true, false), Pane(PaneAction::OpenFiles)),
            (("f", true, false, true, false), Pane(PaneAction::Search)),
            (("up", true, false, true, false), Pane(PaneAction::PromptPrev)),
            (("down", true, false, true, false), Pane(PaneAction::PromptNext)),
            (("]", true, false, true, false), Pane(PaneAction::FocusNext)),
            (("}", true, false, true, false), Pane(PaneAction::FocusNext)),
            (("[", true, false, true, false), Pane(PaneAction::FocusPrev)),
            (("{", true, false, true, false), Pane(PaneAction::FocusPrev)),
            (("k", true, false, true, false), Pane(PaneAction::CommandPalette)),
            (("p", true, false, true, false), Pane(PaneAction::CommandPalette)),
            (("[", true, true, false, false), L1(L1Action::Prev)),
            (("]", true, true, false, false), L1(L1Action::Next)),
            (("w", true, true, false, false), L1(L1Action::Close)),
            (("t", true, true, false, false), L2(L2Action::NewWorktreeTab)),
            (("d", true, true, false, false), Pane(PaneAction::SplitDown)),
            (("e", true, true, false, false), Pane(PaneAction::Balance)),
            (
                ("left", true, true, false, false),
                Pane(PaneAction::FocusDir(PaneDir::Left)),
            ),
            (
                ("right", true, true, false, false),
                Pane(PaneAction::FocusDir(PaneDir::Right)),
            ),
            (
                ("up", true, true, false, false),
                Pane(PaneAction::FocusDir(PaneDir::Up)),
            ),
            (
                ("down", true, true, false, false),
                Pane(PaneAction::FocusDir(PaneDir::Down)),
            ),
            (("left", true, true, true, false), L1(L1Action::MoveLeft)),
            (("right", true, true, true, false), L1(L1Action::MoveRight)),
            (("w", true, true, true, false), L2(L2Action::ClosePage)),
            // Super fallback stays active when Ctrl is not held.
            (("t", false, false, false, true), L2(L2Action::NewTermTab)),
        ];
        let mut seen = std::collections::HashSet::new();
        for &((key, ctrl, alt, shift, platform), ref expected) in cases {
            assert!(
                seen.insert((key, ctrl, alt, shift, platform)),
                "duplicate chord ({key}, {ctrl}, {alt}, {shift}, {platform})"
            );
            assert_eq!(
                route_non_macos_chord(key, ctrl, alt, shift, platform).as_ref(),
                Some(expected),
                "chord ({key}, {ctrl}, {alt}, {shift}, {platform})"
            );
        }
    }
}
