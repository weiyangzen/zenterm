//! [`Terminal`]: `alacritty_terminal::Term` + `vte` processor behind the [`Sanitizer`].

mod dirty;
mod fixup;
mod listener;
mod marks;
mod text;

use alacritty_terminal::Term;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, TermDamage, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use zenterm_view_api::ShellState;

pub use listener::{MAX_REPLY_BYTES, VtListener};
pub use marks::MAX_MARKS;
pub use text::MAX_SEARCH_MATCHES;

use crate::sanitizer::{CoreFix, Sanitizer};
use crate::types::{PromptMark, SanitizerPolicy, TermSignal};
use dirty::DirtyRows;
use marks::PromptIndex;

/// Largest scrollback accepted (alacritty's own ceiling).
pub const MAX_SCROLLBACK: usize = 100_000;
/// The sanitized-output scratch buffer is shrunk back when it grew past this.
const SCRATCH_KEEP: usize = 4 * 1024 * 1024;

/// Grid size handed to alacritty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TermSize {
    rows: usize,
    cols: usize,
}

impl TermSize {
    fn new(rows: u16, cols: u16) -> Self {
        Self {
            rows: usize::from(rows.max(1)),
            cols: usize::from(cols.max(2)),
        }
    }
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

/// A hardened terminal: every byte passes the [`Sanitizer`] before the VT core sees it.
pub struct Terminal {
    term: Term<VtListener>,
    parser: Processor,
    sanitizer: Sanitizer,
    listener: VtListener,
    scratch: Vec<u8>,
    positioned: Vec<(usize, TermSignal)>,
    /// Conformance repairs found by the sanitizer in the current batch (see `fixup`).
    fixes: Vec<(usize, CoreFix)>,
    dirty: DirtyRows,
    prompts: PromptIndex,
    /// Segment size used while prompt marks need scroll tracking.
    segment: usize,
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal")
            .field("rows", &self.rows())
            .field("cols", &self.cols())
            .field("sanitizer", &self.sanitizer)
            .finish_non_exhaustive()
    }
}

/// The prompt mark a signal places in the index (OSC 133 directly; OSC 16162 by parity).
fn prompt_mark_for(signal: &TermSignal) -> Option<PromptMark> {
    match signal {
        TermSignal::Prompt(mark) => Some(*mark),
        TermSignal::Shell(ShellState::Ready) => Some(PromptMark::PromptStart),
        TermSignal::Shell(ShellState::Running { .. }) => Some(PromptMark::OutputStart),
        TermSignal::Shell(ShellState::Exited { code }) => Some(PromptMark::CommandEnd { exit: Some(*code) }),
        _ => None,
    }
}

