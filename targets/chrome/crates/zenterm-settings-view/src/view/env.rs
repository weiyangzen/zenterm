//! The Environment section: scope control, variable rows, effective preview and the
//! "applies to new terminals" note.

use super::icons::{Glyph, glyph};
use super::style::{RADIUS_MD, RADIUS_SM, Style};
use super::{Edit, Field, SaveStatus, SettingsView, Slot};
use crate::model::{EnvEditor, RowOp, ScopeKind, effective};
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, deferred, div, prelude::FluentBuilder, px,
};
use std::collections::HashMap;
use zenterm_config::env::{LayerKind, SECRET_MASK};

/// The §4 note, verbatim.
pub(crate) const FOOTER_NOTE: &str = "Applies to new terminals. Running shells are not changed.";
const NAME_W: f32 = 200.0;
const OP_W: f32 = 104.0;
const ROW_H: f32 = 32.0;
const FIELD_H: f32 = 26.0;
const MENU_W: f32 = 236.0;
#[cfg(target_os = "linux")]
const NO_KEYCHAIN: &str = "Secrets are stored in the OS keychain (macOS Keychain / Linux Secret Service / Windows Credential Manager), which is currently unavailable. Ensure an unlocked Secret Service daemon (e.g. gnome-keyring or KWallet) is running, or use a plain variable.";
#[cfg(not(target_os = "linux"))]
const NO_KEYCHAIN: &str = "Secrets are stored in the OS keychain (macOS Keychain / Linux Secret Service / Windows Credential Manager), which is currently unavailable. Use a plain variable, or keep the value in your shell profile.";

fn op_hint(op: RowOp) -> &'static str {
    match op {
        RowOp::Set => "Replace the value; ${NAME} expands",
        RowOp::Unset => "Remove it from the environment",
        RowOp::Prepend => {
            if cfg!(windows) {
                "Add paths in front, ';'-separated"
            } else {
                "Add paths in front, ':'-separated"
            }
        }
        RowOp::Append => {
            if cfg!(windows) {
                "Add paths at the end, ';'-separated"
            } else {
                "Add paths at the end, ':'-separated"
            }
        }
    }
}

fn layer_chip(k: LayerKind) -> &'static str {
    match k {
        LayerKind::Global => "GLOBAL",
        LayerKind::Tab => "TAB",
        LayerKind::Page => "PAGE",
    }
}

fn mask(s: &str) -> String {
    "•".repeat(s.chars().count())
}

