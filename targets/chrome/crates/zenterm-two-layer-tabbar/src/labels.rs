//! Display strings: card labels, badges, CWD chips, branch pills and inline rename rules.

use zenterm_workspace_model::{ALIAS_MAX_CHARS, TAB_TITLE_MAX_CHARS};

/// Inline rename buffers never grow past this many bytes (canon L1-11).
pub const RENAME_BUFFER_MAX_BYTES: usize = 64;
/// CWD chips show at most this many characters (canon §12).
pub const CWD_CHIP_MAX_CHARS: usize = 28;

/// Layer-1 card label (canon L1-10): alias, then folder basename, then the full path
/// (a root such as `/` has an empty basename). Never the id.
pub fn label(alias: Option<&str>, root: &str) -> String {
    if let Some(a) = alias.map(str::trim).filter(|a| !a.is_empty()) {
        return a.to_owned();
    }
    if root.is_empty() {
        return "/".to_owned();
    }
    let trimmed = root.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        root.to_owned()
    } else {
        zenterm_view_api::platform::path_basename(root).to_owned()
    }
}

/// `!N` attention badge text; `None` when there is nothing to show. `N > 99` → `!99+`.
pub fn badge_text(n: u32) -> Option<String> {
    match n {
        0 => None,
        1..=99 => Some(format!("!{n}")),
        _ => Some("!99+".to_owned()),
    }
}

/// `⎇ branch` pill text (canon L2-12): the branch, or `<sha> (detached)`.
pub fn branch_pill_text(branch: &str) -> String {
    let b = branch.trim();
    let b = b.strip_prefix("refs/heads/").unwrap_or(b);
    if b.is_empty() || b == "HEAD" {
        return "⎇ (detached)".to_owned();
    }
    let looks_like_sha = b.len() >= 7 && b.len() <= 40 && b.bytes().all(|c| c.is_ascii_hexdigit());
    if looks_like_sha {
        format!("⎇ {} (detached)", &b[..7])
    } else {
        format!("⎇ {b}")
    }
}

/// Middle-ellipsize `s` to at most `max` characters, keeping the head and the (more
/// informative) tail: `~/Github/…/zenterm-cwd`. Path-aware: prefers cutting at `/`.
pub fn middle_ellipsis(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_owned();
    }
    if max <= 1 {
        return "…".chars().take(max).collect();
    }
    let budget = max - 1;
    // Tail: the last path component(s) that fit in ~2/3 of the budget.
    let tail_budget = (budget * 2).div_ceil(3);
    let mut tail_start = chars.len() - tail_budget;
    if let Some(p) = chars[tail_start..].iter().position(|&c| matches!(c, '/' | '\\')) {
        // Only snap to the separator if it leaves a non-trivial tail.
        if chars.len() - (tail_start + p) > 3 {
            tail_start += p;
        }
    }
    let head_budget = budget - (chars.len() - tail_start);
    let mut head_end = head_budget;
    if let Some(p) = chars[..head_budget]
        .iter()
        .rposition(|&c| matches!(c, '/' | '\\'))
        && p > 0
    {
        head_end = p + 1;
    }
    let mut out: String = chars[..head_end].iter().collect();
    out.push('…');
    out.extend(&chars[tail_start..]);
    out
}

/// CWD chip text: `$HOME` contracted to `~`, then middle-ellipsized to
/// [`CWD_CHIP_MAX_CHARS`].
pub fn cwd_chip_text(cwd: &str, home: Option<&str>) -> String {
    let contracted = zenterm_view_api::platform::tildify_path(cwd, home);
    middle_ellipsis(&contracted, CWD_CHIP_MAX_CHARS)
}

/// Why an inline rename was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameError {
    /// Empty after trimming.
    Empty,
    /// More than the allowed number of characters.
    TooLong {
        /// The limit in characters.
        max: usize,
    },
    /// Another sibling already shows this label.
    Duplicate,
}

