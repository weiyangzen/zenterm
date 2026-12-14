//! Display strings: card labels, badges, CWD chips, branch pills and inline rename rules.

use std::ops::Range;
use zenterm_workspace_model::{ALIAS_MAX_CHARS, TAB_TITLE_MAX_CHARS};

/// Inline rename buffers never grow past this many bytes (canon L1-11; `CHR-019`: raised to
/// 192 bytes so 48 four-byte UTF-8 / CJK / emoji characters fit without premature truncation).
pub const RENAME_BUFFER_MAX_BYTES: usize = 192;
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

/// Returns `true` for control characters and Unicode bidi override/isolate controls that
/// must never enter a tab or workspace label (`C-ZT-V171-RENAME-RESIZE-SPEC` §3.3).
#[inline]
pub fn is_forbidden_rename_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

/// Sanitize raw pasted or IME-committed text for single-line inline rename.
///
/// Multi-line payloads select the first line containing non-whitespace visible text; single-line
/// payloads keep ordinary spaces intact while stripping control and Unicode bidi characters.
pub fn sanitize_rename_input(raw: &str) -> String {
    if raw.contains(['\n', '\r']) {
        raw.lines()
            .map(|line| {
                line.chars()
                    .filter(|&c| !is_forbidden_rename_char(c))
                    .collect::<String>()
            })
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
    } else {
        raw.chars().filter(|&c| !is_forbidden_rename_char(c)).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    Word,
    Punct,
}

fn char_class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Whitespace
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let i = floor_char_boundary(s, idx);
    s[..i].char_indices().next_back().map_or(0, |(p, _)| p)
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = floor_char_boundary(s, idx);
    s[i..].chars().next().map_or(s.len(), |c| i + c.len_utf8())
}

fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = floor_char_boundary(s, idx);
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let c = s[p..i].chars().next().unwrap();
        if char_class(c) != CharClass::Whitespace {
            break;
        }
        i = p;
    }
    if i == 0 {
        return 0;
    }
    let p = prev_char_boundary(s, i);
    let kind = char_class(s[p..i].chars().next().unwrap());
    i = p;
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let c = s[p..i].chars().next().unwrap();
        if char_class(c) != kind {
            break;
        }
        i = p;
    }
    i
}

fn next_word_boundary(s: &str, idx: usize) -> usize {
    let len = s.len();
    let mut i = floor_char_boundary(s, idx);
    while i < len {
        let c = s[i..].chars().next().unwrap();
        if char_class(c) != CharClass::Whitespace {
            break;
        }
        i += c.len_utf8();
    }
    if i >= len {
        return len;
    }
    let kind = char_class(s[i..].chars().next().unwrap());
    while i < len {
        let c = s[i..].chars().next().unwrap();
        if char_class(c) != kind {
            break;
        }
        i += c.len_utf8();
    }
    i
}

fn truncate_to_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let end = floor_char_boundary(s, max_bytes);
    &s[..end]
}

fn utf16_offset_to_byte(s: &str, utf16_off: usize) -> usize {
    let mut units = 0usize;
    for (byte_idx, c) in s.char_indices() {
        if units >= utf16_off {
            return byte_idx;
        }
        units += c.len_utf16();
    }
    s.len()
}

fn byte_offset_to_utf16(s: &str, byte_off: usize) -> usize {
    let clamped = floor_char_boundary(s, byte_off);
    s[..clamped].chars().map(char::len_utf16).sum()
}

/// The inline rename editing buffer (canon L1-11 / `CHR-019`): full cursor/selection
/// editing, word/line navigation, IME marked text range, undo-to-initial, bidi/control
/// sanitization, and a strict [`RENAME_BUFFER_MAX_BYTES`] cap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameBuffer {
    text: String,
    initial: String,
    cursor: usize,
    anchor: usize,
    marked: Option<Range<usize>>,
    /// `true` until the first edit or caret motion while the initial text is selected.
    pristine: bool,
}

