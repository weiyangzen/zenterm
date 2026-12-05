//! Visible-row model: one terminal row becomes background spans, text segments grouped by
//! style, and geometric glyph cells. Rows are rebuilt only when the VT core reports them
//! dirty ([`RowCache`]); the renderer shapes each segment once and reuses it across frames.
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use zenterm_view_api::Rgba;
use zenterm_vt::{Terminal, VtListener};

use crate::glyphs::is_geometric;
use crate::palette::Palette;

type Term = alacritty_terminal::Term<VtListener>;

/// Underline decoration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Underline {
    Single,
    Double,
    Curly,
}

/// Text attributes shared by a run of characters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub fg: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub underline: Option<Underline>,
    pub strike: bool,
}

/// `len` bytes of a segment's text in one [`Style`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleRun {
    pub len: usize,
    pub style: Style,
}

/// Text starting at column `col`. Narrow segments hold one glyph per cell (shaped with a
/// forced cell advance); isolated segments are a single wide or combining cluster centred in
/// `cells` cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub col: usize,
    pub cells: usize,
    pub text: String,
    pub runs: Vec<StyleRun>,
    pub isolated: bool,
}

/// A painted (non-default) background span.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BgSpan {
    pub col: usize,
    pub len: usize,
    pub color: Rgba,
}

/// A box-drawing / block / powerline cell drawn geometrically.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphCell {
    pub col: usize,
    pub ch: char,
    pub color: Rgba,
}

/// Everything needed to paint one row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowContent {
    pub segments: Vec<Segment>,
    pub bgs: Vec<BgSpan>,
    pub glyphs: Vec<GlyphCell>,
}

/// Resolved fg/bg of a cell (inverse and hidden applied).
pub fn cell_colors(cell: &Cell, palette: &Palette<'_>) -> (Rgba, Rgba) {
    let dim = cell.flags.contains(Flags::DIM);
    let mut fg = palette.foreground(cell.fg, dim);
    let mut bg = palette.resolve(cell.bg);
    if cell.flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
        if cell.bg == Color::Named(NamedColor::Background) {
            fg = palette.background();
        }
    }
    if cell.flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    (fg, bg)
}

fn style_of(cell: &Cell, fg: Rgba) -> Style {
    let f = cell.flags;
    let underline = if f.contains(Flags::UNDERCURL) {
        Some(Underline::Curly)
    } else if f.contains(Flags::DOUBLE_UNDERLINE) {
        Some(Underline::Double)
    } else if f.intersects(Flags::ALL_UNDERLINES) {
        Some(Underline::Single)
    } else {
        None
    };
    Style {
        fg,
        bold: f.contains(Flags::BOLD),
        italic: f.contains(Flags::ITALIC),
        underline,
        strike: f.contains(Flags::STRIKEOUT),
    }
}

struct Builder {
    row: RowContent,
    open: Option<Segment>,
}

impl Builder {
    fn close(&mut self) {
        if let Some(mut seg) = self.open.take() {
            // Drop trailing undecorated blanks (nothing to paint).
            while let Some(last) = seg.runs.last_mut() {
                let trimmed = seg.text.trim_end_matches(' ');
                let blanks = seg.text.len() - trimmed.len();
                if blanks == 0 || last.style.underline.is_some() || last.style.strike {
                    break;
                }
                let cut = blanks.min(last.len);
                last.len -= cut;
                seg.text.truncate(seg.text.len() - cut);
                seg.cells -= cut;
                if last.len == 0 {
                    seg.runs.pop();
                } else {
                    break;
                }
            }
            if !seg.text.is_empty() {
                self.row.segments.push(seg);
            }
        }
    }

    fn push_narrow(&mut self, col: usize, ch: char, style: Style) {
        let seg = self.open.get_or_insert_with(|| Segment {
            col,
            cells: 0,
            text: String::new(),
            runs: Vec::new(),
            isolated: false,
        });
        seg.text.push(ch);
        seg.cells += 1;
        match seg.runs.last_mut() {
            Some(run) if run.style == style => run.len += ch.len_utf8(),
            _ => seg.runs.push(StyleRun {
                len: ch.len_utf8(),
                style,
            }),
        }
    }

    fn push_bg(&mut self, col: usize, len: usize, color: Rgba) {
        match self.row.bgs.last_mut() {
            Some(span) if span.color == color && span.col + span.len == col => span.len += len,
            _ => self.row.bgs.push(BgSpan { col, len, color }),
        }
    }
}

/// Build the paint model of grid line `line` (viewport row `r` is `Line(r - display_offset)`).
pub fn build_row(term: &Term, line: Line, palette: &Palette<'_>) -> RowContent {
    let grid = term.grid();
    let cols = grid.columns();
    let row = &grid[line];
    let default_bg = palette.background();
    let mut b = Builder {
        row: RowContent::default(),
        open: None,
    };
    let mut col = 0;
    while col < cols {
        let cell = &row[Column(col)];
        let flags = cell.flags;
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            // Spacer of a wide char (handled with its lead) or an end-of-line pad.
            if flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                b.close();
            }
            col += 1;
            continue;
        }
        let width = if flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
        let (fg, bg) = cell_colors(cell, palette);
        if bg != default_bg {
            b.push_bg(col, width.min(cols - col), bg);
        }
        let ch = if cell.c == '\0' || flags.contains(Flags::HIDDEN) {
            ' '
        } else {
            cell.c
        };
        let style = style_of(cell, fg);
        let zerowidth = cell.zerowidth().filter(|z| !z.is_empty());
        if is_geometric(ch) {
            b.close();
            // Opaque colour: overlapping arm rects must not double up translucent (dim) ink.
            b.row.glyphs.push(GlyphCell {
                col,
                ch,
                color: fg.over(bg),
            });
        } else if width == 2 || zerowidth.is_some() {
            b.close();
            let mut text = String::from(ch);
            if let Some(z) = zerowidth {
                text.extend(z.iter());
            }
            b.row.segments.push(Segment {
                col,
                cells: width,
                runs: vec![StyleRun {
                    len: text.len(),
                    style,
                }],
                text,
                isolated: true,
            });
        } else {
            b.push_narrow(col, ch, style);
        }
        col += width;
    }
    b.close();
    b.row
}