impl std::fmt::Display for RenameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenameError::Empty => f.write_str("name cannot be empty"),
            RenameError::TooLong { max } => write!(f, "at most {max} characters"),
            RenameError::Duplicate => f.write_str("another tab already has this name"),
        }
    }
}

fn validate_name<'a>(raw: &'a str, max: usize, siblings: &[&str]) -> Result<&'a str, RenameError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(RenameError::Empty);
    }
    if name.chars().count() > max {
        return Err(RenameError::TooLong { max });
    }
    if siblings.iter().any(|s| s.trim() == name) {
        return Err(RenameError::Duplicate);
    }
    Ok(name)
}

/// Validate a Layer-1 alias (canon L1-11 / Z-5): trimmed, non-empty, at most 32 chars,
/// not equal to another card's label. `others` excludes the card being renamed.
pub fn validate_alias<'a>(raw: &'a str, others: &[&str]) -> Result<&'a str, RenameError> {
    validate_name(raw, ALIAS_MAX_CHARS, others)
}

/// Validate a Layer-2 tab title (canon L2-15): trimmed, non-empty, unique in the workspace.
pub fn validate_tab_title<'a>(raw: &'a str, others: &[&str]) -> Result<&'a str, RenameError> {
    validate_name(raw, TAB_TITLE_MAX_CHARS, others)
}

/// The inline rename editing buffer (canon L1-11): accepts only non-control characters
/// typed without Ctrl/Alt/Super and caps at [`RENAME_BUFFER_MAX_BYTES`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameBuffer {
    text: String,
    /// `true` until the first edit: the whole text is "selected" and is replaced.
    pristine: bool,
}

impl RenameBuffer {
    /// Start editing `initial` (selected, so typing replaces it).
    pub fn new(initial: &str) -> Self {
        let mut text = String::new();
        for c in initial.chars() {
            if text.len() + c.len_utf8() > RENAME_BUFFER_MAX_BYTES {
                break;
            }
            text.push(c);
        }
        Self { text, pristine: true }
    }

    /// Current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `true` while the initial text is still fully selected.
    pub fn is_pristine(&self) -> bool {
        self.pristine
    }

    /// Insert typed text. Returns `false` (and changes nothing) when disallowed modifiers
    /// (bare Ctrl or Super/Cmd; AltGr `Ctrl+Alt` is permitted) are held or the text contains
    /// a control character; insertion stops at the cap.
    pub fn insert(&mut self, typed: &str, ctrl: bool, alt: bool, super_key: bool) -> bool {
        if !zenterm_view_api::platform::is_text_input_char_modifier(ctrl, alt, super_key)
            || typed.is_empty()
            || typed.chars().any(char::is_control)
        {
            return false;
        }
        if self.pristine {
            self.text.clear();
            self.pristine = false;
        }
        for c in typed.chars() {
            if self.text.len() + c.len_utf8() > RENAME_BUFFER_MAX_BYTES {
                break;
            }
            self.text.push(c);
        }
        true
    }

    /// Delete the last character (or everything while pristine).
    pub fn backspace(&mut self) {
        if self.pristine {
            self.text.clear();
            self.pristine = false;
        } else {
            self.text.pop();
        }
    }
}

