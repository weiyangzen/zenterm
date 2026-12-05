//! [`QuickEdit`]: headless quick-edit state over an [`EditBuffer`] — a byte cursor, IME
//! marked range, line-aware motions and `Cmd+S` save with conflict reporting. The GPUI
//! preview pane renders it and forwards platform input through `EntityInputHandler`.
use std::ops::Range;
use std::sync::Arc;
use zenterm_file_preview::{EditBuffer, FsError};
use zenterm_fs::Vfs;

/// Outcome of a save, for the pane's status line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Written atomically.
    Saved,
    /// Nothing to write.
    Clean,
    /// Refused (read-only, external modification, I/O); the buffer stays dirty.
    Failed(String),
}

/// Quick-edit session for one file.
pub struct QuickEdit {
    buf: EditBuffer,
    cursor: usize,
    marked: Option<Range<usize>>,
    /// Starts of each line (byte offsets), rebuilt on edit.
    line_starts: Vec<usize>,
}

impl std::fmt::Debug for QuickEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuickEdit")
            .field("buf", &self.buf)
            .field("cursor", &self.cursor)
            .finish_non_exhaustive()
    }
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

impl QuickEdit {
    /// Open `path` for editing.
    pub fn open(vfs: Arc<dyn Vfs>, path: &str) -> Result<Self, FsError> {
        let buf = EditBuffer::open(vfs, path)?;
        let line_starts = line_starts(buf.text());
        Ok(Self {
            buf,
            cursor: 0,
            marked: None,
            line_starts,
        })
    }

