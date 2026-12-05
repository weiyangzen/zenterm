//! Environment policy for processes started on a zenterm PTY.
//!
//! A new PTY is a brand-new terminal, so variables describing the terminal or
//! multiplexer that launched *zenterm itself* must not leak into it: an
//! inherited `TMUX` would, for example, make the shell integration believe it
//! runs inside tmux and switch itself off.

/// Value of `TERM_PROGRAM` for processes running in zenterm.
pub const TERM_PROGRAM: &str = "zenterm";

/// Variables describing the *outer* terminal / multiplexer, removed from the
/// inherited environment before the child starts.
pub fn scrubbed_env_vars() -> &'static [&'static str] {
    &[
        "TMUX",
        "TMUX_PANE",
        "STY",
        "WINDOW",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "TERM_SESSION_ID",
        "COLORTERM",
        "LINES",
        "COLUMNS",
        "ITERM_SESSION_ID",
        "ITERM_PROFILE",
        "KITTY_WINDOW_ID",
        "KITTY_PID",
        "WEZTERM_PANE",
        "WEZTERM_UNIX_SOCKET",
        "ALACRITTY_WINDOW_ID",
        "VTE_VERSION",
    ]
}

/// Terminal identification variables zenterm sets on every child, given the
/// inherited environment lookup `inherited` (used to decide whether a UTF-8
/// locale has to be supplied).
pub fn base_env_overrides(inherited: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut v = vec![
        ("TERM".to_owned(), "xterm-256color".to_owned()),
        ("COLORTERM".to_owned(), "truecolor".to_owned()),
        ("TERM_PROGRAM".to_owned(), TERM_PROGRAM.to_owned()),
        (
            "TERM_PROGRAM_VERSION".to_owned(),
            env!("CARGO_PKG_VERSION").to_owned(),
        ),
    ];
    // GUI apps launched from Finder/launchd get no locale; without one, shells
    // fall back to "C" and mangle UTF-8 input. Only fill the gap, never override.
    let has_locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .any(|k| inherited(k).is_some_and(|v| !v.is_empty()));
    if !has_locale {
        v.push(("LANG".to_owned(), "en_US.UTF-8".to_owned()));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_identify_zenterm() {
        let v = base_env_overrides(|_| Some("en_GB.UTF-8".into()));
        assert!(v.contains(&("TERM_PROGRAM".into(), "zenterm".into())));
        assert!(v.contains(&("TERM".into(), "xterm-256color".into())));
        assert!(
            !v.iter().any(|(k, _)| k == "LANG"),
            "existing locale must be kept"
        );
    }

    #[test]
    fn missing_locale_is_filled() {
        let v = base_env_overrides(|_| None);
        assert!(v.contains(&("LANG".into(), "en_US.UTF-8".into())));
        let v = base_env_overrides(|k| (k == "LC_CTYPE").then(|| "UTF-8".into()));
        assert!(!v.iter().any(|(k, _)| k == "LANG"));
    }

    #[test]
    fn multiplexer_markers_are_scrubbed() {
        for k in ["TMUX", "STY", "TERM_PROGRAM"] {
            assert!(scrubbed_env_vars().contains(&k));
        }
    }
}