/// Default name for a new worktree tab: `wt-<n>` with the lowest free `n >= 1`
/// (canon L2-06).
pub fn default_worktree_name<'a>(existing: impl IntoIterator<Item = &'a str> + Clone) -> String {
    (1..)
        .map(|n| format!("wt-{n}"))
        .find(|cand| !existing.clone().into_iter().any(|e| e == cand))
        .unwrap_or_else(|| "wt".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_prefers_alias_then_basename_then_path() {
        assert_eq!(label(Some("api"), "/x/y"), "api");
        assert_eq!(label(Some("   "), "/x/zenterm"), "zenterm");
        assert_eq!(label(None, "/x/zenterm/"), "zenterm");
        assert_eq!(label(None, "/"), "/");
        assert_eq!(label(None, ""), "/");
    }

    #[test]
    fn badge_caps_at_99() {
        assert_eq!(badge_text(0), None);
        assert_eq!(badge_text(3).as_deref(), Some("!3"));
        assert_eq!(badge_text(99).as_deref(), Some("!99"));
        assert_eq!(badge_text(100).as_deref(), Some("!99+"));
    }

    #[test]
    fn branch_pill_handles_detached() {
        assert_eq!(branch_pill_text("feat-pty"), "⎇ feat-pty");
        assert_eq!(branch_pill_text("refs/heads/main"), "⎇ main");
        assert_eq!(branch_pill_text("3f9c2ab71e"), "⎇ 3f9c2ab (detached)");
        assert_eq!(branch_pill_text(""), "⎇ (detached)");
    }

    #[test]
    fn middle_ellipsis_keeps_head_and_tail() {
        let s = "~/Github/zenterm/platform/crates/zenterm-cwd";
        let out = middle_ellipsis(s, 28);
        assert!(out.chars().count() <= 28, "{out}");
        assert!(out.starts_with("~/"), "{out}");
        assert!(out.ends_with("/zenterm-cwd"), "{out}");
        assert!(out.contains('…'));
        assert_eq!(middle_ellipsis("~/short", 28), "~/short");
        assert_eq!(middle_ellipsis("abcdef", 1), "…");
        assert_eq!(middle_ellipsis("abcdef", 0), "");
        let long = "x".repeat(60);
        assert_eq!(middle_ellipsis(&long, 10).chars().count(), 10);
    }

    #[test]
    fn cwd_chip_contracts_home() {
        assert_eq!(cwd_chip_text("/Users/me", Some("/Users/me")), "~");
        assert_eq!(cwd_chip_text("/Users/me/src", Some("/Users/me/")), "~/src");
        assert_eq!(cwd_chip_text("/Users/meow", Some("/Users/me")), "/Users/meow");
        assert_eq!(cwd_chip_text("/srv/app", None), "/srv/app");
    }

    #[test]
    fn alias_rules() {
        assert_eq!(validate_alias("  web  ", &["api"]), Ok("web"));
        assert_eq!(validate_alias("  ", &[]), Err(RenameError::Empty));
        assert_eq!(validate_alias("api", &["api"]), Err(RenameError::Duplicate));
        let long = "a".repeat(33);
        assert_eq!(validate_alias(&long, &[]), Err(RenameError::TooLong { max: 32 }));
        assert!(validate_alias(&"a".repeat(32), &[]).is_ok());
        assert!(validate_tab_title(&"t".repeat(48), &[]).is_ok());
        assert_eq!(validate_tab_title("main", &["main"]), Err(RenameError::Duplicate));
    }

    #[test]
    fn rename_buffer_filters_and_caps() {
        let mut b = RenameBuffer::new("zenterm");
        assert!(b.is_pristine());
        assert!(!b.insert("x", true, false, false), "ctrl rejected");
        assert!(!b.insert("x", false, false, true), "super rejected");
        assert!(!b.insert("\u{7}", false, false, false), "control char rejected");
        assert_eq!(b.text(), "zenterm");
        assert!(b.insert("a", false, false, false));
        assert_eq!(b.text(), "a", "typing replaces the selection");
        assert!(b.insert("@", true, true, false), "AltGr allowed");
        assert_eq!(b.text(), "a@");
        b.backspace();
        b.backspace();
        assert_eq!(b.text(), "");
        for _ in 0..100 {
            b.insert("é", false, false, false);
        }
        assert!(b.text().len() <= RENAME_BUFFER_MAX_BYTES);
        let mut b = RenameBuffer::new("abc");
        b.backspace();
        assert_eq!(b.text(), "", "backspace on a selection clears it");
    }

    #[test]
    fn worktree_default_name_is_lowest_free() {
        assert_eq!(default_worktree_name(["main"]), "wt-1");
        assert_eq!(default_worktree_name(["wt-1", "wt-3"]), "wt-2");
    }
}