/// Per-viewport-row cache of built (and, by the renderer, shaped) rows.
#[derive(Debug)]
pub struct RowCache<T> {
    rows: Vec<Option<(RowContent, T)>>,
    display_offset: usize,
    generation: u64,
}

impl<T> Default for RowCache<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            display_offset: 0,
            generation: 0,
        }
    }
}

impl<T> RowCache<T> {
    /// Drop everything (theme, font or size change).
    pub fn clear(&mut self) {
        self.rows.clear();
        self.generation += 1;
    }

    /// Bumped on every [`RowCache::clear`].
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Invalidate the rows the VT core reports dirty (and everything if the viewport
    /// scrolled or resized). Returns the number of rows invalidated.
    pub fn sync(&mut self, terminal: &mut Terminal) -> usize {
        let rows = terminal.rows();
        let offset = terminal.display_offset();
        let dirty = terminal.take_dirty_rows();
        if self.rows.len() != rows || offset != self.display_offset {
            self.rows.clear();
            self.rows.resize_with(rows, || None);
            self.display_offset = offset;
            return rows;
        }
        for &r in &dirty {
            if let Some(slot) = self.rows.get_mut(r) {
                *slot = None;
            }
        }
        dirty.len()
    }

    /// Row `r` if it is built.
    pub fn get(&self, r: usize) -> Option<&(RowContent, T)> {
        self.rows.get(r).and_then(Option::as_ref)
    }

    /// Store a freshly built row `r` (ignored when `r` is outside the viewport).
    pub fn insert(&mut self, r: usize, row: (RowContent, T)) {
        if let Some(slot) = self.rows.get_mut(r) {
            *slot = Some(row);
        }
    }

    /// Row `r`, building it (and its renderer payload) if needed.
    pub fn get_or_build(
        &mut self,
        r: usize,
        build: impl FnOnce() -> (RowContent, T),
    ) -> Option<&(RowContent, T)> {
        let slot = self.rows.get_mut(r)?;
        if slot.is_none() {
            *slot = Some(build());
        }
        slot.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenterm_view_api::DesignTokens;
    use zenterm_vt::SanitizerPolicy;

    fn row_of(bytes: &[u8]) -> (RowContent, DesignTokens) {
        let mut t = Terminal::new(4, 30, 10, SanitizerPolicy::default());
        t.advance(bytes);
        let tokens = DesignTokens::dark();
        let p = Palette::new(&tokens.terminal, None);
        (build_row(t.term(), Line(0), &p), tokens)
    }

    #[test]
    fn groups_runs_by_style() {
        let (row, tokens) = row_of(b"\x1b[1;32mok\x1b[0m plain \x1b[41mred\x1b[0m   ");
        assert_eq!(row.segments.len(), 1);
        let seg = &row.segments[0];
        assert_eq!(seg.text, "ok plain red", "trailing blanks trimmed");
        assert_eq!(seg.runs.len(), 2, "background-only change keeps one text run");
        assert!(seg.runs[0].style.bold);
        assert_eq!(seg.runs[0].style.fg, tokens.terminal.ansi[2]);
        assert_eq!(
            row.bgs,
            vec![BgSpan {
                col: 9,
                len: 3,
                color: tokens.terminal.ansi[1]
            }]
        );
    }

    #[test]
    fn isolates_wide_and_geometric_cells() {
        let (row, _) = row_of("│ 中a\u{E0B0}─".as_bytes());
        assert_eq!(
            row.glyphs.iter().map(|g| (g.col, g.ch)).collect::<Vec<_>>(),
            vec![(0, '│'), (5, '\u{E0B0}'), (6, '─')]
        );
        let texts: Vec<_> = row
            .segments
            .iter()
            .map(|s| (s.col, s.cells, s.text.as_str(), s.isolated))
            .collect();
        assert_eq!(texts, vec![(2, 2, "中", true), (4, 1, "a", false)]);
    }

    #[test]
    fn inverse_swaps_colors() {
        let (row, tokens) = row_of(b"\x1b[7mX");
        assert_eq!(row.bgs[0].color, tokens.terminal.foreground);
        assert_eq!(row.segments[0].runs[0].style.fg, tokens.terminal.background);
    }

    #[test]
    fn cache_rebuilds_only_dirty_rows() {
        let mut t = Terminal::new(3, 10, 10, SanitizerPolicy::default());
        let mut cache: RowCache<()> = RowCache::default();
        assert_eq!(cache.sync(&mut t), 3, "first sync builds everything");
        for r in 0..3 {
            cache.get_or_build(r, || (RowContent::default(), ()));
        }
        t.advance(b"\x1b[2;1Hx");
        assert!(cache.sync(&mut t) <= 2);
        let mut rebuilt = Vec::new();
        for r in 0..3 {
            cache.get_or_build(r, || {
                rebuilt.push(r);
                (RowContent::default(), ())
            });
        }
        assert_eq!(
            rebuilt,
            vec![0, 1],
            "old + new cursor rows only; row 2 stays cached"
        );
    }
}
