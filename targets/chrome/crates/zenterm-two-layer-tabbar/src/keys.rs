//! Non-colliding chrome shortcut grammar (`ARCHITECTURE_SPEC.md` §5.2, canon Z-3).
//!
//! * Layer 1 (workspaces) lives on `Cmd+Opt+*` (plus `Cmd+Shift+O`).
//! * Layer 2 (tabs / worktrees) lives on `Cmd+*` / `Cmd+Shift+*`.
//! * Panes live on `Cmd+*` letters and `Cmd+Up/Down`.
//! * **Terminal supremacy**: every chord without `Cmd`, and every chord that also holds
//!   `Ctrl`, is routed to the PTY untouched. Bare `Opt+*` composes characters / Meta.
//!
//! [`bindings`] is the single source of truth; [`route_keystroke`] is an exact-match
//! lookup over it (plus shifted-punctuation aliases), so the two can never disagree.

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
    /// Jump to the previous OSC 16162 prompt.
    PromptPrev,
    /// Jump to the next OSC 16162 prompt.
    PromptNext,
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

/// Every chrome binding. Each chord holds `Cmd`, none holds `Ctrl`, and no chord repeats.
pub fn bindings() -> Vec<(KeyChord, ChromeRoute)> {
    use ChromeRoute::{L1, L2, Pane};
    let mut b = Vec::with_capacity(40);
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
    ]);
    b
}

/// Normalize platform key spellings to the grammar's names.
fn canonical_key(key: &str, shift: bool) -> String {
    let k = key.to_ascii_lowercase();
    match k.as_str() {
        "arrowleft" => "left".into(),
        "arrowright" => "right".into(),
        "arrowup" => "up".into(),
        "arrowdown" => "down".into(),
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

/// Process-wide binding table (built once; routing a keystroke never allocates a table).
fn table() -> &'static [(KeyChord, ChromeRoute)] {
    static TABLE: std::sync::OnceLock<Vec<(KeyChord, ChromeRoute)>> = std::sync::OnceLock::new();
    TABLE.get_or_init(bindings)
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
        for (c, r) in &b {
            assert!(c.cmd && !c.ctrl, "{c:?}");
            assert!(seen.insert(c.clone()), "duplicate {c:?}");
            assert_eq!(&route_keystroke(c), r);
            assert_eq!(chord_for(r).as_ref(), Some(c));
        }
        assert!(b.len() >= 30);
    }

    #[test]
    fn labels_read_like_macos_menus() {
        assert_eq!(k(true, true, false, true, "left").label(), "⌥⇧⌘←");
        assert_eq!(k(true, false, false, false, "t").label(), "⌘T");
    }
}
