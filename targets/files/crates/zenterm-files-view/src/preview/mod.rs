//! The preview / quick-edit pane, shared by the files view (right split) and the
//! standalone `preview` block.
pub mod code;
pub mod doc;
pub mod markdown;

use crate::editor::{QuickEdit, SaveOutcome};
use crate::icons::{glyph_for, icon};
use crate::theme::{RADIUS_MD, Theme};
use crate::ui::{PointerFx, button, dot, icon_button, keycap, scrollbar};
use code::{code_row, gutter_width};
use doc::{CodeDoc, PreviewBody};
use gpui::{
    App, AppContext, Bounds, Context, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Render, RenderImage, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, TextRun, UTF16Selection, UniformListScrollHandle, Window, canvas,
    div, fill, img, point, prelude::FluentBuilder, px, size, uniform_list,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_file_preview::{PLAIN_TEXT, RasterImage};
use zenterm_fs::Vfs;

/// Events emitted by the pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewEvent {
    /// The user closed the pane.
    Close,
    /// The file was saved.
    Saved(String),
    /// Dirty state changed (header dot).
    DirtyChanged(bool),
}

/// Preview / quick-edit pane.
pub struct PreviewPane {
    path: String,
    vfs: Option<Arc<dyn Vfs>>,
    theme: Theme,
    body: PreviewBody,
    image: Option<Arc<RenderImage>>,
    editor: Option<QuickEdit>,
    edit_doc: CodeDoc,
    status: Option<(String, bool)>,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    /// Bounds of the editor body from the last paint (IME + mouse hit-testing).
    body_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    closable: bool,
}

impl EventEmitter<PreviewEvent> for PreviewPane {}

impl Focusable for PreviewPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Convert a decoded RGBA raster into GPUI's BGRA render image.
fn to_render_image(r: &RasterImage) -> Option<Arc<RenderImage>> {
    let mut bgra = r.rgba.clone();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(r.width, r.height, bgra)?;
    let frames: smallvec::SmallVec<[image::Frame; 1]> = smallvec::smallvec![image::Frame::new(buf)];
    Some(Arc::new(RenderImage::new(frames)))
}

impl PreviewPane {
    /// Load `path` through `vfs` (or show an error when no filesystem is available).
    pub fn new(
        path: &str,
        vfs: Option<Arc<dyn Vfs>>,
        theme: Theme,
        closable: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let body = match &vfs {
            Some(v) => doc::load(v.as_ref(), path),
            None => PreviewBody::Message {
                title: "Not connected".into(),
                detail: "The file's connection is not available.".into(),
            },
        };
        let image = match &body {
            PreviewBody::Image(r) => to_render_image(r),
            _ => None,
        };
        Self {
            path: path.to_string(),
            vfs,
            theme,
            body,
            image,
            editor: None,
            edit_doc: CodeDoc::default(),
            status: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            body_bounds: Rc::new(Cell::new(None)),
            closable,
        }
    }

