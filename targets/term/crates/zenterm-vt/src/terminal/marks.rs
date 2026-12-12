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

use super::text;
use crate::types::PromptMark;

/// Most marks retained (oldest dropped first).
pub const MAX_MARKS: usize = 4096;

#[derive(Clone, Copy, Debug)]
struct Mark {
    /// `scrolled + line` at record time.
    abs: i64,
    kind: PromptMark,
    /// Cell-buffer address of the marked row (identity for row-only resizes and scroll tracking).
    row: usize,
}

#[derive(Debug)]
struct MarkSnapshot {
    old_line: i32,
    text: String,
}

/// Primary-grid positions and row text captured right before [`alacritty_terminal::Term::resize`].
///
/// Column resizes may reallocate every row's `Vec<Cell>`, allowing the system allocator (notably
/// glibc `malloc`) to reuse a freed row buffer address for a completely different row (pointer
/// ABA). Capturing trimmed text lets [`PromptIndex::on_resize`] verify matches by content instead
/// of trusting raw addresses across column changes.
#[derive(Debug)]
pub(crate) struct ResizeSnapshot {
    old_cols: usize,
    old_history: i32,
    entries: Vec<MarkSnapshot>,
}

/// See the module docs.
#[derive(Debug, Default)]
pub(crate) struct PromptIndex {
    marks: VecDeque<Mark>,
    /// Lines scrolled off the top of the primary screen since tracking started.
    scrolled: i64,
    /// Row identity of the primary screen's top line at the last check.
    sentinel: Option<usize>,
    /// Last observed column width of the primary grid (used if a resize occurs on alt screen).
    primary_cols: usize,
    /// A resize happened while the alternate screen was active.
    needs_resolve: bool,
}

fn row_id(grid: &Grid<Cell>, line: i32) -> usize {
    std::ptr::from_ref(&grid[Line(line)][Column(0)]).addr()
}

fn trimmed_row_text(grid: &Grid<Cell>, line: i32, buf: &mut String) -> String {
    buf.clear();
    text::row_text(grid, Line(line), buf, None);
    buf.trim_end_matches(' ').to_owned()
}

fn prefix_reflow_match(old: &str, cand: &str, old_cols: usize, new_cols: usize) -> bool {
    if cand.is_empty() || old.is_empty() {
        return false;
    }
    if new_cols < old_cols {
        let min_chars = new_cols.saturating_sub(1).max(1);
        old.starts_with(cand) && cand.chars().count() >= min_chars
    } else {
        let min_chars = old_cols.saturating_sub(1).max(1);
        cand.starts_with(old) && old.chars().count() >= min_chars
    }
}

