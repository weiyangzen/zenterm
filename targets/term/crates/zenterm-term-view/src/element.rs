//! The cell-grid element: paints backgrounds, highlights, shaped text runs, geometric glyphs,
//! the cursor / IME preedit and the prompt gutter ticks, and registers the IME input handler.
//!
//! Rows are built and shaped only when the VT core marks them dirty (or on resize / theme /
//! scale change); a clean frame is a walk over cached quads and shaped lines.
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::CursorShape;
use gpui::{
    App, Bounds, ContentMask, Context, Element, ElementId, ElementInputHandler, Entity, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, PathBuilder, Pixels, Point, ShapedLine,
    StrikethroughStyle, Style, TextRun, UnderlineStyle, Window, fill, outline, point, px, relative, size,
};
use unicode_width::UnicodeWidthChar;

use crate::glyphs::{CellGeom, Shape, Shapes, shapes};
use crate::grid::{RowCache, RowContent, Underline, build_row};
use crate::palette::Palette;
use crate::theme::{INSET, TEXT_BOTTOM, TEXT_LEFT, TEXT_RIGHT, TEXT_TOP, Theme, c};
use crate::ticks::{TickState, compute as compute_ticks, pulse_phase, tick_color};
use crate::view::TermBlockView;

/// Cell metrics for the current font, size and display scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub cell_w: Pixels,
    pub line_h: Pixels,
    pub font_size: Pixels,
    pub scale: f32,
}

impl Metrics {
    fn geom(&self) -> CellGeom {
        CellGeom {
            w: f32::from(self.cell_w),
            h: f32::from(self.line_h),
            scale: self.scale,
        }
    }
}

/// Shaped payload cached per row.
pub struct RowPaint {
    lines: Vec<ShapedLine>,
    glyphs: Vec<(usize, Shapes, Hsla)>,
}

/// What one frame copies out of the terminal while holding its lock.
struct FrameSnapshot {
    offset: i32,
    colors: alacritty_terminal::term::color::Colors,
    /// Rows the cache lacked, built from the grid (shaped after the lock is released).
    fresh: Vec<(usize, RowContent)>,
    selection: Option<alacritty_terminal::selection::SelectionRange>,
    cursor: alacritty_terminal::term::RenderableCursor,
    /// Character and flags under the cursor when the cursor row is visible.
    cursor_cell: Option<(char, Flags)>,
    marks: Vec<(i32, zenterm_vt::PromptMark)>,
}

/// Render-side state owned by the view.
#[derive(Default)]
pub struct RenderState {
    pub metrics: Option<Metrics>,
    pub cache: RowCache<RowPaint>,
    /// Window position of cell (0, 0).
    pub origin: Point<Pixels>,
    /// Grid size in cells `(rows, cols)`.
    pub size: (u16, u16),
    /// Window bounds of the cursor cell (IME candidate anchor).
    pub cursor_cell: Option<Bounds<Pixels>>,
    /// A running prompt tick is visible (drives the pulse timer).
    pub needs_pulse: bool,
    /// When the grid was last painted, and how many output bytes had been parsed then.
    pub last_paint: Option<(std::time::Instant, u64)>,
}

impl RenderState {
    /// Cell under a window position (clamped to the grid), plus whether it is in the cell's
    /// right half.
    pub fn cell_at(&self, pos: Point<Pixels>) -> Option<(usize, usize, bool)> {
        let m = self.metrics?;
        let (rows, cols) = (usize::from(self.size.0), usize::from(self.size.1));
        if rows == 0 || cols == 0 {
            return None;
        }
        let x = f32::from(pos.x - self.origin.x) / f32::from(m.cell_w);
        let y = f32::from(pos.y - self.origin.y) / f32::from(m.line_h);
        let col = (x.max(0.0) as usize).min(cols - 1);
        let row = (y.max(0.0) as usize).min(rows - 1);
        Some((row, col, x - x.floor() >= 0.5))
    }
}

fn snap(v: Pixels, scale: f32) -> Pixels {
    px((f32::from(v) * scale).round() / scale)
}

