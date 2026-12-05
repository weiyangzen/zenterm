//! Prompt-marker index that follows its lines as output scrolls them into history.
//!
//! `alacritty_terminal` exposes no "lines scrolled" counter, and once the scrollback is full
//! `history_size` stops growing. Grid rows, however, are rotated in place and keep their cell
//! allocation for their whole life (they are only reset when recycled), so the address of a
//! row's cell buffer is a stable identity. While marks exist, after every bounded segment of
//! input the index looks for the previous top-of-screen row (the *sentinel*) in history:
//! its distance is exactly the number of lines scrolled. Marks are stored against the running
//! total and resolved to grid lines on query. This is a UI hint (gutter ticks, prompt jumps),
//! never a security decision; under adversarial input marks may be dropped, never invented.

use std::collections::{HashMap, VecDeque};

use alacritty_terminal::Term;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Cell;

use crate::types::PromptMark;

/// Most marks retained (oldest dropped first).
pub const MAX_MARKS: usize = 4096;

#[derive(Clone, Copy, Debug)]
struct Mark {
    /// `scrolled + line` at record time.
    abs: i64,
    kind: PromptMark,
    /// Cell-buffer address of the marked row (identity for re-resolution after resize).
    row: usize,
}

/// See the module docs.
#[derive(Debug, Default)]
pub(crate) struct PromptIndex {
    marks: VecDeque<Mark>,
    /// Lines scrolled off the top of the primary screen since tracking started.
    scrolled: i64,
    /// Row identity of the primary screen's top line at the last check.
    sentinel: Option<usize>,
    /// A resize happened while the alternate screen was active.
    needs_resolve: bool,
}

fn row_id(grid: &Grid<Cell>, line: i32) -> usize {
    std::ptr::from_ref(&grid[Line(line)][Column(0)]).addr()
}

fn on_primary<T>(term: &Term<T>) -> bool {
    !term.mode().contains(TermMode::ALT_SCREEN)
}

impl PromptIndex {
    /// `true` while marks exist (the caller must then feed in bounded segments and call
    /// [`Self::track`] after each).
    pub(crate) fn is_tracking(&self) -> bool {
        !self.marks.is_empty()
    }

    /// Update the scroll total after the VT core consumed a segment.
    pub(crate) fn track<T>(&mut self, term: &Term<T>) {
        if self.marks.is_empty() {
            self.sentinel = None;
            return;
        }
        if !on_primary(term) {
            return;
        }
        if self.needs_resolve {
            self.resolve(term);
            return;
        }
        let grid = term.grid();
        let top = row_id(grid, 0);
        let Some(sentinel) = self.sentinel.replace(top) else {
            return;
        };
        if sentinel == top {
            return;
        }
        let history = grid.history_size() as i32;
        let up = (1..=history).find(|&l| row_id(grid, -l) == sentinel);
        let delta = match up {
            Some(l) => i64::from(l),
            None => match (1..grid.screen_lines() as i32).find(|&l| row_id(grid, l) == sentinel) {
                Some(l) => -i64::from(l),
                None => {
                    tracing::debug!("prompt marks lost track of scrolling; dropping them");
                    self.marks.clear();
                    self.sentinel = None;
                    return;
                }
            },
        };
        self.scrolled += delta;
        let oldest = self.scrolled - i64::from(history);
        while self.marks.front().is_some_and(|m| m.abs < oldest) {
            self.marks.pop_front();
        }
    }

    /// Record `kind` at the cursor line (ignored on the alternate screen).
    pub(crate) fn record<T>(&mut self, term: &Term<T>, kind: PromptMark) {
        if !on_primary(term) {
            return;
        }
        let grid = term.grid();
        if self.sentinel.is_none() || self.marks.is_empty() {
            self.sentinel = Some(row_id(grid, 0));
        }
        let line = grid.cursor.point.line.0;
        let abs = self.scrolled + i64::from(line);
        if self.marks.back().is_some_and(|m| m.abs == abs && m.kind == kind) {
            return;
        }
        if self.marks.len() == MAX_MARKS {
            self.marks.pop_front();
        }
        self.marks.push_back(Mark {
            abs,
            kind,
            row: row_id(grid, line),
        });
    }

    /// Re-anchor marks after a resize (reflow moves rows between lines).
    pub(crate) fn on_resize<T>(&mut self, term: &Term<T>) {
        if self.marks.is_empty() {
            return;
        }
        if on_primary(term) {
            self.resolve(term);
        } else {
            self.needs_resolve = true;
        }
    }

    fn resolve<T>(&mut self, term: &Term<T>) {
        self.needs_resolve = false;
        let grid = term.grid();
        let top = -(grid.history_size() as i32);
        let bottom = grid.screen_lines() as i32;
        let by_id: HashMap<usize, i32> = (top..bottom).map(|l| (row_id(grid, l), l)).collect();
        let scrolled = self.scrolled;
        for mark in &mut self.marks {
            let line = match by_id.get(&mark.row) {
                Some(&line) => line,
                // The row was reallocated (columns grew): keep the old line, clamped.
                None => i32::try_from(mark.abs - scrolled)
                    .unwrap_or(top)
                    .clamp(top, bottom - 1),
            };
            mark.abs = scrolled + i64::from(line);
            mark.row = row_id(grid, line);
        }
        let mut last = i64::MIN;
        self.marks.retain(|m| {
            let keep = m.abs >= last;
            last = last.max(m.abs);
            keep
        });
        self.sentinel = Some(row_id(grid, 0));
    }

    /// Marks as `(grid line, mark)`; negative lines are in scrollback. Empty while the
    /// alternate screen is shown (marks belong to the primary screen).
    pub(crate) fn marks<T>(&self, term: &Term<T>) -> Vec<(i32, PromptMark)> {
        if !on_primary(term) || self.needs_resolve {
            return Vec::new();
        }
        let grid = term.grid();
        let top = -(grid.history_size() as i64);
        let bottom = grid.screen_lines() as i64;
        self.marks
            .iter()
            .filter_map(|m| {
                let line = m.abs - self.scrolled;
                (top..bottom).contains(&line).then_some((line as i32, m.kind))
            })
            .collect()
    }
}