impl RenameBuffer {
    /// Start editing `initial` (fully selected: immediate typing replaces it, while arrow
    /// keys collapse the selection to start/end without wiping).
    pub fn new(initial: &str) -> Self {
        let mut text = String::new();
        for c in initial.chars() {
            if is_forbidden_rename_char(c) {
                continue;
            }
            if text.len() + c.len_utf8() > RENAME_BUFFER_MAX_BYTES {
                break;
            }
            text.push(c);
        }
        let len = text.len();
        Self {
            initial: text.clone(),
            text,
            cursor: len,
            anchor: 0,
            marked: None,
            pristine: true,
        }
    }

    /// Current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `true` while the initial text is still pristine and untouched.
    pub fn is_pristine(&self) -> bool {
        self.pristine
    }

    /// Caret byte offset (`0..=self.text().len()`, always a UTF-8 char boundary).
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Selection anchor byte offset (`0..=self.text().len()`, always a UTF-8 char boundary).
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// Ordered active selection range (`start <= end`, byte offsets).
    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    /// `true` when a non-empty text range is selected.
    pub fn has_selection(&self) -> bool {
        self.anchor != self.cursor
    }

    /// Currently selected substring (empty when caret is collapsed).
    pub fn selected_text(&self) -> &str {
        &self.text[self.selection()]
    }

    /// Active IME marked (preedit) byte range, if any.
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    /// `true` while an IME composition (marked text) is active.
    pub fn is_composing(&self) -> bool {
        self.marked.is_some()
    }

    /// Insert typed text. Returns `false` (and changes nothing) when disallowed modifiers
    /// (bare Ctrl or Super/Cmd; AltGr `Ctrl+Alt` is permitted) are held or the text contains
    /// a forbidden control/bidi character; insertion stops at [`RENAME_BUFFER_MAX_BYTES`].
    pub fn insert(&mut self, typed: &str, ctrl: bool, alt: bool, super_key: bool) -> bool {
        if !zenterm_view_api::platform::is_text_input_char_modifier(ctrl, alt, super_key)
            || typed.is_empty()
            || typed.chars().any(is_forbidden_rename_char)
        {
            return false;
        }
        self.replace_range(None, typed);
        true
    }

    /// Sanitize `raw` (strips control/bidi chars, takes first non-empty line on multi-line
    /// paste) and replace the active selection / marked range. Returns `false` when nothing
    /// printable remained after sanitization.
    pub fn insert_sanitized(&mut self, raw: &str) -> bool {
        let clean = sanitize_rename_input(raw);
        if clean.is_empty() {
            return false;
        }
        self.replace_range(None, &clean);
        true
    }

    /// Replace `range` (or active IME marked range, or active selection when `None`) with
    /// sanitized `raw`, collapsing the caret to the end of the inserted text.
    pub fn replace_range(&mut self, range: Option<Range<usize>>, raw: &str) {
        let target = self.resolve_replace_target(range);
        let clean = sanitize_rename_input(raw);
        let kept = self.text.len() - (target.end - target.start);
        let budget = RENAME_BUFFER_MAX_BYTES.saturating_sub(kept);
        let slice = truncate_to_bytes(&clean, budget);
        self.text.replace_range(target.clone(), slice);
        let end = target.start + slice.len();
        self.cursor = end;
        self.anchor = end;
        self.marked = None;
        self.pristine = false;
    }

    /// Replace `range` (or active IME marked range, or active selection when `None`) with
    /// IME preedit `raw` and mark the inserted span. `new_selected_utf16` is relative to
    /// `raw` (matching GPUI's `EntityInputHandler::replace_and_mark_text_in_range`).
    pub fn replace_and_mark(
        &mut self,
        range: Option<Range<usize>>,
        raw: &str,
        new_selected_utf16: Option<Range<usize>>,
    ) {
        let target = self.resolve_replace_target(range);
        let clean = sanitize_rename_input(raw);
        let kept = self.text.len() - (target.end - target.start);
        let budget = RENAME_BUFFER_MAX_BYTES.saturating_sub(kept);
        let slice = truncate_to_bytes(&clean, budget);
        self.text.replace_range(target.clone(), slice);
        let mark_start = target.start;
        let mark_end = target.start + slice.len();
        self.marked = (!slice.is_empty()).then_some(mark_start..mark_end);
        if let Some(rel) = new_selected_utf16 {
            let s = utf16_offset_to_byte(slice, rel.start);
            let e = utf16_offset_to_byte(slice, rel.end);
            self.anchor = mark_start + s;
            self.cursor = mark_start + e;
        } else {
            self.anchor = mark_end;
            self.cursor = mark_end;
        }
        self.pristine = false;
    }

