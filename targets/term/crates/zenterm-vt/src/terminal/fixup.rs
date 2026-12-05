//! Conformance repairs ([`CoreFix`]) applied right after the VT core executed the sequence
//! the sanitizer flagged. Found by the term leaf's VT conformance vectors:
//!
//! * `CSI 1 J` with the cursor on row 1 left row 0 intact (alacritty_terminal 0.26 only
//!   clears the rows above the cursor when the cursor is below row 1).
//! * `CSI ? 6 l` did not home the cursor (DEC STD 070 / xterm move the cursor to the home
//!   position whenever DECOM is set *or* reset).

use alacritty_terminal::Term;
use alacritty_terminal::index::Line;
use alacritty_terminal::vte::ansi::{Color, Handler};

use super::dirty::DirtyRows;
use super::listener::VtListener;
use crate::sanitizer::{CoreFix, SignalSink};
use crate::types::TermSignal;

/// Sanitizer sink collecting positioned signals and repairs.
pub(super) struct Positioned<'a> {
    pub(super) signals: &'a mut Vec<(usize, TermSignal)>,
    pub(super) fixes: &'a mut Vec<(usize, CoreFix)>,
}

impl SignalSink for Positioned<'_> {
    fn emit(&mut self, at: usize, signal: TermSignal) {
        self.signals.push((at, signal));
    }

    fn fix(&mut self, at: usize, fix: CoreFix) {
        self.fixes.push((at, fix));
    }
}

/// Apply `fix` to the core state (the flagged sequence has just been executed).
pub(super) fn apply(term: &mut Term<VtListener>, dirty: &mut DirtyRows, fix: CoreFix) {
    match fix {
        CoreFix::EraseAbove => {
            // Rows >= 2 were handled by the core; only the row-1 case misses row 0.
            if term.grid().cursor.point.line == Line(1) {
                term.grid_mut().reset_region::<Color, _>(..Line(1));
                dirty.mark(term.grid().display_offset());
            }
        }
        CoreFix::OriginReset => term.goto(0, 0),
    }
}