    pub fn text(&self) -> &str {
        self.buf.text()
    }
    pub fn path(&self) -> &str {
        self.buf.path()
    }
    pub fn is_dirty(&self) -> bool {
        self.buf.is_dirty()
    }
    pub fn is_readonly(&self) -> bool {
        self.buf.is_readonly()
    }
    /// Cursor byte offset.
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    /// IME marked range (byte offsets).
    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }
    /// Number of lines.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }
    /// Byte range of line `i` (without the newline).
    pub fn line_range(&self, i: usize) -> Range<usize> {
        let text = self.text();
        let start = self.line_starts.get(i).copied().unwrap_or(text.len());
        let end = self
            .line_starts
            .get(i + 1)
            .map_or(text.len(), |&n| n.saturating_sub(1));
        start..end.max(start)
    }
    /// `(line, byte column)` of the cursor.
    pub fn cursor_line_col(&self) -> (usize, usize) {
        let line = self
            .line_starts
            .partition_point(|&s| s <= self.cursor)
            .saturating_sub(1);
        (line, self.cursor - self.line_starts[line])
    }

    fn clamp(&self, i: usize) -> usize {
        let t = self.text();
        let mut i = i.min(t.len());
        while !t.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    /// Replace `range` (default: the marked range, else the cursor) with `text`; the cursor
    /// lands after the insertion. Read-only buffers ignore edits.
    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        if self.is_readonly() {
            return;
        }
        let r = range
            .or_else(|| self.marked.clone())
            .unwrap_or(self.cursor..self.cursor);
        let (s, e) = (self.clamp(r.start), self.clamp(r.end));
        let (s, e) = (s.min(e), s.max(e));
        self.buf.replace(s..e, text);
        self.cursor = s + text.len();
        self.marked = None;
        self.line_starts = line_starts(self.buf.text());
    }

    /// IME composition: replace and mark the inserted text.
    pub fn replace_and_mark(&mut self, range: Option<Range<usize>>, text: &str) {
        let start = range
            .clone()
            .or_else(|| self.marked.clone())
            .map_or(self.cursor, |r| r.start.min(r.end));
        self.replace(range, text);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
    }

    /// Commit the composition.
    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Insert at the cursor.
    pub fn insert(&mut self, text: &str) {
        self.replace(None, text);
    }

    /// Newline keeping the current line's indentation.
    pub fn newline(&mut self) {
        let (line, _) = self.cursor_line_col();
        let r = self.line_range(line);
        let indent: String = self.text()[r]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        self.insert(&format!("\n{indent}"));
    }

    /// Delete the char before the cursor.
    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = self.prev_boundary(self.cursor);
        self.replace(Some(prev..self.cursor), "");
    }

    /// Delete the char after the cursor.
    pub fn delete_forward(&mut self) {
        let next = self.next_boundary(self.cursor);
        if next > self.cursor {
            let c = self.cursor;
            self.replace(Some(c..next), "");
            self.cursor = c;
        }
    }

    fn prev_boundary(&self, i: usize) -> usize {
        self.text()[..i].char_indices().next_back().map_or(0, |(j, _)| j)
    }
    fn next_boundary(&self, i: usize) -> usize {
        self.text()[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    pub fn move_left(&mut self) {
        self.cursor = self.prev_boundary(self.cursor);
    }
    pub fn move_right(&mut self) {
        self.cursor = self.next_boundary(self.cursor);
    }
    pub fn move_home(&mut self) {
        let (line, _) = self.cursor_line_col();
        self.cursor = self.line_starts[line];
    }
    pub fn move_end(&mut self) {
        let (line, _) = self.cursor_line_col();
        self.cursor = self.line_range(line).end;
    }
    /// Move `delta` lines keeping the byte column (clamped to the target line).
    pub fn move_vertical(&mut self, delta: isize) {
        let (line, col) = self.cursor_line_col();
        let target = (line as isize + delta).clamp(0, self.line_count() as isize - 1) as usize;
        let r = self.line_range(target);
        self.cursor = self.clamp((r.start + col).min(r.end));
    }
    /// Place the cursor at `(line, byte column)` (clamped).
    pub fn set_cursor_line_col(&mut self, line: usize, col: usize) {
        let line = line.min(self.line_count() - 1);
        let r = self.line_range(line);
        self.cursor = self.clamp((r.start + col).min(r.end));
    }

    /// `Cmd+S`: atomic, mtime-checked save.
    pub fn save(&mut self) -> SaveOutcome {
        if !self.is_dirty() {
            return SaveOutcome::Clean;
        }
        match self.buf.save() {
            Ok(()) => SaveOutcome::Saved,
            Err(FsError::Conflict) => {
                SaveOutcome::Failed("File changed on disk — reload or overwrite".into())
            }
            Err(FsError::ReadOnly) => SaveOutcome::Failed("File is read-only".into()),
            Err(e) => SaveOutcome::Failed(format!("Save failed: {e}")),
        }
    }

    // ---- UTF-16 bridging for the platform input handler -------------------------------

    /// UTF-16 offset → byte offset.
    pub fn offset_from_utf16(&self, u16off: usize) -> usize {
        let mut units = 0;
        for (i, ch) in self.text().char_indices() {
            if units >= u16off {
                return i;
            }
            units += ch.len_utf16();
        }
        self.text().len()
    }
    /// Byte offset → UTF-16 offset.
    pub fn offset_to_utf16(&self, off: usize) -> usize {
        self.text()[..self.clamp(off)].chars().map(char::len_utf16).sum()
    }
    /// UTF-16 range → byte range.
    pub fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(r.start)..self.offset_from_utf16(r.end)
    }
    /// Byte range → UTF-16 range.
    pub fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(r.start)..self.offset_to_utf16(r.end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::MemVfs;

    fn session(text: &str) -> (Arc<MemVfs>, QuickEdit) {
        let v = MemVfs::new();
        v.add_file("/p/a.rs", text, 100);
        let q = QuickEdit::open(v.clone(), "/p/a.rs").unwrap();
        (v, q)
    }

    #[test]
    fn quick_edit_dirty_and_save() {
        let (v, mut q) = session("fn main() {\n    run();\n}\n");
        assert!(!q.is_dirty());
        assert_eq!(q.save(), SaveOutcome::Clean);
        q.set_cursor_line_col(1, 10);
        q.newline();
        q.insert("log();");
        assert!(q.is_dirty(), "edit marks the buffer dirty");
        assert_eq!(q.text(), "fn main() {\n    run();\n    log();\n}\n");
        assert_eq!(q.cursor_line_col(), (2, 10));
        assert_eq!(q.save(), SaveOutcome::Saved);
        assert!(!q.is_dirty(), "Cmd+S clears the dirty dot");
        assert_eq!(v.contents("/p/a.rs").unwrap(), q.text().as_bytes());
        // An external write makes the next save a reported conflict, never a clobber.
        v.write_file_atomic("/p/a.rs", b"external", None).unwrap();
        v.write_file_atomic("/p/a.rs", b"external2", None).unwrap();
        q.insert("x");
        assert!(matches!(q.save(), SaveOutcome::Failed(m) if m.contains("changed on disk")));
        assert!(q.is_dirty());
        assert_eq!(v.contents("/p/a.rs").unwrap(), b"external2");
    }

    #[test]
    fn motions_backspace_and_ime() {
        let (_v, mut q) = session("ab\nçd\n");
        q.move_vertical(1);
        q.move_end();
        assert_eq!(q.cursor_line_col(), (1, 3));
        q.backspace();
        assert_eq!(q.text(), "ab\nç\n");
        q.move_left();
        q.delete_forward();
        assert_eq!(q.text(), "ab\n\n");
        q.move_vertical(-1);
        q.move_home();
        q.replace_and_mark(None, "に");
        assert_eq!(q.marked(), Some(0..3));
        q.replace_and_mark(None, "日本");
        assert_eq!(q.text(), "日本ab\n\n");
        q.unmark();
        assert_eq!(q.offset_to_utf16(6), 2);
        assert_eq!(q.offset_from_utf16(2), 6);
        assert_eq!(q.range_to_utf16(&(0..6)), 0..2);
        assert_eq!(q.line_count(), 3);
    }
}