    /// Commit any active IME marked span in place without deleting its text.
    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Remove any active IME marked text and place the caret where composition began.
    /// Returns `true` if a marked span was present and cancelled.
    pub fn cancel_marked(&mut self) -> bool {
        let Some(r) = self.marked.take() else {
            return false;
        };
        let start = floor_char_boundary(&self.text, r.start);
        let end = floor_char_boundary(&self.text, r.end).max(start);
        self.text.replace_range(start..end, "");
        self.cursor = start;
        self.anchor = start;
        self.pristine = false;
        true
    }

    /// Place the caret at `offset` (byte offset clamped to a char boundary), optionally
    /// extending the current selection.
    pub fn set_cursor(&mut self, offset: usize, extend: bool) {
        let off = floor_char_boundary(&self.text, offset);
        self.marked = None;
        self.pristine = false;
        self.cursor = off;
        if !extend {
            self.anchor = off;
        }
    }

    /// Move caret one character left (or collapse an existing selection to its start when
    /// `extend` is `false`).
    pub fn move_left(&mut self, extend: bool) {
        self.marked = None;
        self.pristine = false;
        if !extend && self.has_selection() {
            let start = self.selection().start;
            self.cursor = start;
            self.anchor = start;
            return;
        }
        self.cursor = prev_char_boundary(&self.text, self.cursor);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Move caret one character right (or collapse an existing selection to its end when
    /// `extend` is `false`).
    pub fn move_right(&mut self, extend: bool) {
        self.marked = None;
        self.pristine = false;
        if !extend && self.has_selection() {
            let end = self.selection().end;
            self.cursor = end;
            self.anchor = end;
            return;
        }
        self.cursor = next_char_boundary(&self.text, self.cursor);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Move caret one word left (optionally extending selection).
    pub fn move_word_left(&mut self, extend: bool) {
        self.marked = None;
        self.pristine = false;
        let from = if !extend && self.has_selection() {
            self.selection().start
        } else {
            self.cursor
        };
        self.cursor = prev_word_boundary(&self.text, from);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Move caret one word right (optionally extending selection).
    pub fn move_word_right(&mut self, extend: bool) {
        self.marked = None;
        self.pristine = false;
        let from = if !extend && self.has_selection() {
            self.selection().end
        } else {
            self.cursor
        };
        self.cursor = next_word_boundary(&self.text, from);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    /// Move caret to the start of the buffer (optionally extending selection).
    pub fn move_home(&mut self, extend: bool) {
        self.set_cursor(0, extend);
    }

    /// Move caret to the end of the buffer (optionally extending selection).
    pub fn move_end(&mut self, extend: bool) {
        self.set_cursor(self.text.len(), extend);
    }

    /// Select the entire buffer.
    pub fn select_all(&mut self) {
        self.marked = None;
        self.pristine = false;
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    /// Select the word (or contiguous punctuation/whitespace run) around byte `offset`.
    pub fn select_word_at(&mut self, offset: usize) {
        self.marked = None;
        self.pristine = false;
        if self.text.is_empty() {
            self.anchor = 0;
            self.cursor = 0;
            return;
        }
        let mut idx = floor_char_boundary(&self.text, offset);
        if idx == self.text.len() {
            idx = prev_char_boundary(&self.text, idx);
        }
        let kind = char_class(self.text[idx..].chars().next().unwrap());
        let mut start = idx;
        while start > 0 {
            let p = prev_char_boundary(&self.text, start);
            if char_class(self.text[p..start].chars().next().unwrap()) != kind {
                break;
            }
            start = p;
        }
        let mut end = next_char_boundary(&self.text, idx);
        while end < self.text.len() {
            let c = self.text[end..].chars().next().unwrap();
            if char_class(c) != kind {
                break;
            }
            end += c.len_utf8();
        }
        self.anchor = start;
        self.cursor = end;
    }

    /// Delete the selected range, or the character before the caret.
    pub fn backspace(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor > 0 {
            let prev = prev_char_boundary(&self.text, self.cursor);
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
            self.anchor = prev;
        }
    }

    /// Delete the selected range, or the character after the caret.
    pub fn delete_forward(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor < self.text.len() {
            let next = next_char_boundary(&self.text, self.cursor);
            self.text.replace_range(self.cursor..next, "");
            self.anchor = self.cursor;
        }
    }

    /// Delete the selected range, or one word backwards from the caret.
    pub fn delete_word_backward(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor > 0 {
            let prev = prev_word_boundary(&self.text, self.cursor);
            self.text.replace_range(prev..self.cursor, "");
            self.cursor = prev;
            self.anchor = prev;
        }
    }

    /// Delete the selected range, or one word forwards from the caret.
    pub fn delete_word_forward(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor < self.text.len() {
            let next = next_word_boundary(&self.text, self.cursor);
            self.text.replace_range(self.cursor..next, "");
            self.anchor = self.cursor;
        }
    }

    /// Delete the selected range, or everything before the caret.
    pub fn delete_to_start(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor > 0 {
            self.text.replace_range(0..self.cursor, "");
            self.cursor = 0;
            self.anchor = 0;
        }
    }

    /// Delete the selected range, or everything after the caret.
    pub fn delete_to_end(&mut self) {
        self.marked = None;
        self.pristine = false;
        if self.has_selection() {
            self.delete_selection();
        } else if self.cursor < self.text.len() {
            self.text.truncate(self.cursor);
            self.anchor = self.cursor;
        }
    }

    /// Restore the original label as pristine-selected (`Cmd/Ctrl+Z`).
    pub fn undo_to_initial(&mut self) {
        self.text.clone_from(&self.initial);
        self.anchor = 0;
        self.cursor = self.text.len();
        self.marked = None;
        self.pristine = true;
    }

    /// Convert a UTF-8 byte offset into a UTF-16 code-unit offset.
    pub fn offset_to_utf16(&self, byte_offset: usize) -> usize {
        byte_offset_to_utf16(&self.text, byte_offset)
    }

    /// Convert a UTF-16 code-unit offset into a UTF-8 byte offset.
    pub fn offset_from_utf16(&self, utf16_offset: usize) -> usize {
        utf16_offset_to_byte(&self.text, utf16_offset)
    }

    /// Convert a UTF-8 byte range into a UTF-16 code-unit range.
    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    /// Convert a UTF-16 code-unit range into a UTF-8 byte range.
    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let s = self.offset_from_utf16(range.start);
        let e = self.offset_from_utf16(range.end);
        s.min(e)..s.max(e)
    }

    fn delete_selection(&mut self) {
        let sel = self.selection();
        self.text.replace_range(sel.clone(), "");
        self.cursor = sel.start;
        self.anchor = sel.start;
    }

    fn resolve_replace_target(&mut self, range: Option<Range<usize>>) -> Range<usize> {
        if let Some(r) = range {
            self.marked = None;
            let s = floor_char_boundary(&self.text, r.start);
            let e = floor_char_boundary(&self.text, r.end);
            s.min(e)..s.max(e)
        } else if let Some(m) = self.marked.take() {
            let s = floor_char_boundary(&self.text, m.start);
            let e = floor_char_boundary(&self.text, m.end);
            s.min(e)..s.max(e)
        } else {
            self.selection()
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

    #[test]
    fn rename_buffer_pristine_arrows_do_not_wipe() {
        let mut b = RenameBuffer::new("zenterm");
        assert!(b.is_pristine());
        assert_eq!(b.selected_text(), "zenterm");
        b.move_right(false);
        assert!(!b.is_pristine());
        assert!(!b.has_selection());
        assert_eq!(b.cursor(), "zenterm".len());
        b.insert("-v2", false, false, false);
        assert_eq!(b.text(), "zenterm-v2");

        let mut b2 = RenameBuffer::new("zenterm");
        b2.move_left(false);
        assert_eq!(b2.cursor(), 0);
        b2.insert("my-", false, false, false);
        assert_eq!(b2.text(), "my-zenterm");
    }

    #[test]
    fn rename_buffer_selection_word_and_delete_motions() {
        let mut b = RenameBuffer::new("api-gateway main");
        b.move_right(false);
        b.move_word_left(true);
        assert_eq!(b.selected_text(), "main");
        b.insert("prod", false, false, false);
        assert_eq!(b.text(), "api-gateway prod");

        b.move_home(false);
        b.move_word_right(false);
        assert_eq!(b.cursor(), 3);
        b.delete_forward(); // deletes '-'
        assert_eq!(b.text(), "apigateway prod");

        b.move_end(false);
        b.delete_word_backward();
        assert_eq!(b.text(), "apigateway ");

        b.move_home(false);
        b.move_word_right(false);
        b.delete_to_end();
        assert_eq!(b.text(), "apigateway");

        b.move_left(false);
        b.delete_to_start();
        assert_eq!(b.text(), "y");

        b.undo_to_initial();
        assert_eq!(b.text(), "api-gateway main");
        assert!(b.is_pristine());
        assert_eq!(b.selected_text(), "api-gateway main");
    }

    #[test]
    fn rename_buffer_cjk_48_chars_and_ime_and_utf16() {
        let cjk48 = "中".repeat(48);
        let b = RenameBuffer::new(&cjk48);
        assert_eq!(b.text().chars().count(), 48);
        assert!(validate_tab_title(b.text(), &[]).is_ok());

        let mut ime = RenameBuffer::new("tab");
        ime.move_right(false);
        ime.replace_and_mark(None, "zh", None);
        assert!(ime.is_composing());
        assert_eq!(ime.text(), "tabzh");
        assert_eq!(ime.marked(), Some(3..5));
        // Updating marked composition replaces the marked span cleanly.
        ime.replace_and_mark(None, "zhong", None);
        assert_eq!(ime.text(), "tabzhong");
        assert_eq!(ime.marked(), Some(3..8));
        // Committing final text replaces marked span and clears marked state.
        ime.replace_range(None, "中文🚀");
        assert!(!ime.is_composing());
        assert_eq!(ime.text(), "tab中文🚀");
        // UTF-16 round-trip across ASCII + BMP CJK + non-BMP emoji (2 UTF-16 units).
        let end_u16 = ime.offset_to_utf16(ime.text().len());
        assert_eq!(end_u16, 3 + 2 + 2);
        assert_eq!(ime.offset_from_utf16(end_u16), ime.text().len());
        assert_eq!(ime.offset_from_utf16(5), "tab中文".len());

        // Cancel marked removes preedit text.
        ime.replace_and_mark(None, "ni", None);
        assert_eq!(ime.text(), "tab中文🚀ni");
        assert!(ime.cancel_marked());
        assert_eq!(ime.text(), "tab中文🚀");
        assert!(!ime.is_composing());
    }

    #[test]
    fn rename_buffer_sanitizes_paste_and_preserves_spaces() {
        let mut b = RenameBuffer::new("old");
        assert!(b.insert_sanitized("\n  \n  hello\u{202E}world\u{0007}\nsecond line"));
        assert_eq!(b.text(), "  helloworld");

        // Single-line space typing must be preserved.
        let mut s = RenameBuffer::new("my");
        s.move_right(false);
        s.replace_range(None, " ");
        s.replace_range(None, "tab");
        assert_eq!(s.text(), "my tab");

        // Double-click word selection.
        s.select_word_at(4);
        assert_eq!(s.selected_text(), "tab");
    }
}
