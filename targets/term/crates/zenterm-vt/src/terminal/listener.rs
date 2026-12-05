//! Event sink handed to `alacritty_terminal::Term`.

use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener};
use parking_lot::Mutex;

/// Upper bound on buffered PTY replies between two drains.
pub const MAX_REPLY_BYTES: usize = 64 * 1024;

#[derive(Debug, Default)]
struct Inbox {
    replies: Vec<u8>,
    bell: bool,
}

/// Collects the VT core's PTY replies (DA, DSR cursor position, DECRQM, …) and bells.
///
/// Clipboard loads/stores, colour queries and text-area-size requests are dropped on the floor:
/// the sanitizer already strips the sequences that cause them, so this is defense in depth.
#[derive(Clone, Debug, Default)]
pub struct VtListener {
    inbox: Arc<Mutex<Inbox>>,
}

impl VtListener {
    /// Drain buffered replies destined for the PTY.
    pub(crate) fn take_replies(&self) -> Vec<u8> {
        std::mem::take(&mut self.inbox.lock().replies)
    }

    /// `true` (once) if the bell rang since the last call.
    pub(crate) fn take_bell(&self) -> bool {
        std::mem::take(&mut self.inbox.lock().bell)
    }
}

impl EventListener for VtListener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => {
                let mut inbox = self.inbox.lock();
                if inbox.replies.len() + text.len() <= MAX_REPLY_BYTES {
                    inbox.replies.extend_from_slice(text.as_bytes());
                } else {
                    tracing::warn!("PTY reply buffer full; dropping reply");
                }
            }
            Event::Bell => self.inbox.lock().bell = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_and_bounds_replies() {
        let l = VtListener::default();
        l.send_event(Event::PtyWrite("\x1b[1;1R".into()));
        l.send_event(Event::Bell);
        l.send_event(Event::ClipboardStore(
            alacritty_terminal::term::ClipboardType::Clipboard,
            "x".into(),
        ));
        assert_eq!(l.take_replies(), b"\x1b[1;1R");
        assert!(l.take_bell());
        assert!(!l.take_bell());
        l.send_event(Event::PtyWrite("x".repeat(MAX_REPLY_BYTES + 1)));
        assert!(l.take_replies().is_empty());
    }
}
