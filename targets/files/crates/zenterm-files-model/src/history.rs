//! Bounded back/forward navigation history.
use zenterm_view_api::ConnectionRef;

/// A location: connection plus normalized absolute path.
pub type Location = (ConnectionRef, String);

/// Maximum remembered locations in each direction.
pub const HISTORY_LIMIT: usize = 128;

/// Browser-style history: visiting a new location clears the forward stack.
#[derive(Debug, Default, Clone)]
pub(crate) struct History {
    back: Vec<Location>,
    forward: Vec<Location>,
}

impl History {
    /// Record that we are leaving `from` for a new location.
    pub fn visit(&mut self, from: Location) {
        if self.back.last() != Some(&from) {
            self.back.push(from);
            if self.back.len() > HISTORY_LIMIT {
                self.back.remove(0);
            }
        }
        self.forward.clear();
    }

    /// Step back from `current`; returns the location to go to.
    pub fn back(&mut self, current: Location) -> Option<Location> {
        let to = self.back.pop()?;
        self.forward.push(current);
        Some(to)
    }

    /// Step forward from `current`; returns the location to go to.
    pub fn forward(&mut self, current: Location) -> Option<Location> {
        let to = self.forward.pop()?;
        self.back.push(current);
        Some(to)
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(p: &str) -> Location {
        (ConnectionRef::Local, p.into())
    }

    #[test]
    fn back_forward_and_truncation() {
        let mut h = History::default();
        assert!(h.back(l("/a")).is_none());
        h.visit(l("/a"));
        h.visit(l("/b"));
        assert_eq!(h.back(l("/c")), Some(l("/b")));
        assert!(h.can_forward());
        assert_eq!(h.forward(l("/b")), Some(l("/c")));
        assert_eq!(h.back(l("/c")), Some(l("/b")));
        h.visit(l("/b"));
        assert!(!h.can_forward(), "visiting clears forward");
        assert!(h.can_back());
    }

    #[test]
    fn bounded_and_deduped() {
        let mut h = History::default();
        h.visit(l("/x"));
        h.visit(l("/x"));
        assert_eq!(h.back.len(), 1);
        for i in 0..(HISTORY_LIMIT + 10) {
            h.visit(l(&format!("/{i}")));
        }
        assert_eq!(h.back.len(), HISTORY_LIMIT);
    }
}