impl SettingsView {
    pub(super) fn render_env(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let body: AnyElement = match self.slot(self.scope) {
            Slot::Missing => note(st, "Open a folder to give this layer a TAB and PAGE.").into_any_element(),
            Slot::Loading => note(st, "Loading…").into_any_element(),
            Slot::Failed(msg) => div()
                .p(px(s.sm + s.xs))
                .rounded(px(RADIUS_MD))
                .bg(st.error_bg)
                .text_size(px(st.small()))
                .text_color(st.text)
                .child(format!("Could not load this layer: {msg}"))
                .into_any_element(),
            Slot::Ready(_) => self.render_rows(st, cx),
        };
        st.card()
            .child(self.env_header(st))
            .child(self.scope_control(st, cx))
            .child(self.render_paste(st, cx))
            .child(body)
            .child(self.render_preview(st))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .pt(px(s.xs))
                    .text_size(px(st.small()))
                    .text_color(st.muted)
                    .child(glyph(Glyph::Info, s.md + s.xxs, st.muted))
                    .child(FOOTER_NOTE),
            )
            .into_any_element()
    }

    fn env_header(&self, st: &Style) -> Div {
        let s = st.sp();
        let status: Option<(Option<Glyph>, String, gpui::Hsla)> = match self.slot(self.scope) {
            Slot::Ready(l) => match &l.status {
                SaveStatus::Clean => None,
                SaveStatus::Saving => Some((None, "Saving…".into(), st.muted)),
                SaveStatus::Saved => Some((Some(Glyph::Check), "Saved".into(), st.success)),
                SaveStatus::Invalid => Some((
                    None,
                    "Fix the highlighted rows; the others are saved".into(),
                    st.warning,
                )),
                SaveStatus::Failed(m) => Some((None, format!("Not saved: {m}"), st.error)),
            },
            _ => None,
        };
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(s.md))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(s.xxs))
                    .child(div().font_weight(st.medium()).child("Environment"))
                    .child(
                        div()
                            .text_size(px(st.small()))
                            .text_color(st.muted)
                            .child("Layered GLOBAL → TAB → PAGE; the most specific layer wins."),
                    ),
            )
            .when_some(status, |d, (g, text, color)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(s.xs))
                        .max_w(px(320.0))
                        .text_size(px(st.small()))
                        .text_color(color)
                        .when_some(g, |d, g| d.child(glyph(g, s.md, color)))
                        .child(div().truncate().child(text)),
                )
            })
    }

    fn scope_control(&self, st: &Style, cx: &mut Context<Self>) -> Div {
        let s = st.sp();
        let segments = ScopeKind::ALL.into_iter().enumerate().map(|(i, k)| {
            let active = k == self.scope;
            let missing = matches!(self.slot(k), Slot::Missing);
            let name = self.ctx.layer_ref(k).map(|r| r.name.clone());
            let seg = div()
                .id(("scope", i))
                .debug_selector(|| format!("settings-scope-{}", k.label()))
                .flex()
                .items_center()
                .gap(px(s.xs + s.xxs))
                .h(px(FIELD_H))
                .px(px(s.md))
                .min_w_0()
                .rounded(px(RADIUS_MD))
                .text_size(px(st.small()))
                .child(div().flex_none().font_weight(st.medium()).child(k.label()))
                .when_some(name, |d, n| {
                    d.child(div().min_w_0().max_w(px(180.0)).truncate().child(n))
                });
            let seg = if active {
                seg.bg(st.card)
                    .border_1()
                    .border_color(st.hairline_strong)
                    .shadow_sm()
                    .text_color(st.text)
            } else if missing {
                seg.text_color(st.muted.opacity(0.6))
            } else {
                st.hover_bg(seg.text_color(st.text_secondary).cursor_pointer())
            };
            seg.on_click(cx.listener(move |this, _, _, cx| this.select_scope(k, cx)))
        });
        let caption = match self.scope {
            ScopeKind::Global => "Every terminal. Stored in settings.toml.".to_owned(),
            ScopeKind::Tab => "Every page of this tab (Layer 1).".to_owned(),
            ScopeKind::Page => "Only this page (Layer 2).".to_owned(),
        };
        div()
            .flex()
            .items_center()
            .gap(px(s.md))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .p(px(s.xxs))
                    .gap(px(s.xxs))
                    .rounded(px(RADIUS_MD + s.xxs))
                    .bg(st.field)
                    .border_1()
                    .border_color(st.hairline)
                    .children(segments),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(st.small()))
                    .text_color(st.muted)
                    .child(caption),
            )
    }

    fn render_rows(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let Some(ed) = self.editor().cloned() else {
            return div().into_any_element();
        };
        let errors: HashMap<usize, String> = ed.to_entries().err().unwrap_or_default().into_iter().collect();
        let header = div()
            .flex()
            .items_center()
            .gap(px(s.sm))
            .px(px(s.xxs))
            .text_size(px(st.small()))
            .text_color(st.muted)
            .child(div().w(px(NAME_W)).child("Name"))
            .child(div().w(px(OP_W)).child("Operation"))
            .child(div().flex_1().child("Value"));
        let mut list = div().flex().flex_col();
        if ed.rows().is_empty() {
            list = list.child(note(st, "No variables in this layer yet."));
        }
        for i in 0..ed.rows().len() {
            list = list.child(self.render_row(st, &ed, i, errors.get(&i).cloned(), cx));
        }
        let add = st
            .hover_bg(
                div()
                    .id("add-variable")
                    .debug_selector(|| "settings-add-variable".to_owned())
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(s.xs + s.xxs))
                    .h(px(FIELD_H))
                    .px(px(s.sm))
                    .rounded(px(RADIUS_MD))
                    .cursor_pointer()
                    .text_size(px(st.small()))
                    .font_weight(st.medium())
                    .text_color(st.accent)
                    .child(glyph(Glyph::Plus, s.md, st.accent))
                    .child("Add variable"),
            )
            .on_click(cx.listener(|this, _, window, cx| this.add_row(window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(s.xs))
            .when(!ed.rows().is_empty(), |d| d.child(header))
            .child(list)
            .child(
                div().flex().items_center().gap(px(s.sm)).child(add).child(
                    st.button("copy-bash", "Copy as bash", !ed.rows().is_empty())
                        .debug_selector(|| "settings-copy-bash".to_owned())
                        .on_click(cx.listener(|this, _, _, cx| this.copy_layer_as_bash(cx))),
                ),
            )
            .into_any_element()
    }

    fn render_row(
        &self,
        st: &Style,
        ed: &EnvEditor,
        i: usize,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = st.sp();
        let row = &ed.rows()[i];
        let editing = self.edit.as_ref().filter(|e| e.row == i);
        let name_edit = editing.filter(|e| e.field == Field::Name);
        let value_edit = editing.filter(|e| e.field == Field::Value);

        let name_cell = {
            let content: AnyElement = match name_edit {
                Some(e) => caret_text(st, e, false),
                None if row.name.is_empty() => div().text_color(st.muted).child("NAME").into_any_element(),
                None => div().truncate().child(row.name.clone()).into_any_element(),
            };
            field(st, ("name", i), name_edit.is_some(), error.is_some())
                .debug_selector(|| format!("settings-name-{i}"))
                .w(px(NAME_W))
                .child(content)
                .when(name_edit.is_some(), |d| {
                    d.on_mouse_down_out(commit_on_press_elsewhere(cx))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.begin_edit(i, Field::Name, window, cx)))
        };

        let op = row.op;
        let menu_open = self.op_menu == Some(i);
        let op_cell = div()
            .relative()
            .w(px(OP_W))
            .flex_none()
            .child(
                st.hover_bg(
                    div()
                        .id(("op", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(FIELD_H))
                        .px(px(s.sm))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(if menu_open { st.accent } else { st.hairline })
                        .cursor_pointer()
                        .font_family(st.mono())
                        .text_size(px(st.small()))
                        .text_color(st.text_secondary)
                        .child(op.label())
                        .child(glyph(Glyph::ChevronDown, s.md, st.muted)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.commit_edit(cx);
                    this.toggle_op_menu(i);
                    cx.notify();
                })),
            )
            .when(menu_open, |d| d.child(self.op_menu(st, i, op, cx)));

        let value_cell = {
            let content: AnyElement = match (value_edit, row.op) {
                (Some(e), _) => caret_text(st, e, row.secret),
                (None, RowOp::Unset) => div()
                    .italic()
                    .text_color(st.muted)
                    .child("removed from the environment")
                    .into_any_element(),
                (None, _) if row.secret && ed.is_stored_secret(i) && row.value.is_empty() => div()
                    .flex()
                    .gap(px(s.sm))
                    .child(SECRET_MASK)
                    .child(div().text_color(st.muted).child("in keychain"))
                    .into_any_element(),
                (None, _) if row.secret => div().child(ed.display_value(i)).into_any_element(),
                (None, op) if row.value.is_empty() => div()
                    .text_color(st.muted)
                    .child(match op {
                        RowOp::Prepend | RowOp::Append => {
                            if cfg!(windows) {
                                r"C:\path\one;C:\path\two"
                            } else {
                                "/path/one:/path/two"
                            }
                        }
                        _ => "value",
                    })
                    .into_any_element(),
                (None, _) => div().truncate().child(row.value.clone()).into_any_element(),
            };
            let mut cell = field(st, ("value", i), value_edit.is_some(), error.is_some())
                .debug_selector(|| format!("settings-value-{i}"))
                .flex_1()
                .justify_between()
                .child(div().flex_1().min_w_0().overflow_hidden().child(content));
            if row.secret {
                let tip = match value_edit.map(|e| e.buf.text()).filter(|t| !t.is_empty()) {
                    Some(t) => t.to_owned(),
                    None if !row.value.is_empty() => row.value.clone(),
                    None => "Stored in the keychain. It is never shown; type to replace it.".to_owned(),
                };
                cell = cell.child(
                    st.tip(
                        div()
                            .id(("reveal", i))
                            .flex_none()
                            .child(glyph(Glyph::Eye, s.md + s.xxs, st.muted)),
                        tip,
                    ),
                );
            }
            if row.op == RowOp::Unset {
                cell = cell.bg(st.card).cursor_default();
            }
            if value_edit.is_some() {
                cell = cell.on_mouse_down_out(commit_on_press_elsewhere(cx));
            }
            cell.on_click(
                cx.listener(move |this, _, window, cx| this.begin_edit(i, Field::Value, window, cx)),
            )
        };

        let secret_ok = self.secrets_available;
        let lock = st
            .icon_button(
                ("secret", i),
                glyph(
                    if row.secret { Glyph::Lock } else { Glyph::Unlock },
                    s.md + s.xxs,
                    if row.secret { st.accent } else { st.muted },
                ),
                secret_ok,
            )
            .when(row.secret, |d| d.bg(st.accent_tint));
        let lock = st.tip(
            lock,
            if !secret_ok {
                NO_KEYCHAIN.to_owned()
            } else if row.secret {
                "Secret: kept in the keychain, masked everywhere. Click to make it plain.".to_owned()
            } else {
                "Make secret: keep the value in the keychain only.".to_owned()
            },
        );
        let lock = if secret_ok {
            let on = !row.secret;
            lock.on_click(cx.listener(move |this, _, _, cx| this.mutate(cx, |e| e.set_secret(i, on))))
        } else {
            lock
        };
        let delete = st
            .tip(
                st.icon_button(("delete", i), glyph(Glyph::Close, s.md, st.muted), true),
                if row.name.is_empty() {
                    "Delete row".to_owned()
                } else {
                    format!("Delete {}", row.name)
                },
            )
            .on_click(cx.listener(move |this, _, _, cx| this.mutate(cx, |e| e.remove(i))));

        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(st.hairline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .h(px(ROW_H))
                    .px(px(s.xxs))
                    .child(name_cell)
                    .child(op_cell)
                    .child(value_cell)
                    .child(lock)
                    .child(delete),
            )
            .when_some(error, |d, m| {
                d.child(
                    div()
                        .pl(px(s.xxs))
                        .pb(px(s.xs + s.xxs))
                        .text_size(px(st.small()))
                        .text_color(st.error)
                        .child(m),
                )
            })
    }

    fn op_menu(&self, st: &Style, row: usize, current: RowOp, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let items = RowOp::ALL.into_iter().enumerate().map(|(n, op)| {
            st.hover_bg(
                div()
                    .id(("op-item", n))
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .px(px(s.sm))
                    .py(px(s.xs))
                    .rounded(px(RADIUS_SM))
                    .cursor_pointer()
                    .child(
                        div()
                            .w(px(s.md))
                            .flex_none()
                            .when(op == current, |d| d.child(glyph(Glyph::Check, s.md, st.accent))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(st.mono())
                                    .text_size(px(st.small()))
                                    .text_color(st.text)
                                    .child(op.label()),
                            )
                            .child(
                                div()
                                    .text_size(px(st.small()))
                                    .text_color(st.muted)
                                    .child(op_hint(op)),
                            ),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.mutate(cx, |e| e.set_op(row, op))))
        });
        deferred(
            div()
                .id("op-menu")
                .absolute()
                .top(px(FIELD_H + s.xs))
                .left_0()
                .w(px(MENU_W))
                .p(px(s.xs))
                .flex()
                .flex_col()
                .gap(px(s.xxs))
                .rounded(px(RADIUS_MD))
                .bg(st.elevated)
                .border_1()
                .border_color(st.hairline_strong)
                .shadow_lg()
                .children(items)
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dismiss_op_menu();
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
        )
        .with_priority(1)
        .into_any_element()
    }

    fn render_preview(&self, st: &Style) -> Div {
        let s = st.sp();
        let layers: Vec<(LayerKind, zenterm_config::env::EnvLayer)> = ScopeKind::ALL
            .into_iter()
            .filter_map(|k| match self.slot(k) {
                Slot::Ready(l) => Some((k.layer(), l.editor.preview_layer())),
                _ => None,
            })
            .collect();
        let refs: Vec<(LayerKind, &zenterm_config::env::EnvLayer)> =
            layers.iter().map(|(k, l)| (*k, l)).collect();
        let res = effective(&refs, &self.opts.home);
        let title = match self.ctx.layer_ref(ScopeKind::Page) {
            Some(p) => format!("Effective for this PAGE · {}", p.name),
            None => "Effective for this PAGE".to_owned(),
        };
        let mut rows = div().flex().flex_col();
        if res.vars.is_empty() {
            rows = rows.child(note(
                st,
                "No overrides: new terminals inherit zenterm's environment unchanged.",
            ));
        }
        for v in &res.vars {
            let value: AnyElement = match (&v.value, v.secret) {
                (None, _) => div()
                    .italic()
                    .text_color(st.muted)
                    .child("unset")
                    .into_any_element(),
                (Some(_), true) => div().child(SECRET_MASK).into_any_element(),
                (Some(val), false) => div().truncate().child(val.clone()).into_any_element(),
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .h(px(FIELD_H))
                    .font_family(st.mono())
                    .text_size(px(st.small()))
                    .child(
                        div()
                            .w(px(NAME_W))
                            .flex_none()
                            .truncate()
                            .text_color(st.text)
                            .child(v.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_color(st.text_secondary)
                            .child(value),
                    )
                    .child(st.chip(layer_chip(v.layer), v.layer == LayerKind::Page)),
            );
        }
        div()
            .debug_selector(|| "settings-preview".to_owned())
            .flex()
            .flex_col()
            .gap(px(s.xs))
            .p(px(s.md))
            .rounded(px(RADIUS_MD))
            .bg(st.field)
            .border_1()
            .border_color(st.hairline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(s.md))
                    .child(
                        div()
                            .font_weight(st.medium())
                            .text_size(px(st.small()))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(st.small()))
                            .text_color(st.muted)
                            .child("On top of the inherited environment"),
                    ),
            )
            .child(rows)
            .children(res.warnings.iter().map(|w| {
                div()
                    .text_size(px(st.small()))
                    .text_color(st.warning)
                    .child(w.to_string())
            }))
    }
}

