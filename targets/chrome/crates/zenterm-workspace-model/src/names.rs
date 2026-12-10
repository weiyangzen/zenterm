//! Validation of user-supplied names: worktree names (Z-6), workspace aliases (Z-5) and tab titles.
//!
//! Everything here is pure (no process spawn, no filesystem); the authoritative
//! `git check-ref-format --branch` second opinion lives in [`crate::git`].

/// Longest accepted worktree / branch name, in bytes (all accepted bytes are ASCII).
pub const WORKTREE_NAME_MAX: usize = 48;
/// Longest accepted workspace display alias, in characters (Z-5).
pub const ALIAS_MAX_CHARS: usize = 32;
/// Longest accepted Layer-2 tab title, in characters.
pub const TAB_TITLE_MAX_CHARS: usize = 48;

/// Why a worktree name was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum WorktreeNameError {
    /// The name is empty.
    #[error("worktree name is empty")]
    Empty,
    /// The name is longer than [`WORKTREE_NAME_MAX`] bytes.
    #[error("worktree name is longer than {WORKTREE_NAME_MAX} characters")]
    TooLong,
    /// The name contains a character outside `[A-Za-z0-9._-]`.
    #[error("worktree name may only contain A-Z, a-z, 0-9, '.', '_' and '-'")]
    BadChars,
    /// The name contains `..` (path traversal / invalid ref).
    #[error("worktree name must not contain '..'")]
    DotDot,
    /// The name starts with `-` (option injection).
    #[error("worktree name must not start with '-'")]
    LeadingDash,
    /// The name starts with `.` (hidden directory / invalid ref).
    #[error("worktree name must not start with '.'")]
    LeadingDot,
    /// The name is reserved by git (`HEAD`, `*.lock`, trailing `.`).
    #[error("worktree name is reserved by git")]
    Reserved,
    /// `git check-ref-format --branch` rejected the name.
    #[error("git rejects the worktree name as a branch name")]
    GitRefFormat,
}

fn is_windows_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    stem.eq_ignore_ascii_case("CON")
        || stem.eq_ignore_ascii_case("PRN")
        || stem.eq_ignore_ascii_case("AUX")
        || stem.eq_ignore_ascii_case("NUL")
        || matches!(
            stem.as_bytes(),
            [b'C' | b'c', b'O' | b'o', b'M' | b'm', b'1'..=b'9']
                | [b'L' | b'l', b'P' | b'p', b'T' | b't', b'1'..=b'9']
        )
}

/// Validate a worktree name: `^[A-Za-z0-9._-]{1,48}$`, no `..`, no leading `-` or `.`,
/// not `*.lock`, not ending in `.` or space, not `HEAD` (case-insensitive), and not a
/// Windows reserved device name.
///
/// The name doubles as the branch name and as the directory name under
/// `<root>/.zenterm-worktrees/`, so these rules close both option injection and
/// path traversal before any process is spawned.
pub fn validate_worktree_name(name: &str) -> Result<(), WorktreeNameError> {
    if name.is_empty() {
        return Err(WorktreeNameError::Empty);
    }
    if name.len() > WORKTREE_NAME_MAX {
        return Err(WorktreeNameError::TooLong);
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(WorktreeNameError::BadChars);
    }
    if name.contains("..") {
        return Err(WorktreeNameError::DotDot);
    }
    if name.starts_with('-') {
        return Err(WorktreeNameError::LeadingDash);
    }
    if name.starts_with('.') {
        return Err(WorktreeNameError::LeadingDot);
    }
    if name.eq_ignore_ascii_case("HEAD")
        || name.ends_with(".lock")
        || name.ends_with(['.', ' '])
        || is_windows_reserved_device_name(name)
    {
        return Err(WorktreeNameError::Reserved);
    }
    Ok(())
}

/// Why a display label (alias or tab title) was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum LabelError {
    /// Longer than the allowed number of characters.
    #[error("label is longer than {max} characters")]
    TooLong {
        /// The limit that was exceeded.
        max: usize,
    },
    /// Contains a control character or a bidirectional-override/format character.
    #[error("label contains control or bidirectional formatting characters")]
    ControlChars,
    /// Empty after trimming (where emptiness is not allowed).
    #[error("label is empty")]
    Empty,
    /// Another sibling already shows this label.
    #[error("label is already used by a sibling")]
    Duplicate,
}

/// `true` for characters that must never appear in a chrome label: C0/C1 controls
/// (terminal escape injection) and Unicode bidi controls (Trojan-source style spoofing).
fn is_forbidden_label_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// Trim `raw` and check it against `max_chars` and the forbidden character set.
/// Returns the trimmed label (possibly empty; callers decide whether that is allowed).
pub fn clean_label(raw: &str, max_chars: usize) -> Result<&str, LabelError> {
    let label = raw.trim();
    if label.chars().any(is_forbidden_label_char) {
        return Err(LabelError::ControlChars);
    }
    if label.chars().count() > max_chars {
        return Err(LabelError::TooLong { max: max_chars });
    }
    Ok(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_names() {
        for ok in [
            "feat-pty",
            "v1.2",
            "fix_42",
            "A",
            "a.b.c",
            "x-lock",
            &"a".repeat(48),
        ] {
            assert_eq!(validate_worktree_name(ok), Ok(()), "{ok}");
        }
    }

    #[test]
    fn rejects_with_specific_reason() {
        use WorktreeNameError::*;
        let cases: &[(&str, WorktreeNameError)] = &[
            ("", Empty),
            (&"a".repeat(49), TooLong),
            ("a b", BadChars),
            ("a/b", BadChars),
            ("a;b", BadChars),
            ("$(x)", BadChars),
            ("naïve", BadChars),
            ("a\nb", BadChars),
            ("..", DotDot),
            ("a..b", DotDot),
            ("-b", LeadingDash),
            ("--help", LeadingDash),
            (".hidden", LeadingDot),
            (".", LeadingDot),
            ("x.lock", Reserved),
            ("HEAD", Reserved),
            ("head", Reserved),
            ("Head", Reserved),
            ("CON", Reserved),
            ("con.txt", Reserved),
            ("PRN", Reserved),
            ("AUX", Reserved),
            ("nul", Reserved),
            ("COM1", Reserved),
            ("com9.dev", Reserved),
            ("LPT1", Reserved),
            ("lpt9", Reserved),
            ("trail.", Reserved),
        ];
        for (name, want) in cases {
            assert_eq!(validate_worktree_name(name), Err(*want), "{name:?}");
        }
        for ok in ["console", "com0", "com10", "lpt0", "lpt10"] {
            assert_eq!(validate_worktree_name(ok), Ok(()), "{ok:?}");
        }
    }

    #[test]
    fn labels_are_trimmed_and_bounded() {
        assert_eq!(clean_label("  zen  ", 32), Ok("zen"));
        assert_eq!(clean_label("   ", 32), Ok(""));
        assert_eq!(clean_label(&"é".repeat(32), 32).map(str::len), Ok(64));
        assert_eq!(
            clean_label(&"x".repeat(33), 32),
            Err(LabelError::TooLong { max: 32 })
        );
        assert_eq!(clean_label("bad\u{1b}[2J", 32), Err(LabelError::ControlChars));
        assert_eq!(clean_label("a\u{202E}b", 32), Err(LabelError::ControlChars));
        assert_eq!(clean_label("a\u{85}b", 32), Err(LabelError::ControlChars));
    }
}
