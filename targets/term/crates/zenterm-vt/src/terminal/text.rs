//! Row text extraction and regex scrollback search.

use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};

/// Search stops after this many matches.
pub const MAX_SEARCH_MATCHES: usize = 10_000;

/// Append the text of grid line `line` to `text` (wide-char spacers skipped, tabs as spaces,
/// combining characters kept). When `cols` is given, it receives the column of every byte of
/// the appended text.
pub(crate) fn row_text(grid: &Grid<Cell>, line: Line, text: &mut String, mut cols: Option<&mut Vec<u32>>) {
    let row = &grid[line];
    for col in 0..grid.columns() {
        let cell = &row[Column(col)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        text.push(if cell.c == '\t' { ' ' } else { cell.c });
        if let Some(zw) = cell.zerowidth() {
            text.extend(zw.iter());
        }
        if let Some(cols) = cols.as_deref_mut() {
            cols.resize(text.len(), col as u32);
        }
    }
}

/// All matches of `re` in the grid, top of scrollback first, as
/// `(grid line, start col, end col exclusive)`. Matches do not span rows.
pub(crate) fn search(grid: &Grid<Cell>, re: &regex::Regex) -> Vec<(i32, usize, usize)> {
    let mut hits = Vec::new();
    let mut text = String::with_capacity(grid.columns() * 2);
    let mut cols = Vec::with_capacity(grid.columns() * 2);
    let top = -(grid.history_size() as i32);
    for line in top..grid.screen_lines() as i32 {
        text.clear();
        cols.clear();
        row_text(grid, Line(line), &mut text, Some(&mut cols));
        for m in re.find_iter(&text) {
            if m.is_empty() {
                continue;
            }
            let start = cols[m.start()] as usize;
            // The next character's column accounts for wide characters; a match reaching the
            // end of the row ends at the last column.
            let end = cols.get(m.end()).map_or(grid.columns(), |&c| c as usize);
            hits.push((line, start, end));
            if hits.len() == MAX_SEARCH_MATCHES {
                return hits;
            }
        }
    }
    hits
}
