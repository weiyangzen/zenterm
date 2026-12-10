//! A single-line text buffer with a caret, driven by key names (headless; the view maps
//! GPUI keystrokes onto it).

/// Outcome of a key press in a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyOutcome {
    /// The buffer or caret changed.
    Edited,
    /// Commit the field (Enter).
    Commit,
    /// Commit and move to the next field (Tab).
    Next,
    /// Discard the edit (Escape).
    Cancel,
    /// Not handled.
    Ignored,
}

/// Text plus a caret (byte offset on a char boundary).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineBuffer {
    text: String,
    caret: usize,
}

impl LineBuffer {
    /// A buffer holding `text`, caret at the end.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            caret: text.len(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Text before and after the caret.
    pub fn split(&self) -> (&str, &str) {
        self.text.split_at(self.caret)
    }

    /// Insert `s` at the caret; line breaks and other control characters are dropped.
    pub fn insert(&mut self, s: &str) {
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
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

    /// Apply a named key (`"left"`, `"backspace"`, …). `primary` is `true` when the
    /// platform's primary editing modifier is held (`Cmd` on macOS, `Ctrl` elsewhere);
    /// `allow_text` is `true` when modifiers allow inserting printable characters (AltGr-safe).
    pub fn key(&mut self, key: &str, typed: Option<&str>, primary: bool, allow_text: bool) -> KeyOutcome {
        match key {
            "enter" | "return" => return KeyOutcome::Commit,
            "escape" => return KeyOutcome::Cancel,
            "tab" => return KeyOutcome::Next,
            "left" if primary => self.caret = 0,
            "right" if primary => self.caret = self.text.len(),
            "home" => self.caret = 0,
            "end" => self.caret = self.text.len(),
            "left" => self.caret = self.prev(),
            "right" => self.caret = self.next(),
            "backspace" if primary => {
                self.text.drain(..self.caret);
                self.caret = 0;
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
    fn editing_keys() {
        let mut b = LineBuffer::new("ab");
        assert_eq!(b.key("x", Some("é"), false, true), KeyOutcome::Edited);
        assert_eq!(b.text(), "abé");
        b.key("left", None, false, true);
        b.key("left", None, false, true);
        b.key("backspace", None, false, true);
        assert_eq!(b.split(), ("", "bé"));
        b.key("delete", None, false, true);
        assert_eq!(b.text(), "é");
        b.key("right", None, true, false);
        b.insert("1\n2");
        assert_eq!(b.text(), "é12");
        b.key("backspace", None, true, false);
        assert_eq!(b.text(), "");
        assert_eq!(
            b.key("c", Some("c"), false, false),
            KeyOutcome::Ignored,
            "ctrl chords are not text"
        );
        assert_eq!(b.key("enter", None, false, true), KeyOutcome::Commit);
        assert_eq!(b.key("return", None, false, true), KeyOutcome::Commit);
        assert_eq!(b.key("tab", None, false, true), KeyOutcome::Next);
        assert_eq!(b.key("escape", None, false, true), KeyOutcome::Cancel);
    }
}