impl Terminal {
    /// A `rows`×`cols` terminal with `scrollback` history lines (capped at
    /// [`MAX_SCROLLBACK`]).
    pub fn new(rows: u16, cols: u16, scrollback: usize, policy: SanitizerPolicy) -> Self {
        let scrollback = scrollback.min(MAX_SCROLLBACK);
        let size = TermSize::new(rows, cols);
        let listener = VtListener::default();
        // Defense in depth: the VT core itself never touches the clipboard.
        let config = Config {
            scrolling_history: scrollback,
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let term = Term::new(config, &size, listener.clone());
        let mut terminal = Self {
            term,
            parser: Processor::new(),
            sanitizer: Sanitizer::new(policy),
            listener,
            scratch: Vec::new(),
            positioned: Vec::new(),
            fixes: Vec::new(),
            dirty: DirtyRows::new(size.rows),
            prompts: PromptIndex::default(),
            segment: scrollback.clamp(256, 64 * 1024),
        };
        // The fresh grid is fully dirty; move alacritty's initial damage into the bitset.
        terminal.collect_damage();
        terminal
    }

    /// Feed PTY output. Returns the signals extracted from it, in stream order (a coalesced
    /// [`TermSignal::Bell`] comes last).
    pub fn advance(&mut self, bytes: &[u8]) -> Vec<TermSignal> {
        let mut out = std::mem::take(&mut self.scratch);
        let mut positioned = std::mem::take(&mut self.positioned);
        let mut fixes = std::mem::take(&mut self.fixes);
        out.clear();
        positioned.clear();
        fixes.clear();
        self.sanitizer.feed_into(
            bytes,
            &mut out,
            &mut fixup::Positioned {
                signals: &mut positioned,
                fixes: &mut fixes,
            },
        );

        let mut signals = Vec::with_capacity(positioned.len());
        let mut fed = 0;
        let mut pending_fixes = fixes.iter().copied().peekable();
        for (at, signal) in positioned.drain(..) {
            // Repairs whose sequence precedes this signal run first, in stream order.
            while let Some((fix_at, fix)) = pending_fixes.next_if(|(fix_at, _)| *fix_at <= at) {
                self.feed_core(&out[fed..fix_at]);
                fed = fix_at;
                fixup::apply(&mut self.term, &mut self.dirty, fix);
            }
            if let Some(mark) = prompt_mark_for(&signal) {
                self.feed_core(&out[fed..at]);
                fed = at;
                self.prompts.record(&self.term, mark);
            }
            signals.push(signal);
        }
        for (fix_at, fix) in pending_fixes {
            self.feed_core(&out[fed..fix_at]);
            fed = fix_at;
            fixup::apply(&mut self.term, &mut self.dirty, fix);
        }
        self.feed_core(&out[fed..]);
        self.fixes = fixes;
        self.collect_damage();
        if self.listener.take_bell() {
            signals.push(TermSignal::Bell);
        }

        if out.capacity() > SCRATCH_KEEP {
            out = Vec::new();
        }
        self.scratch = out;
        self.positioned = positioned;
        signals
    }

    /// Hand sanitized bytes to the VT core (in bounded segments while marks need tracking).
    fn feed_core(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if !self.prompts.is_tracking() {
            self.parser.advance(&mut self.term, bytes);
            return;
        }
        for segment in bytes.chunks(self.segment) {
            self.parser.advance(&mut self.term, segment);
            self.prompts.track(&self.term);
        }
    }

    fn collect_damage(&mut self) {
        match self.term.damage() {
            TermDamage::Full => self.dirty.mark_all(),
            TermDamage::Partial(lines) => {
                for line in lines {
                    self.dirty.mark(line.line);
                }
            }
        }
        self.term.reset_damage();
    }

    /// Resize the grid (content reflows; everything becomes dirty).
    pub fn resize(&mut self, rows: u16, cols: u16) {
        // Lines first, then columns. A line resize keeps every row's cell buffer, so prompt
        // marks re-anchor by row identity; a column resize may reallocate rows, and the marks'
        // line fallback is only valid when the line count did not change in the same step.
        if usize::from(rows) != self.rows() && usize::from(cols) != self.cols() {
            let cur_cols = u16::try_from(self.cols()).unwrap_or(cols);
            self.resize_once(rows, cur_cols);
        }
        self.resize_once(rows, cols);
    }

    fn resize_once(&mut self, rows: u16, cols: u16) {
        let size = TermSize::new(rows, cols);
        let snapshot = self.prompts.before_resize(&self.term);
        self.term.resize(size);
        self.dirty.resize(size.rows);
        self.prompts.on_resize(&self.term, snapshot);
    }

    /// Visible row text (`0` = top of the viewport), trailing spaces trimmed. Out-of-range rows
    /// are empty.
    pub fn line_text(&self, row: usize) -> String {
        let mut text = String::new();
        if row < self.rows() {
            let line = Line(row as i32 - self.display_offset() as i32);
            text::row_text(self.term.grid(), line, &mut text, None);
            text.truncate(text.trim_end_matches(' ').len());
        }
        text
    }

    /// Cursor position as `(viewport row, col)`.
    pub fn cursor(&self) -> (usize, usize) {
        let point = self.term.grid().cursor.point;
        let row = point.line.0 + self.display_offset() as i32;
        (usize::try_from(row).unwrap_or(0), point.column.0)
    }

    /// Regex search over scrollback and screen: `(grid line, start col, end col exclusive)`,
    /// where scrollback lines are negative and `0` is the top of the screen. Matches do not
    /// span rows; at most [`MAX_SEARCH_MATCHES`] are returned.
    pub fn search(&self, pattern: &str) -> Result<Vec<(i32, usize, usize)>, regex::Error> {
        let re = regex::RegexBuilder::new(pattern).size_limit(1 << 20).build()?;
        Ok(text::search(self.term.grid(), &re))
    }

    /// Prompt marks as `(grid line, mark)` (same line numbering as [`Self::search`]), oldest
    /// first. Fed by OSC 133 and, by parity, OSC 16162 (`ready` → A, `running` → C,
    /// `exit` → D).
    pub fn prompt_marks(&self) -> Vec<(i32, PromptMark)> {
        self.prompts.marks(&self.term)
    }

    /// Viewport rows changed since the last call, ascending; the set is cleared.
    pub fn take_dirty_rows(&mut self) -> Vec<usize> {
        self.dirty.drain()
    }

    /// Bracketed paste (DECSET 2004) is enabled.
    pub fn mode_bracketed_paste(&self) -> bool {
        self.term.mode().contains(TermMode::BRACKETED_PASTE)
    }

    /// Application cursor keys (DECCKM) are enabled (pass to [`encode_key`](crate::encode_key)).
    pub fn mode_app_cursor(&self) -> bool {
        self.term.mode().contains(TermMode::APP_CURSOR)
    }

    /// The alternate screen is active.
    pub fn mode_alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// OSC 8 target of the cell at viewport `(row, col)`.
    pub fn hyperlink_at(&self, row: usize, col: usize) -> Option<String> {
        if row >= self.rows() || col >= self.cols() {
            return None;
        }
        let grid = self.term.grid();
        let line = Line(row as i32 - self.display_offset() as i32);
        let mut cell = &grid[line][Column(col)];
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) && col > 0 {
            cell = &grid[line][Column(col - 1)];
        }
        cell.hyperlink().map(|link| link.uri().to_owned())
    }

