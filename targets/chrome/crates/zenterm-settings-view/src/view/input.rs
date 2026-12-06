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

    /// Apply a named key (`"left"`, `"backspace"`, …) with the platform modifier state.
    /// `typed` is the character the key produced, if any.
    pub fn key(&mut self, key: &str, typed: Option<&str>, cmd: bool, ctrl: bool) -> KeyOutcome {
        match key {
            "enter" => return KeyOutcome::Commit,
            "escape" => return KeyOutcome::Cancel,
            "tab" => return KeyOutcome::Next,
            "left" if cmd => self.caret = 0,
            "right" if cmd => self.caret = self.text.len(),
            "home" => self.caret = 0,
            "end" => self.caret = self.text.len(),
            "left" => self.caret = self.prev(),
            "right" => self.caret = self.next(),
            "backspace" if cmd => {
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
                Some(t) if !cmd && !ctrl && !t.is_empty() => self.insert(t),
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
        assert_eq!(b.key("x", Some("é"), false, false), KeyOutcome::Edited);
        assert_eq!(b.text(), "abé");
        b.key("left", None, false, false);
        b.key("left", None, false, false);
        b.key("backspace", None, false, false);
        assert_eq!(b.split(), ("", "bé"));
        b.key("delete", None, false, false);
        assert_eq!(b.text(), "é");
        b.key("right", None, true, false);
        b.insert("1\n2");
        assert_eq!(b.text(), "é12");
        b.key("backspace", None, true, false);
        assert_eq!(b.text(), "");
        assert_eq!(
            b.key("c", Some("c"), false, true),
            KeyOutcome::Ignored,
            "ctrl chords are not text"
        );
        assert_eq!(b.key("enter", None, false, false), KeyOutcome::Commit);
        assert_eq!(b.key("tab", None, false, false), KeyOutcome::Next);
        assert_eq!(b.key("escape", None, false, false), KeyOutcome::Cancel);
    }
}