    /// Path shown.
    pub fn path(&self) -> &str {
        &self.path
    }
    /// File name.
    pub fn file_name(&self) -> &str {
        if self.path.is_empty() {
            ""
        } else {
            zenterm_view_api::platform::path_basename(&self.path)
        }
    }
    /// Unsaved edits exist.
    pub fn is_dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(QuickEdit::is_dirty)
    }
    /// The quick-edit session, if editing.
    pub fn editor(&self) -> Option<&QuickEdit> {
        self.editor.as_ref()
    }
    /// Swap theme tokens.
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    fn edit_lang(&self) -> String {
        match &self.body {
            PreviewBody::Code(c) => c.lang.clone(),
            _ => PLAIN_TEXT.into(),
        }
    }

    /// Enter quick-edit (text files only). Returns `false` when not editable.
    pub fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.editor.is_some() {
            return true;
        }
        let Some(vfs) = self.vfs.clone() else { return false };
        if !self.body.editable() {
            return false;
        }
        match QuickEdit::open(vfs, &self.path) {
            Ok(q) => {
                if q.is_readonly() {
                    self.status = Some(("Read-only file".into(), true));
                }
                self.edit_doc = CodeDoc::new(&self.edit_lang(), q.text());
                self.editor = Some(q);
                window.focus(&self.focus);
                cx.notify();
                true
            }
            Err(e) => {
                self.status = Some((format!("Cannot edit: {e}"), true));
                cx.notify();
                false
            }
        }
    }

    /// Apply an edit closure to the session and refresh highlighting/dirty state.
    pub fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut QuickEdit)) {
        let lang = self.edit_lang();
        let Some(q) = self.editor.as_mut() else { return };
        let was_dirty = q.is_dirty();
        let before = q.text().len();
        f(q);
        if q.text().len() != before || q.is_dirty() != was_dirty {
            self.edit_doc = CodeDoc::new(&lang, q.text());
        }
        let (line, _) = q.cursor_line_col();
        let dirty = q.is_dirty();
        self.scroll.scroll_to_item(line, ScrollStrategy::Top);
        if dirty != was_dirty {
            cx.emit(PreviewEvent::DirtyChanged(dirty));
        }
        cx.notify();
    }

    /// `Cmd+S`.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let Some(q) = self.editor.as_mut() else { return };
        match q.save() {
            SaveOutcome::Saved => {
                self.status = Some(("Saved".into(), false));
                let text = q.text().to_string();
                self.body = doc::route(&self.path, text.as_bytes());
                cx.emit(PreviewEvent::Saved(self.path.clone()));
                cx.emit(PreviewEvent::DirtyChanged(false));
            }
            SaveOutcome::Clean => {}
            SaveOutcome::Failed(msg) => self.status = Some((msg, true)),
        }
        cx.notify();
    }

    /// Leave quick-edit (refused while dirty).
    pub fn stop_edit(&mut self, cx: &mut Context<Self>) {
        if self.is_dirty() {
            let hint = zenterm_view_api::platform::shortcut_hint("⌘S", "Ctrl+S");
            self.status = Some((format!("Unsaved changes — {hint} to save"), true));
        } else {
            self.editor = None;
            self.status = None;
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        use zenterm_view_api::platform::{is_input_paste, is_primary_edit_modifier};
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        if is_primary_edit_modifier(m.control, m.alt, m.platform) && ks.key == "s" {
            self.save(cx);
            cx.stop_propagation();
            return;
        }
        if self.editor.is_none() {
            let no_mod = if cfg!(target_os = "macos") {
                !m.platform
            } else {
                !m.platform && !m.control && !m.alt
            };
            if ks.key == "e" && no_mod && self.start_edit(window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if is_input_paste(&ks.key, m.control, m.alt, m.shift, m.platform) {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                && !text.is_empty()
            {
                self.edit(cx, |q| q.insert(&text));
            }
            cx.stop_propagation();
            return;
        }
        let handled = match ks.key.as_str() {
            "left" => Some(QuickEdit::move_left as fn(&mut QuickEdit)),
            "right" => Some(QuickEdit::move_right as fn(&mut QuickEdit)),
            "home" => Some(QuickEdit::move_home as fn(&mut QuickEdit)),
            "end" => Some(QuickEdit::move_end as fn(&mut QuickEdit)),
            "backspace" => Some(QuickEdit::backspace as fn(&mut QuickEdit)),
            "delete" => Some(QuickEdit::delete_forward as fn(&mut QuickEdit)),
            "enter" => Some(QuickEdit::newline as fn(&mut QuickEdit)),
            _ => None,
        };
        match (handled, ks.key.as_str()) {
            (Some(f), _) => self.edit(cx, f),
            (None, "up") => self.edit(cx, |q| q.move_vertical(-1)),
            (None, "down") => self.edit(cx, |q| q.move_vertical(1)),
            (None, "tab") => self.edit(cx, |q| q.insert("    ")),
            (None, "escape") => self.stop_edit(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn click_line(&mut self, line: usize, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = self.editor.as_ref() else { return };
        let Some(b) = self.body_bounds.get() else { return };
        let gutter = gutter_width(q.line_count(), self.char_w(window));
        let text = SharedString::from(self.edit_doc.line(line).to_string());
        let shaped = self.shape(text, window);
        let col = shaped.closest_index_for_x(x - b.left() - gutter);
        window.focus(&self.focus);
        self.edit(cx, |q| q.set_cursor_line_col(line, col));
    }

    fn char_w(&self, window: &Window) -> Pixels {
        let ts = window.text_system();
        let id = ts.resolve_font(&self.theme.mono_font());
        ts.ch_advance(id, self.theme.mono_size()).unwrap_or(px(8.0))
    }

    fn shape(&self, text: SharedString, window: &Window) -> gpui::ShapedLine {
        let run = TextRun {
            len: text.len(),
            font: self.theme.mono_font(),
            color: self.theme.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text, self.theme.mono_size(), &[run], None)
    }

    // ---- rendering ---------------------------------------------------------------------

    fn header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let th = &self.theme;
        let name = self.file_name().to_string();
        let editing = self.editor.is_some();
        let dirty = self.is_dirty();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(th.space(2))
            .h(px(32.0))
            .px(th.space(3))
            .bg(th.header)
            .border_b_1()
            .border_color(th.hairline_strong)
            .child(icon(glyph_for(&name, false), th))
            .child(
                div()
                    .font(th.ui_font(FontWeight::MEDIUM))
                    .text_color(th.text)
                    .whitespace_nowrap()
                    .child(name),
            )
            .when(dirty, |d| d.child(dot(6.0, th.warning)))
            .child(
                div()
                    .text_size(th.small_size())
                    .text_color(th.muted)
                    .whitespace_nowrap()
                    .child(if editing {
                        "editing".to_string()
                    } else {
                        self.body.label()
                    }),
            )
            .child(div().flex_1())
            .when_some(self.status.clone(), |d, (msg, err)| {
                d.child(
                    div()
                        .text_size(th.small_size())
                        .text_color(if err { th.error } else { th.success })
                        .whitespace_nowrap()
                        .child(msg),
                )
            })
            .when(!editing && self.body.editable() && self.vfs.is_some(), |d| {
                d.child(
                    button("edit", "Edit", th, true)
                        .tip("Quick edit (E)", th)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start_edit(window, cx);
                        })),
                )
            })
            .when(editing, |d| {
                d.child(
                    button("save", "Save", th, dirty)
                        .child(keycap(
                            zenterm_view_api::platform::shortcut_hint("⌘S", "Ctrl+S"),
                            th,
                        ))
                        .when(dirty, |b| b.on_click(cx.listener(|this, _, _, cx| this.save(cx)))),
                )
                .child(
                    button("done", "Done", th, true)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_edit(cx))),
                )
            })
            .when(self.closable, |d| {
                d.child(
                    icon_button("close", "✕", th, true)
                        .tip("Close preview", th)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PreviewEvent::Close))),
                )
            })
    }

    fn code_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let th = self.theme.clone();
        let editing = self.editor.is_some();
        let lines = if editing {
            self.edit_doc.lines.len()
        } else if let PreviewBody::Code(c) = &self.body {
            c.lines.len()
        } else {
            0
        };
        let gutter = gutter_width(lines, self.char_w(window));
        let entity = cx.entity();
        let focus = self.focus.clone();
        let bounds_cell = Rc::clone(&self.body_bounds);
        let list = uniform_list(
            "code-lines",
            lines,
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                let th = this.theme.clone();
                let cursor = this.editor.as_ref().map(|q| (q.cursor_line_col(), q.cursor()));
                let doc = if this.editor.is_some() {
                    &this.edit_doc
                } else if let PreviewBody::Code(c) = &this.body {
                    c
                } else {
                    return Vec::new();
                };
                range
                    .map(|i| {
                        let current = cursor.is_some_and(|((l, _), _)| l == i);
                        let row = code_row(doc, i, &th, gutter, current)
                            .id(("line", i))
                            .px(th.space(1));
                        let row = if let Some(((l, col), _)) = cursor.filter(|_| current) {
                            let prefix: SharedString =
                                doc.line(l)[..col.min(doc.line(l).len())].to_string().into();
                            let (font, size, color) = (th.mono_font(), th.mono_size(), th.focus);
                            let line_h = th.mono_line();
                            row.bg(th.selected).child(
                                canvas(
                                    |_, _, _| {},
                                    move |b, (), window, _| {
                                        let run = TextRun {
                                            len: prefix.len(),
                                            font,
                                            color,
                                            background_color: None,
                                            underline: None,
                                            strikethrough: None,
                                        };
                                        let x =
                                            window.text_system().shape_line(prefix, size, &[run], None).width;
                                        let origin = point(b.left() + gutter + x, b.top());
                                        window.paint_quad(fill(
                                            Bounds::new(origin, size_px(1.5, line_h)),
                                            color,
                                        ));
                                    },
                                )
                                .absolute()
                                .top_0()
                                .left(th.space(1))
                                .size_full(),
                            )
                        } else {
                            row
                        };
                        row.relative().when(this.editor.is_some(), |r| {
                            r.cursor_text().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                    this.click_line(i, ev.position.x, window, cx)
                                }),
                            )
                        })
                    })
                    .collect()
            }),
        )
        .track_scroll(self.scroll.clone())
        .size_full();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .py(th.space(2))
            .font(th.mono_font())
            .text_size(th.mono_size())
            .text_color(th.text)
            .child(list)
            .child(scrollbar(
                self.scroll.clone(),
                lines,
                th.mono_line(),
                th.muted.opacity(0.35),
            ))
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, (), window, cx| {
                        bounds_cell.set(Some(b));
                        if editing {
                            window.handle_input(&focus, ElementInputHandler::new(b, entity), cx);
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let th = self.theme.clone();
        if self.editor.is_some() {
            return self.code_body(window, cx).into_any_element();
        }
        match self.body.clone() {
            PreviewBody::Code(_) => self.code_body(window, cx).into_any_element(),
            PreviewBody::Markdown(d) => div()
                .id("md-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .max_w(px(760.0))
                        .px(th.space(6))
                        .py(th.space(5))
                        .text_size(th.ui_size())
                        .child(markdown::render_doc(&d, &th)),
                )
                .into_any_element(),
            PreviewBody::Csv(t) => csv_table(&t, &th).into_any_element(),
            PreviewBody::Image(r) => {
                let (w, h) = (r.width as f32, r.height as f32);
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(th.space(6))
                    .when_some(self.image.clone(), |d, im| {
                        d.child(
                            div()
                                .rounded(px(RADIUS_MD))
                                .border_1()
                                .border_color(th.hairline_strong)
                                .overflow_hidden()
                                .child(
                                    img(im)
                                        .max_w(px(w))
                                        .max_h(px(h))
                                        .w(px(w.min(640.0)))
                                        .h(px(h * (w.min(640.0) / w.max(1.0)))),
                                ),
                        )
                    })
                    .into_any_element()
            }
            PreviewBody::Hex(lines) => div()
                .id("hex")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(th.space(3))
                .font(th.mono_font())
                .text_size(th.small_size())
                .text_color(th.text_secondary)
                .children(lines.iter().map(|l| div().whitespace_nowrap().child(l.clone())))
                .into_any_element(),
            PreviewBody::Message { title, detail } => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(th.space(1))
                .child(
                    div()
                        .text_color(th.text_secondary)
                        .font_weight(FontWeight::MEDIUM)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(th.small_size())
                        .text_color(th.muted)
                        .child(detail),
                )
                .into_any_element(),
        }
    }
}

