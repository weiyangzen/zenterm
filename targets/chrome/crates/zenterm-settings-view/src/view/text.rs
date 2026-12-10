//! A multi-line text buffer with a caret for the Paste bash box (headless; the view maps GPUI
//! keystrokes onto it).

use super::input::KeyOutcome;

/// Largest text the box holds (the importer itself stops at 256 KiB with a lint error).
const MAX_BYTES: usize = 1024 * 1024;

/// Text plus a caret (byte offset on a char boundary).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextBuffer {
    text: String,
    caret: usize,
}

impl TextBuffer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.caret = 0;
    }

    /// `(line, column in chars)` of the caret, both 0-based.
    pub fn caret_pos(&self) -> (usize, usize) {
        let before = &self.text[..self.caret];
        let line = before.matches('\n').count();
        let col = before.rsplit('\n').next().unwrap_or("").chars().count();
        (line, col)
    }

    /// Insert at the caret: `\r\n` / `\r` become `\n`; other control characters except `\t` are
    /// dropped. Text beyond 1 MiB is cut.
    pub fn insert(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        let mut clean: String = s
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();
        let room = MAX_BYTES.saturating_sub(self.text.len());
        if clean.len() > room {
            let mut cut = room;
            while !clean.is_char_boundary(cut) {
                cut -= 1;
            }
            clean.truncate(cut);
        }
        self.text.insert_str(self.caret, &clean);
        self.caret += clean.len();
    }

    fn prev(&self) -> usize {
        self.text[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self) -> usize {
        self.text[self.caret..]
            .chars()
            .next()
            .map_or(self.caret, |c| self.caret + c.len_utf8())
    }

    fn line_start(&self) -> usize {
        self.text[..self.caret].rfind('\n').map_or(0, |i| i + 1)
    }

    fn line_end(&self) -> usize {
        self.text[self.caret..]
            .find('\n')
            .map_or(self.text.len(), |i| self.caret + i)
    }

    /// Byte offset of (`line`, `col`) clamped to the text.
    fn offset(&self, line: usize, col: usize) -> usize {
        let mut start = 0;
        for _ in 0..line {
            match self.text[start..].find('\n') {
                Some(i) => start += i + 1,
                None => return self.text.len(),
            }
        }
        let end = self.text[start..]
            .find('\n')
            .map_or(self.text.len(), |i| start + i);
        self.text[start..end]
            .char_indices()
            .nth(col)
            .map_or(end, |(i, _)| start + i)
    }

    /// Apply a named key. `Enter` inserts a newline; `Cmd+Enter` (macOS) / `Ctrl+Enter`
    /// (Linux, Windows) asks to commit (import); `Escape` cancels (leave the box).
    /// `allow_text` is `true` when modifiers permit printable text insertion (AltGr-safe).
    pub fn key(&mut self, key: &str, typed: Option<&str>, primary: bool, allow_text: bool) -> KeyOutcome {
        match key {
            "enter" | "return" if primary => return KeyOutcome::Commit,
            "escape" => return KeyOutcome::Cancel,
            "enter" | "return" => self.insert("\n"),
            "tab" => self.insert("\t"),
            "left" if primary => self.caret = self.line_start(),
            "right" if primary => self.caret = self.line_end(),
            "up" if primary => self.caret = 0,
            "down" if primary => self.caret = self.text.len(),
            "home" => self.caret = self.line_start(),
            "end" => self.caret = self.line_end(),
            "left" => self.caret = self.prev(),
            "right" => self.caret = self.next(),
            "up" | "down" => {
                let (line, col) = self.caret_pos();
                self.caret = match key {
                    "up" if line == 0 => 0,
                    "up" => self.offset(line - 1, col),
                    _ => {
                        let o = self.offset(line + 1, col);
                        if self.text[self.caret..].contains('\n') {
                            o
                        } else {
                            self.text.len()
                        }
                    }
                };
            }
            "backspace" if primary => {
                let start = self.line_start();
                self.text.drain(start..self.caret);
                self.caret = start;
            }
            "backspace" => {
                let p = self.prev();
                self.text.drain(p..self.caret);
                self.caret = p;
            }
            "delete" => {
                let n = self.next();
                self.text.drain(self.caret..n);
            }
            _ => match typed {
                Some(t) if allow_text && !t.is_empty() => self.insert(t),
                _ => return KeyOutcome::Ignored,
            },
        }
        KeyOutcome::Edited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_line_editing() {
        let mut b = TextBuffer::default();
        b.insert("export A=1\r\nexport B=2\rC=3\u{7}");
        assert_eq!(b.text(), "export A=1\nexport B=2\nC=3");
        assert_eq!(b.caret_pos(), (2, 3));
        b.key("up", None, false, true);
        assert_eq!(b.caret_pos(), (1, 3));
        b.key("backspace", None, true, false);
        assert_eq!(b.text(), "export A=1\nort B=2\nC=3");
        b.key("x", Some("exp"), false, true);
        assert_eq!(b.text(), "export A=1\nexport B=2\nC=3");
        b.key("end", None, false, true);
        assert_eq!(b.key("enter", None, false, true), KeyOutcome::Edited);
        b.key("x", Some("D=4"), false, true);
        assert_eq!(b.text(), "export A=1\nexport B=2\nD=4\nC=3");
        b.key("down", None, false, true);
        assert_eq!(b.caret_pos(), (3, 3));
        b.key("down", None, false, true);
        assert_eq!(b.caret_pos(), (3, 3), "last line: to the end");
        b.key("up", None, true, false);
        assert_eq!(b.caret_pos(), (0, 0));
        assert_eq!(b.key("enter", None, true, false), KeyOutcome::Commit);
        assert_eq!(b.key("return", None, true, false), KeyOutcome::Commit);
        assert_eq!(b.key("escape", None, false, true), KeyOutcome::Cancel);
        assert_eq!(b.key("c", Some("c"), false, false), KeyOutcome::Ignored);
        b.clear();
        assert!(b.is_empty());
    }
}