/// Listener for the field being edited: a press anywhere outside it (elsewhere on the page,
/// the tab bar, another pane, the overlay scrim, the pane's close button) commits and saves
/// the field. It runs in the capture phase, before whatever the press then does, e.g.
/// closing the page.
fn commit_on_press_elsewhere(
    cx: &mut Context<SettingsView>,
) -> impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static {
    cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.commit_edit(cx))
}

/// A muted one-line note.
fn note(st: &Style, text: &'static str) -> Div {
    div()
        .py(px(st.sp().sm))
        .text_size(px(st.small()))
        .text_color(st.muted)
        .child(text)
}

/// An editable cell frame (mono text, hairline border; accent ring while editing).
fn field(st: &Style, id: (&'static str, usize), editing: bool, invalid: bool) -> gpui::Stateful<Div> {
    let s = st.sp();
    let border = if editing {
        st.accent
    } else if invalid {
        st.error.opacity(0.7)
    } else {
        st.hairline
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(s.xs))
        .min_w_0()
        .h(px(FIELD_H))
        .px(px(s.sm))
        .rounded(px(RADIUS_SM))
        .bg(if editing { st.card } else { st.field })
        .border_1()
        .border_color(border)
        .when(editing, |d| {
            d.shadow(vec![gpui::BoxShadow {
                color: st.accent_tint,
                offset: gpui::point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
            }])
        })
        .cursor_text()
        .font_family(st.mono())
        .text_size(px(st.small()))
        .text_color(st.text)
        .whitespace_nowrap()
}

/// The edit buffer with a caret (masked for secrets).
fn caret_text(st: &Style, e: &Edit, secret: bool) -> AnyElement {
    let (a, b) = e.buf.split();
    let (a, b) = if secret {
        (mask(a), mask(b))
    } else {
        (a.to_owned(), b.to_owned())
    };
    div()
        .flex()
        .items_center()
        .overflow_hidden()
        .child(div().flex_none().child(a))
        .child(div().flex_none().w(px(1.5)).h(px(st.small() + 2.0)).bg(st.accent))
        .child(div().flex_none().child(b))
        .into_any_element()
}