    /// Replies the VT core wants written back to the PTY (DA, DSR, DECRQM, …). Report
    /// requests that leak data never get here: the sanitizer removes them.
    pub fn take_pty_replies(&mut self) -> Vec<u8> {
        self.listener.take_replies()
    }

    /// Pane focus (OSC 52 `WriteOnlyFocused` policy and focus reporting).
    pub fn set_focused(&mut self, focused: bool) {
        self.sanitizer.set_focused(focused);
        self.term.is_focused = focused;
    }

    /// Scroll the viewport by `delta` lines (positive = towards older output).
    pub fn scroll_display(&mut self, delta: i32) {
        self.term.scroll_display(Scroll::Delta(delta));
        self.collect_damage();
    }

    /// Jump the viewport back to the live screen.
    pub fn scroll_to_bottom(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
        self.collect_damage();
    }

    /// Lines the viewport is scrolled back.
    pub fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }

    /// Screen rows.
    pub fn rows(&self) -> usize {
        self.term.grid().screen_lines()
    }

    /// Screen columns.
    pub fn cols(&self) -> usize {
        self.term.grid().columns()
    }

    /// Lines of scrollback currently held.
    pub fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }

    /// The sanitizer's policy.
    pub fn policy(&self) -> &SanitizerPolicy {
        self.sanitizer.policy()
    }

    /// Change the sanitizer's policy.
    pub fn set_policy(&mut self, policy: SanitizerPolicy) {
        self.sanitizer.set_policy(policy);
    }

    /// Read access to the VT core for renderers (cells, colours, cursor style, selection).
    pub fn term(&self) -> &Term<VtListener> {
        &self.term
    }

    /// Mutable access to the VT core (selection, vi mode). Never feed bytes through it: that
    /// would bypass the sanitizer.
    pub fn term_mut(&mut self) -> &mut Term<VtListener> {
        &mut self.term
    }
}

#[cfg(test)]
mod tests;
