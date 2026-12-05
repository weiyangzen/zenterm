//! `Cmd+F` search pill state: a regex over scrollback + screen with next/prev navigation.
use zenterm_vt::Terminal;

/// One match: grid line (scrollback negative, 0 = top of screen) and columns `start..end`.
pub type Match = (i32, usize, usize);

/// Search pill model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchState {
    open: bool,
    query: String,
    matches: Vec<Match>,
    current: Option<usize>,
    invalid: bool,
}

impl SearchState {
    /// The pill is visible.
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Show the pill (keeps the previous query, like most terminals).
    pub fn open(&mut self) {
        self.open = true;
    }
    /// Hide the pill and drop highlights.
    pub fn close(&mut self) {
        self.open = false;
        self.matches.clear();
        self.current = None;
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    /// The regex failed to compile.
    pub fn is_invalid(&self) -> bool {
        self.invalid
    }
    pub fn matches(&self) -> &[Match] {
        &self.matches
    }
    /// Index of the focused match.
    pub fn current(&self) -> Option<usize> {
        self.current
    }
    /// The focused match.
    pub fn current_match(&self) -> Option<Match> {
        self.current.and_then(|i| self.matches.get(i).copied())
    }

    /// Replace the query and re-run it; focuses the match nearest the bottom (newest).
    pub fn set_query(&mut self, query: &str, term: &Terminal) {
        self.query = query.to_owned();
        self.refresh(term);
        self.current = self.matches.len().checked_sub(1);
    }

    /// Append typed text to the query.
    pub fn push_str(&mut self, s: &str, term: &Terminal) {
        let q = format!("{}{s}", self.query);
        self.set_query(&q, term);
    }

    /// Delete the last query character.
    pub fn backspace(&mut self, term: &Terminal) {
        let mut q = self.query.clone();
        q.pop();
        self.set_query(&q, term);
    }

    /// Re-run the current query against fresh content, keeping the focused index in range.
    pub fn refresh(&mut self, term: &Terminal) {
        self.invalid = false;
        self.matches = if self.query.is_empty() {
            Vec::new()
        } else {
            match term.search(&self.query) {
                Ok(m) => m,
                Err(_) => {
                    self.invalid = true;
                    Vec::new()
                }
            }
        };
        self.current = match (self.current, self.matches.len()) {
            (_, 0) => None,
            (Some(i), n) => Some(i.min(n - 1)),
            (None, n) => Some(n - 1),
        };
    }

    /// Focus the next older match (wraps). Returns the new focus.
    pub fn prev_match(&mut self) -> Option<Match> {
        let n = self.matches.len();
        self.current = self.current.map(|i| (i + n - 1) % n.max(1));
        self.current_match()
    }

    /// Focus the next newer match (wraps). Returns the new focus.
    pub fn next_match(&mut self) -> Option<Match> {
        let n = self.matches.len();
        self.current = self.current.map(|i| (i + 1) % n.max(1));
        self.current_match()
    }

    /// Pill counter text, e.g. `3/12`, `0/0`, or `—` for an invalid regex.
    pub fn counter(&self) -> String {
        if self.invalid {
            return "regex?".to_owned();
        }
        match self.current {
            Some(i) => format!("{}/{}", i + 1, self.matches.len()),
            None => format!("0/{}", self.matches.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_vt::SanitizerPolicy;

    #[test]
    fn regex_search_next_prev() {
        let mut term = Terminal::new(5, 40, 100, SanitizerPolicy::default());
        term.advance(b"cargo build\r\nerror: x\r\nwarning\r\nerror: y\r\n");
        let mut s = SearchState::default();
        s.open();
        s.set_query("err(or)?", &term);
        assert_eq!(s.matches().len(), 2);
        assert_eq!(s.current_match(), Some((3, 0, 5)), "newest first");
        assert_eq!(s.counter(), "2/2");
        assert_eq!(s.prev_match(), Some((1, 0, 5)));
        assert_eq!(s.prev_match(), Some((3, 0, 5)), "wraps");
        assert_eq!(s.next_match(), Some((1, 0, 5)));
        s.set_query("(", &term);
        assert!(s.is_invalid());
        assert_eq!(s.counter(), "regex?");
        s.set_query("", &term);
        assert_eq!(s.next_match(), None);
        s.close();
        assert!(!s.is_open() && s.matches().is_empty());
    }
}
