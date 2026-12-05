//! IME composition state for a terminal.
//!
//! A terminal has no editable document, so the platform input handler sees only the
//! preedit ("marked") text: offsets are UTF-16 code units into it. Committed text goes to
//! the PTY; the preedit is drawn at the cursor cell with an underline, and
//! [`Preedit::anchor`] gives the candidate window its anchor rectangle.
use std::ops::Range;

use unicode_width::UnicodeWidthChar;

/// Current composition (empty when not composing).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preedit {
    text: String,
    /// Selected sub-range of `text`, UTF-16 units (the IME's caret / active clause).
    selected: Range<usize>,
}

fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Byte offset of the UTF-16 offset `units` in `s` (clamped).
fn byte_at_utf16(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

/// Terminal cells `s` occupies (wide CJK = 2).
pub fn cell_width(s: &str) -> usize {
    s.chars().map(|c| c.width().unwrap_or(0)).sum()
}

impl Preedit {
    /// Composing?
    pub fn is_active(&self) -> bool {
        !self.text.is_empty()
    }

    /// The marked text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// `marked_text_range` for the platform (UTF-16), `None` when not composing.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.is_active().then(|| 0..utf16_len(&self.text))
    }

    /// `selected_text_range` for the platform (UTF-16).
    pub fn selected_range(&self) -> Range<usize> {
        if self.is_active() {
            self.selected.clone()
        } else {
            0..0
        }
    }

    /// `replace_and_mark_text_in_range`: replace `range` (default: whole preedit) with
    /// `text` and mark it. `selected` is relative to `text`.
    pub fn set_marked(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>) {
        let range = range.unwrap_or_else(|| 0..utf16_len(&self.text));
        let (a, b) = (
            byte_at_utf16(&self.text, range.start),
            byte_at_utf16(&self.text, range.end),
        );
        let (a, b) = (a.min(b), b.max(a));
        let start_units = utf16_len(&self.text[..a]);
        self.text.replace_range(a..b, text);
        let len = utf16_len(&self.text);
        let sel = selected.map_or(utf16_len(text)..utf16_len(text), |s| s.start..s.end);
        self.selected = (start_units + sel.start).min(len)..(start_units + sel.end).min(len);
    }

    /// `replace_text_in_range`: the composition (or a plain insertion) is committed. Returns
    /// the text to send to the PTY and clears the preedit.
    pub fn commit(&mut self, text: &str) -> String {
        self.clear();
        text.to_owned()
    }

    /// `unmark_text` / cancel.
    pub fn clear(&mut self) {
        self.text.clear();
        self.selected = 0..0;
    }

    /// `text_for_range` (UTF-16 in, adjusted UTF-16 range out).
    pub fn text_for_range(&self, range: Range<usize>) -> (String, Range<usize>) {
        let a = byte_at_utf16(&self.text, range.start);
        let b = byte_at_utf16(&self.text, range.end).max(a);
        let s = self.text[a..b].to_owned();
        let start = utf16_len(&self.text[..a]);
        (s.clone(), start..start + utf16_len(&s))
    }

    /// Cells from the start of the preedit to UTF-16 offset `units`.
    pub fn cells_before(&self, units: usize) -> usize {
        cell_width(&self.text[..byte_at_utf16(&self.text, units)])
    }

    /// Anchor rectangle for `range` (UTF-16) given the cursor cell origin and cell size:
    /// `(x, y, w, h)` in the same coordinate space as the cursor.
    pub fn anchor(&self, range: Range<usize>, cursor: (f32, f32), cell: (f32, f32)) -> (f32, f32, f32, f32) {
        let x0 = self.cells_before(range.start) as f32 * cell.0;
        let x1 = (self.cells_before(range.end) as f32 * cell.0).max(x0 + cell.0);
        (cursor.0 + x0, cursor.1, x1 - x0, cell.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ime_marked_text() {
        let mut p = Preedit::default();
        assert_eq!(p.marked_range(), None);
        // Pinyin composition grows, then converts to CJK.
        p.set_marked(None, "zhong", None);
        assert_eq!(p.marked_range(), Some(0..5));
        assert_eq!(p.selected_range(), 5..5);
        p.set_marked(None, "中文", Some(0..2));
        assert_eq!(p.text(), "中文");
        assert_eq!(p.marked_range(), Some(0..2));
        assert_eq!(p.selected_range(), 0..2);
        assert_eq!(cell_width(p.text()), 4, "two wide cells each");
        // Candidate window anchors at the cursor cell, offset by preceding preedit cells.
        let cursor = (100.0, 32.0);
        assert_eq!(p.anchor(0..0, cursor, (8.0, 16.0)), (100.0, 32.0, 8.0, 16.0));
        assert_eq!(p.anchor(1..2, cursor, (8.0, 16.0)), (116.0, 32.0, 16.0, 16.0));
        assert_eq!(p.text_for_range(1..2), ("文".to_owned(), 1..2));
        // Partial replacement inside the composition.
        p.set_marked(Some(1..2), "字", None);
        assert_eq!(p.text(), "中字");
        assert_eq!(p.selected_range(), 2..2);
        // Commit sends the text and ends composition.
        assert_eq!(p.commit("中字"), "中字");
        assert!(!p.is_active());
        assert_eq!(p.marked_range(), None);
    }

    #[test]
    fn surrogate_pairs_count_as_two_units() {
        let mut p = Preedit::default();
        p.set_marked(None, "a😀b", None);
        assert_eq!(p.marked_range(), Some(0..4));
        assert_eq!(p.text_for_range(1..3).0, "😀");
    }
}