fn size_px(w: f32, h: Pixels) -> gpui::Size<Pixels> {
    size(px(w), h)
}

/// CSV table: header + rows, numeric cells right-aligned with tabular numerals.
fn csv_table(t: &zenterm_file_preview::CsvTable, th: &Theme) -> gpui::Stateful<gpui::Div> {
    let cols = t.headers.len().max(t.rows.first().map_or(0, Vec::len));
    let cell = |text: &str, header: bool, th: &Theme| {
        let numeric = !header && zenterm_file_preview::cell_number(text).is_some();
        div()
            .flex_1()
            .min_w(px(64.0))
            .px(th.space(3))
            .overflow_hidden()
            .whitespace_nowrap()
            .when(numeric, |d| {
                d.text_right().font(th.ui_tabular(FontWeight::NORMAL))
            })
            .child(text.to_string())
    };
    div()
        .id("csv")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(th.space(3))
        .child(
            div()
                .rounded(px(RADIUS_MD))
                .border_1()
                .border_color(th.hairline_strong)
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .h(th.row_height())
                        .items_center()
                        .bg(th.strip)
                        .font_weight(FontWeight::SEMIBOLD)
                        .children(
                            (0..cols).map(|c| cell(t.headers.get(c).map_or("", String::as_str), true, th)),
                        ),
                )
                .children(t.rows.iter().take(2_000).enumerate().map(|(r, row)| {
                    div()
                        .flex()
                        .h(th.row_height())
                        .items_center()
                        .border_t_1()
                        .border_color(th.hairline)
                        .when(r % 2 == 1, |d| d.bg(th.selected.opacity(0.5)))
                        .children((0..cols).map(|c| cell(row.get(c).map_or("", String::as_str), false, th)))
                })),
        )
}