fn measure(theme: &Theme, window: &Window) -> Metrics {
    let scale = window.scale_factor();
    let font_size = theme.mono_size();
    let ts = window.text_system();
    let id = ts.resolve_font(&theme.mono_font(false, false));
    let advance = ts
        .advance(id, font_size, 'm')
        .map(|s| s.width)
        .unwrap_or(font_size * 0.6);
    Metrics {
        // Whole device pixels so geometric glyphs tile seamlessly.
        cell_w: snap(advance, scale).max(px(1.0 / scale)),
        line_h: theme.line_height(),
        font_size,
        scale,
    }
}

fn text_runs(content_runs: &[crate::grid::StyleRun], theme: &Theme) -> Vec<TextRun> {
    content_runs
        .iter()
        .map(|r| {
            let s = r.style;
            let color = c(s.fg);
            TextRun {
                len: r.len,
                font: theme.mono_font(s.bold, s.italic),
                color,
                background_color: None,
                underline: s.underline.map(|u| UnderlineStyle {
                    thickness: px(if u == Underline::Double { 2.0 } else { 1.0 }),
                    color: Some(color),
                    wavy: u == Underline::Curly,
                }),
                strikethrough: s.strike.then_some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(color),
                }),
            }
        })
        .collect()
}

fn paint_row(content: &RowContent, theme: &Theme, m: Metrics, window: &Window) -> RowPaint {
    let ts = window.text_system();
    let lines = content
        .segments
        .iter()
        .map(|seg| {
            let runs = text_runs(&seg.runs, theme);
            let force = (!seg.isolated).then_some(m.cell_w);
            ts.shape_line(seg.text.clone().into(), m.font_size, &runs, force)
        })
        .collect();
    let geom = m.geom();
    let glyphs = content
        .glyphs
        .iter()
        .filter_map(|g| shapes(g.ch, geom).map(|s| (g.col, s, c(g.color))))
        .collect();
    RowPaint { lines, glyphs }
}