fn pick_nearest_line(
    min_line: i32,
    top: i32,
    bottom: i32,
    expected: i32,
    preferred: Option<i32>,
    row_texts: &[String],
    mut predicate: impl FnMut(&str) -> bool,
) -> Option<i32> {
    let mut best: Option<(u32, bool, i32)> = None;
    for line in min_line..bottom {
        let cand = &row_texts[(line - top) as usize];
        if !predicate(cand) {
            continue;
        }
        let dist = line.abs_diff(expected);
        let not_preferred = preferred != Some(line);
        let key = (dist, not_preferred, line);
        if best.is_none_or(|cur| key < cur) {
            best = Some(key);
        }
    }
    best.map(|(_, _, line)| line)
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
            self.resolve(term, None);
            return;
        }
        let grid = term.grid();
        self.primary_cols = grid.columns();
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
        self.primary_cols = grid.columns();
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

    /// Snapshot primary-grid lines and trimmed text immediately before resizing `term`.
    pub(crate) fn before_resize<T>(&self, term: &Term<T>) -> Option<ResizeSnapshot> {
        if self.marks.is_empty() || !on_primary(term) || self.needs_resolve {
            return None;
        }
        let grid = term.grid();
        let old_cols = grid.columns();
        let old_rows = grid.screen_lines() as i32;
        let old_history = grid.history_size() as i32;
        let top = -old_history;
        let mut buf = String::with_capacity(old_cols);
        let entries = self
            .marks
            .iter()
            .map(|mark| {
                let rel = mark.abs - self.scrolled;
                let in_bounds = rel >= i64::from(top) && rel < i64::from(old_rows);
                let old_line = i32::try_from(rel)
                    .unwrap_or(if rel < 0 { top } else { old_rows - 1 })
                    .clamp(top, old_rows - 1);
                let text = if in_bounds {
                    trimmed_row_text(grid, old_line, &mut buf)
                } else {
                    String::new()
                };
                MarkSnapshot { old_line, text }
            })
            .collect();
        Some(ResizeSnapshot {
            old_cols,
            old_history,
            entries,
        })
    }

    /// Re-anchor marks after a resize (reflow moves rows between lines).
    pub(crate) fn on_resize<T>(&mut self, term: &Term<T>, snapshot: Option<ResizeSnapshot>) {
        if self.marks.is_empty() {
            return;
        }
        if on_primary(term) {
            self.resolve(term, snapshot);
        } else {
            self.needs_resolve = true;
        }
    }

    fn resolve<T>(&mut self, term: &Term<T>, snapshot: Option<ResizeSnapshot>) {
        self.needs_resolve = false;
        let grid = term.grid();
        let new_cols = grid.columns();
        let new_history = grid.history_size() as i32;
        let top = -new_history;
        let bottom = grid.screen_lines() as i32;
        let by_id: HashMap<usize, i32> = (top..bottom).map(|l| (row_id(grid, l), l)).collect();
        let scrolled = self.scrolled;

        match snapshot {
            Some(snap) if snap.old_cols != new_cols && snap.entries.len() == self.marks.len() => {
                // Columns changed: row Vec<Cell> buffers may have been reallocated with reused
                // addresses, so anchor strictly by trimmed text rather than raw row pointers.
                let mut buf = String::with_capacity(new_cols);
                let row_texts: Vec<String> = (top..bottom)
                    .map(|l| trimmed_row_text(grid, l, &mut buf))
                    .collect();
                let history_delta = snap.old_history - new_history;
                let mut prev: Option<(i32, i32)> = None;
                for (mark, entry) in self.marks.iter_mut().zip(&snap.entries) {
                    let line = if let Some((prev_old, prev_new)) =
                        prev.filter(|&(po, _)| po == entry.old_line)
                    {
                        let _ = prev_old;
                        prev_new
                    } else {
                        let min_line = prev.map_or(top, |(_, pn)| (pn + 1).min(bottom - 1));
                        let expected = entry
                            .old_line
                            .saturating_add(history_delta)
                            .clamp(min_line, bottom - 1);
                        let preferred = by_id.get(&mark.row).copied();
                        if entry.text.is_empty() {
                            expected
                        } else {
                            pick_nearest_line(min_line, top, bottom, expected, preferred, &row_texts, |c| {
                                c == entry.text
                            })
                            .or_else(|| {
                                pick_nearest_line(
                                    min_line,
                                    top,
                                    bottom,
                                    expected,
                                    preferred,
                                    &row_texts,
                                    |c| prefix_reflow_match(&entry.text, c, snap.old_cols, new_cols),
                                )
                            })
                            .unwrap_or_else(|| entry.old_line.clamp(min_line, bottom - 1))
                        }
                    };
                    prev = Some((entry.old_line, line));
                    mark.abs = scrolled + i64::from(line);
                    mark.row = row_id(grid, line);
                }
            }
            Some(_) => {
                // Row-only resize: alacritty rotates row allocations in place without reallocating.
                for mark in &mut self.marks {
                    let line = match by_id.get(&mark.row) {
                        Some(&line) => line,
                        None => i32::try_from(mark.abs - scrolled)
                            .unwrap_or(top)
                            .clamp(top, bottom - 1),
                    };
                    mark.abs = scrolled + i64::from(line);
                    mark.row = row_id(grid, line);
                }
            }
            None => {
                // Resize occurred while the alternate screen was active (no primary snapshot).
                // Only trust row buffer addresses if the primary column width stayed unchanged.
                let trust_ids = self.primary_cols == new_cols;
                for mark in &mut self.marks {
                    let line = match trust_ids.then(|| by_id.get(&mark.row).copied()).flatten() {
                        Some(line) => line,
                        None => i32::try_from(mark.abs - scrolled)
                            .unwrap_or(top)
                            .clamp(top, bottom - 1),
                    };
                    mark.abs = scrolled + i64::from(line);
                    mark.row = row_id(grid, line);
                }
            }
        }
        let mut last = i64::MIN;
        self.marks.retain(|m| {
            let keep = m.abs >= last;
            last = last.max(m.abs);
            keep
        });
        self.primary_cols = new_cols;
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