impl Render for PreviewPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = self.theme.clone();
        let header = self.header(cx);
        let body = self.body(window, cx);
        div()
            .track_focus(&self.focus)
            .key_context("PreviewPane")
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(th.canvas)
            .font(th.ui_font(FontWeight::NORMAL))
            .text_size(th.ui_size())
            .text_color(th.text)
            .child(header)
            .child(body)
    }
}

impl EntityInputHandler for PreviewPane {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let q = self.editor.as_ref()?;
        let r = q.range_from_utf16(&range);
        *adjusted = Some(q.range_to_utf16(&r));
        Some(q.text()[r].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let q = self.editor.as_ref()?;
        let c = q.offset_to_utf16(q.cursor());
        Some(UTF16Selection {
            range: c..c,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let q = self.editor.as_ref()?;
        q.marked().map(|r| q.range_to_utf16(&r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, QuickEdit::unmark);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(q) = self.editor.as_ref() else { return };
        let r = range.map(|r| q.range_from_utf16(&r));
        self.edit(cx, |q| q.replace(r, text));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(q) = self.editor.as_ref() else { return };
        let r = range.map(|r| q.range_from_utf16(&r));
        self.edit(cx, |q| q.replace_and_mark(r, text));
    }

    fn bounds_for_range(
        &mut self,
        _range: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // Anchor the IME candidate window below the cursor line.
        let q = self.editor.as_ref()?;
        let (line, col) = q.cursor_line_col();
        let line_h = self.theme.mono_line();
        let top = self.scroll.0.borrow().base_handle.offset().y;
        let x = element_bounds.left()
            + gutter_width(q.line_count(), self.char_w(window))
            + self.char_w(window) * col as f32;
        let y = element_bounds.top() + self.theme.space(2) + line_h * line as f32 + top;
        Some(Bounds::new(point(x, y), size(px(2.0), line_h)))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// Construct a pane entity.
pub fn new_pane(
    path: &str,
    vfs: Option<Arc<dyn Vfs>>,
    theme: Theme,
    closable: bool,
    cx: &mut App,
) -> Entity<PreviewPane> {
    let path = path.to_string();
    cx.new(move |cx| PreviewPane::new(&path, vfs, theme, closable, cx))
}