fn paint_shape(origin: Point<Pixels>, shape: &Shape, color: Hsla, window: &mut Window) {
    let at = |(x, y): (f32, f32)| point(origin.x + px(x), origin.y + px(y));
    match shape {
        Shape::Rect { x, y, w, h, alpha } => {
            let mut col = color;
            col.a *= alpha;
            window.paint_quad(fill(Bounds::new(at((*x, *y)), size(px(*w), px(*h))), col));
        }
        Shape::Polygon(pts) => {
            let mut b = PathBuilder::fill();
            for (i, p) in pts.iter().enumerate() {
                if i == 0 {
                    b.move_to(at(*p))
                } else {
                    b.line_to(at(*p))
                }
            }
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        }
        Shape::Stroke { points, width } => {
            let mut b = PathBuilder::stroke(px(*width));
            for (i, p) in points.iter().enumerate() {
                if i == 0 {
                    b.move_to(at(*p))
                } else {
                    b.line_to(at(*p))
                }
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        }
    }
}

impl TermBlockView {
    fn ensure_metrics(&mut self, window: &Window) -> Metrics {
        if !self.theme.fonts_resolved {
            self.theme.resolve_system_fonts(window.text_system());
            self.render.metrics = None;
        }
        let scale = window.scale_factor();
        match self.render.metrics {
            Some(m) if m.scale == scale => m,
            _ => {
                let m = measure(&self.theme, window);
                self.render.metrics = Some(m);
                self.render.cache.clear();
                m
            }
        }
    }

    /// Fit the grid to `bounds`; resizes the VT core and PTY when the cell count changes.
    fn layout_grid(&mut self, bounds: Bounds<Pixels>, m: Metrics) {
        self.render.origin = point(
            snap(bounds.left() + px(TEXT_LEFT), m.scale),
            snap(bounds.top() + px(TEXT_TOP), m.scale),
        );
        let avail_w = f32::from(bounds.size.width) - TEXT_LEFT - TEXT_RIGHT;
        let avail_h = f32::from(bounds.size.height) - TEXT_TOP - TEXT_BOTTOM;
        let cols = (avail_w / f32::from(m.cell_w)).floor().clamp(2.0, 1000.0) as u16;
        let rows = (avail_h / f32::from(m.line_h)).floor().clamp(1.0, 500.0) as u16;
        if (rows, cols) != self.render.size {
            self.render.size = (rows, cols);
            self.io.terminal().lock().resize(rows, cols);
            self.io.resize(crate::backend::GridSize {
                rows,
                cols,
                pixel_width: (f32::from(m.cell_w) * f32::from(cols)) as u16,
                pixel_height: (f32::from(m.line_h) * f32::from(rows)) as u16,
            });
            self.render.cache.clear();
            if self.search.is_open() {
                self.search.refresh(&self.io.terminal().lock());
            }
        }
    }

    /// Paint one frame of the grid into `bounds`.
    pub(crate) fn paint_grid(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.ensure_metrics(window);
        self.layout_grid(bounds, m);
        let theme = self.theme.clone();
        let focused = self.focus.is_focused(window);
        let (rows, cols) = (usize::from(self.render.size.0), usize::from(self.render.size.1));
        let (cw, lh) = (m.cell_w, m.line_h);
        let origin = self.render.origin;
        let cell_x = |col: usize| origin.x + cw * col as f32;
        let row_y = |row: usize| origin.y + lh * row as f32;

        // Hold the terminal lock only to copy what this frame needs (dirty rows as plain
        // runs, selection, cursor, marks): the parser thread waits on this lock, so text
        // shaping and painting happen after it is released.
        self.io.frame_started();
        let frame = {
            let terminal = self.io.terminal().clone();
            let mut term = terminal.lock();
            self.render.last_paint = Some((std::time::Instant::now(), self.io.bytes_parsed()));
            self.render.cache.sync(&mut term);
            let offset = term.display_offset() as i32;
            let marks = term.prompt_marks();
            let t = term.term();
            let colors = *t.colors();
            let palette = Palette::new(&theme.tokens.terminal, Some(&colors));
            let fresh: Vec<(usize, RowContent)> = (0..rows)
                .filter(|&r| self.render.cache.get(r).is_none())
                .map(|r| (r, build_row(t, Line(r as i32 - offset), &palette)))
                .collect();
            let cursor = t.renderable_content().cursor;
            let cell = (cursor.point.line.0 + offset >= 0 && (cursor.point.line.0 + offset) < rows as i32)
                .then(|| {
                    let ccol = cursor.point.column.0.min(cols.saturating_sub(1));
                    let cell = &t.grid()[Line(cursor.point.line.0)][Column(ccol)];
                    (cell.c, cell.flags)
                });
            FrameSnapshot {
                offset,
                colors,
                fresh,
                selection: t.selection.as_ref().and_then(|s| s.to_range(t)),
                cursor,
                cursor_cell: cell,
                marks,
            }
        };
        let FrameSnapshot {
            offset,
            colors,
            fresh,
            selection,
            cursor,
            cursor_cell,
            marks,
        } = frame;
        let palette = Palette::new(&theme.tokens.terminal, Some(&colors));
        for (r, content) in fresh {
            let paint = paint_row(&content, &theme, m, window);
            self.render.cache.insert(r, (content, paint));
        }

        // Steps 0–4 run inside a single GPUI `paint_layer(bounds, ...)` (`TRM-015`):
        // collapses ~4,000 per-pane `BoundsTree::insert` calls into 1, eliminating the
        // O(N²) `BoundsTree::find_max_ordering` cliff on dense multi-pane frames while
        // painting the solid cursor quad + inverted cursor glyph AFTER the layer returns
        // so cursor z-order remains pixel-identical.
        window.paint_layer(bounds, |window| {
            window.paint_quad(fill(bounds, c(palette.background())));

            // 1. Backgrounds.
            for r in 0..rows {
                let Some((content, _)) = self.render.cache.get(r) else {
                    continue;
                };
                for span in &content.bgs {
                    window.paint_quad(fill(
                        Bounds::new(point(cell_x(span.col), row_y(r)), size(cw * span.len as f32, lh)),
                        c(span.color),
                    ));
                }
            }

            // 2. Selection and search highlights (under the text).
            let span_quad = |r: usize, c0: usize, c1: usize| {
                Bounds::new(
                    point(cell_x(c0), row_y(r)),
                    size(cw * (c1.saturating_sub(c0)) as f32, lh),
                )
            };
            if let Some(sel) = selection {
                for r in 0..rows {
                    let line = r as i32 - offset;
                    if line < sel.start.line.0 || line > sel.end.line.0 {
                        continue;
                    }
                    let c0 = if sel.is_block || line == sel.start.line.0 {
                        sel.start.column.0
                    } else {
                        0
                    };
                    let c1 = if sel.is_block || line == sel.end.line.0 {
                        sel.end.column.0 + 1
                    } else {
                        cols
                    };
                    window.paint_quad(fill(span_quad(r, c0, c1.min(cols)), theme.selection));
                }
            }
            if self.search.is_open() {
                let current = self.search.current_match();
                for &(line, s, e) in self.search.matches() {
                    let r = line + offset;
                    if r < 0 || r as usize >= rows {
                        continue;
                    }
                    let b = span_quad(r as usize, s, e.min(cols));
                    if Some((line, s, e)) == current {
                        window.paint_quad(fill(b, theme.match_current).corner_radii(px(2.0)));
                        window.paint_quad(
                            outline(b, theme.warning, gpui::BorderStyle::Solid).corner_radii(px(2.0)),
                        );
                    } else {
                        window.paint_quad(fill(b, theme.match_bg).corner_radii(px(2.0)));
                    }
                }
            }

            // 3. Text and geometric glyphs.
            for r in 0..rows {
                let Some((content, paint)) = self.render.cache.get(r) else {
                    continue;
                };
                let y = row_y(r);
                for (seg, line) in content.segments.iter().zip(&paint.lines) {
                    let mut x = cell_x(seg.col);
                    if seg.isolated {
                        x += (cw * seg.cells as f32 - line.width).max(px(0.0)) / 2.0;
                    }
                    if let Err(e) = line.paint(point(x, y), lh, window, cx) {
                        tracing::trace!(error = %e, "text paint failed");
                    }
                }
                for (col, shapes, color) in &paint.glyphs {
                    for s in shapes {
                        paint_shape(point(cell_x(*col), y), s, *color, window);
                    }
                }
            }

            // 4. Hovered OSC 8 link underline.
            if let Some(h) = &self.hover {
                let y = row_y(h.row) + lh - px(1.5);
                window.paint_quad(fill(
                    Bounds::new(
                        point(cell_x(h.cols.start), y),
                        size(cw * h.cols.len() as f32, px(1.0)),
                    ),
                    theme.link,
                ));
            }
        });

        // 5. Cursor or IME preedit.
        let crow = cursor.point.line.0 + offset;
        self.render.cursor_cell = None;
        if let Some((ch, flags)) = cursor_cell {
            let (crow, ccol) = (crow as usize, cursor.point.column.0.min(cols.saturating_sub(1)));
            let wide = flags.contains(Flags::WIDE_CHAR);
            let cb = Bounds::new(
                point(cell_x(ccol), row_y(crow)),
                size(cw * if wide { 2.0 } else { 1.0 }, lh),
            );
            self.render.cursor_cell = Some(Bounds::new(cb.origin, size(cw, lh)));
            if self.preedit.is_active() {
                self.paint_preedit(cb.origin, m, &palette, window, cx);
            } else if cursor.shape != CursorShape::Hidden {
                let bold = flags.contains(Flags::BOLD);
                self.paint_cursor(cb, cursor.shape, focused, ch, bold, &palette, m, window, cx);
            }
        }

        // 6. Prompt gutter ticks.
        let ticks = compute_ticks(&marks, cursor.point.line.0);
        let phase = pulse_phase(
            self.started.elapsed().as_millis() as u64,
            theme.tokens.motion.pulse_ms,
            theme.reduce_motion,
        );
        let mut running = false;
        for tick in ticks {
            let (r0, r1) = (tick.start + offset, tick.end + offset);
            if r1 < 0 || r0 >= rows as i32 {
                continue;
            }
            let (r0, r1) = (r0.max(0) as usize, (r1 as usize).min(rows - 1));
            running |= tick.state == TickState::Running;
            let y0 = row_y(r0) + px(2.0);
            let y1 = row_y(r1 + 1) - px(2.0);
            let b = Bounds::new(
                point(snap(bounds.left() + px(INSET), m.scale), y0),
                size(theme.tick_width(), (y1 - y0).max(px(2.0))),
            );
            window.paint_quad(fill(b, c(tick_color(tick.state, &theme.tokens, phase))).corner_radii(px(1.0)));
        }
        self.render.needs_pulse = running && !theme.reduce_motion;
        self.sync_pulse(cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_cursor(
        &self,
        cb: Bounds<Pixels>,
        shape: CursorShape,
        focused: bool,
        ch: char,
        bold: bool,
        palette: &Palette<'_>,
        m: Metrics,
        window: &mut Window,
        cx: &mut App,
    ) {
        let color = self.theme.cursor;
        if !focused || shape == CursorShape::HollowBlock {
            window.paint_quad(outline(cb, color, gpui::BorderStyle::Solid));
            return;
        }
        if !self.cursor_on {
            return;
        }
        let bar = px(2.0);
        match shape {
            CursorShape::Beam => {
                window.paint_quad(fill(Bounds::new(cb.origin, size(bar, cb.size.height)), color))
            }
            CursorShape::Underline => window.paint_quad(fill(
                Bounds::new(point(cb.left(), cb.bottom() - bar), size(cb.size.width, bar)),
                color,
            )),
            _ => {
                window.paint_quad(fill(cb, color));
                if ch != ' ' && ch != '\0' && !crate::glyphs::is_geometric(ch) {
                    let run = TextRun {
                        len: ch.len_utf8(),
                        font: self.theme.mono_font(bold, false),
                        color: c(palette.background()),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line =
                        window
                            .text_system()
                            .shape_line(ch.to_string().into(), m.font_size, &[run], None);
                    let x = cb.left() + (cb.size.width - line.width).max(px(0.0)) / 2.0;
                    let _ = line.paint(point(x, cb.top()), m.line_h, window, cx);
                }
            }
        }
    }

    /// IME composition at the cursor: covers the cells, draws each character centred in its
    /// cells, a 1 px underline under the whole preedit and a 2 px accent underline under the
    /// active clause.
    fn paint_preedit(
        &self,
        at: Point<Pixels>,
        m: Metrics,
        palette: &Palette<'_>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let text = self.preedit.text();
        let cells = crate::ime::cell_width(text).max(1);
        let w = m.cell_w * cells as f32;
        window.paint_quad(fill(Bounds::new(at, size(w, m.line_h)), c(palette.background())));
        let mut col = 0usize;
        for ch in text.chars() {
            let n = ch.width().unwrap_or(0).max(1);
            let run = TextRun {
                len: ch.len_utf8(),
                font: self.theme.mono_font(false, false),
                color: self.theme.text,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(ch.to_string().into(), m.font_size, &[run], None);
            let x = at.x + m.cell_w * col as f32 + (m.cell_w * n as f32 - line.width).max(px(0.0)) / 2.0;
            let _ = line.paint(point(x, at.y), m.line_h, window, cx);
            col += n;
        }
        let base = at.y + m.line_h - px(1.0);
        window.paint_quad(fill(
            Bounds::new(point(at.x, base), size(w, px(1.0))),
            self.theme.text_secondary,
        ));
        let sel = self.preedit.selected_range();
        let x0 = at.x + m.cell_w * self.preedit.cells_before(sel.start) as f32;
        let x1 = at.x + m.cell_w * self.preedit.cells_before(sel.end) as f32;
        if sel.is_empty() {
            window.paint_quad(fill(
                Bounds::new(point(x0, at.y + px(1.0)), size(px(1.5), m.line_h - px(2.0))),
                self.theme.accent,
            ));
        } else {
            window.paint_quad(fill(
                Bounds::new(point(x0, base - px(1.0)), size(x1 - x0, px(2.0))),
                self.theme.accent,
            ));
        }
    }
}

/// The grid element mounted by [`TermBlockView`]'s render.
pub struct TermElement {
    view: Entity<TermBlockView>,
}

impl TermElement {
    pub fn new(view: Entity<TermBlockView>) -> Self {
        Self { view }
    }
}

impl IntoElement for TermElement {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TermElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        style.flex_grow = 1.0;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.view.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.view.clone()), cx);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.view
                .update(cx, |view, cx| view.paint_grid(bounds, window, cx));
        });
    }
}
