//! The **Paste bash** box of the Environment section (`blueprints/V131_ENV_PASTE_SPEC.md` §2.2):
//! a multi-line box, live lint lines, a parsed preview and one-click import into the layers.

use super::input::KeyOutcome;
use super::style::{RADIUS_MD, RADIUS_SM, Style};
use super::{SettingsView, Slot};
use crate::model::{MergeStatus, ScopeKind};
use gpui::{
    AnyElement, ClipboardItem, Context, Div, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use zenterm_config::env::{EnvOp, Import, ImportedVar, LayerKind, SECRET_MASK, Severity, parse_bash};

/// Placeholder shown in the empty box.
pub(crate) const PLACEHOLDER: &str = "# Paste lines from .zshrc, .env or a README, e.g.\nexport OPENAI_API_KEY=sk-…\nexport PATH=\"$HOME/.cargo/bin:$PATH\"\n# @page\nexport RUST_LOG=debug";
const LINE_H: f32 = 18.0;
const MIN_LINES: usize = 4;
const MAX_LINES: usize = 12;
const GUTTER_W: f32 = 28.0;

/// The Paste bash box as tests and diagnostics see it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasteState {
    /// The text in the box.
    pub text: String,
    /// The box has the keyboard.
    pub focused: bool,
    /// `(line, severity, code)` of every lint finding, in line order.
    pub diagnostics: Vec<(usize, &'static str, &'static str)>,
    /// `(name, layer, op, shown value, new|changed|same)` of every importable variable.
    pub preview: Vec<(String, &'static str, &'static str, String, &'static str)>,
    /// How many variables Import would add or change.
    pub importable: usize,
    /// The last import / copy message.
    pub status: Option<String>,
}

fn scope_of(k: LayerKind) -> ScopeKind {
    match k {
        LayerKind::Global => ScopeKind::Global,
        LayerKind::Tab => ScopeKind::Tab,
        LayerKind::Page => ScopeKind::Page,
    }
}

fn op_label(op: &EnvOp) -> &'static str {
    match op {
        EnvOp::Set(_) | EnvOp::Secret => "set",
        EnvOp::Unset => "unset",
        EnvOp::Prepend(_) => "prepend",
        EnvOp::Append(_) => "append",
    }
}

fn shown(v: &ImportedVar) -> String {
    if v.secret {
        return SECRET_MASK.to_owned();
    }
    match &v.op {
        EnvOp::Set(x) => x.clone(),
        EnvOp::Unset | EnvOp::Secret => String::new(),
        EnvOp::Prepend(i) | EnvOp::Append(i) => i.join(":"),
    }
}

/// One lint line: the parser's findings plus the view's own (missing layer, no keychain).
#[derive(Clone, Debug)]
pub(crate) struct Lint {
    pub line: usize,
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
}

impl SettingsView {
    /// The parse of the box (cached per text).
    pub(crate) fn paste_import(&self) -> Import {
        let text = self.paste.text();
        let mut cache = self.paste_cache.borrow_mut();
        if let Some((t, imp)) = cache.as_ref()
            && t == text
        {
            return imp.clone();
        }
        let imp = parse_bash(text);
        *cache = Some((text.to_owned(), imp.clone()));
        imp
    }

    /// The scope a pasted variable lands in.
    fn target(&self, v: &ImportedVar) -> ScopeKind {
        v.layer.map(scope_of).unwrap_or(self.scope)
    }

    /// Lint lines and the importable variables (with their target scope).
    pub(crate) fn paste_plan(&self) -> (Vec<Lint>, Vec<(ScopeKind, ImportedVar)>) {
        let imp = self.paste_import();
        let mut lints: Vec<Lint> = imp
            .diagnostics
            .iter()
            .map(|d| Lint {
                line: d.line,
                severity: d.severity,
                code: d.code,
                message: d.message.clone(),
            })
            .collect();
        let mut ok = Vec::new();
        for v in &imp.vars {
            let k = self.target(v);
            if !matches!(self.slot(k), Slot::Ready(_)) {
                let why = match self.slot(k) {
                    Slot::Missing => {
                        format!("no {} in this Settings page: open Settings from a {0}", k.label())
                    }
                    _ => format!("the {} layer is not loaded", k.label()),
                };
                lints.push(Lint {
                    line: v.line,
                    severity: Severity::Error,
                    code: "no-layer",
                    message: format!("`{}`: {why}", v.name),
                });
                continue;
            }
            if v.secret && !self.secrets_available {
                lints.push(Lint {
                    line: v.line,
                    severity: Severity::Warning,
                    code: "secret-plain",
                    message: format!(
                        "`{}` looks secret but there is no keychain here: imported as a plain value",
                        v.name
                    ),
                });
            }
            ok.push((k, v.clone()));
        }
        lints.sort_by_key(|l| l.line);
        (lints, ok)
    }

    fn status_of(&self, k: ScopeKind, v: &ImportedVar) -> MergeStatus {
        match self.slot(k) {
            Slot::Ready(l) => l.editor.import_status(v),
            _ => MergeStatus::New,
        }
    }

    /// The box as tests see it.
    pub(crate) fn paste_state(&self) -> PasteState {
        let (lints, ok) = self.paste_plan();
        let preview: Vec<_> = ok
            .iter()
            .map(|(k, v)| {
                let st = self.status_of(*k, v);
                (v.name.clone(), k.label(), op_label(&v.op), shown(v), st.label())
            })
            .collect();
        let importable = preview
            .iter()
            .filter(|p| p.4 != MergeStatus::Same.label())
            .count();
        PasteState {
            text: self.paste.text().to_owned(),
            focused: self.paste_focused,
            diagnostics: lints
                .iter()
                .map(|l| (l.line, l.severity.label(), l.code))
                .collect(),
            preview,
            importable,
            status: self.paste_status.clone(),
        }
    }

    pub(crate) fn focus_paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit(cx);
        self.op_menu = None;
        self.paste_focused = true;
        window.focus(&self.focus);
        cx.notify();
    }

    /// Import every importable variable into its layer (merge; one save per touched layer).
    pub(crate) fn import_paste(&mut self, cx: &mut Context<Self>) {
        self.commit_edit(cx);
        let (lints, ok) = self.paste_plan();
        if ok.is_empty() {
            return;
        }
        let error_lines: std::collections::BTreeSet<usize> = lints
            .iter()
            .filter(|l| l.severity == Severity::Error)
            .map(|l| l.line)
            .collect();
        let secrets = self.secrets_available;
        let mut parts = Vec::new();
        let mut total = 0;
        for k in ScopeKind::ALL {
            let vars: Vec<&ImportedVar> = ok.iter().filter(|(t, _)| *t == k).map(|(_, v)| v).collect();
            if vars.is_empty() {
                continue;
            }
            let n = match self.ready_mut(k) {
                Some(st) => st.editor.merge(&vars, secrets),
                None => 0,
            };
            total += n;
            parts.push(format!("{} {}", k.label(), vars.len()));
            self.save(k, cx);
        }
        self.paste_status = Some(if total == 0 {
            "Nothing new: every variable is already set this way".to_owned()
        } else {
            format!("Imported {} → {}", ok.len(), parts.join(" · "))
        });
        let left: Vec<&str> = self
            .paste
            .text()
            .split('\n')
            .enumerate()
            .filter(|(i, _)| error_lines.contains(&(i + 1)))
            .map(|(_, l)| l)
            .collect();
        let left = left.join("\n");
        self.paste.clear();
        self.paste.insert(&left);
        cx.notify();
    }

    /// A key press while the box has the keyboard.
    pub(super) fn paste_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        if zenterm_view_api::platform::is_input_paste(&ks.key, m.control, m.alt, m.shift, m.platform) {
            if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx) {
                self.paste.insert(&text);
                self.paste_status = None;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        let primary = zenterm_view_api::platform::is_primary_edit_modifier(m.control, m.alt, m.platform);
        let allow_text =
            zenterm_view_api::platform::is_text_input_char_modifier(m.control, m.alt, m.platform);
        if primary && ks.key.eq_ignore_ascii_case("c") {
            if !self.paste.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(self.paste.text().to_owned()));
            }
            cx.stop_propagation();
            return;
        }
        if primary && ks.key.eq_ignore_ascii_case("a") {
            cx.stop_propagation();
            return;
        }
        match self
            .paste
            .key(&ks.key, ks.key_char.as_deref(), primary, allow_text)
        {
            KeyOutcome::Edited => {
                self.paste_status = None;
                cx.notify();
            }
            KeyOutcome::Commit => self.import_paste(cx),
            KeyOutcome::Cancel => {
                self.paste_focused = false;
                cx.notify();
            }
            KeyOutcome::Next | KeyOutcome::Ignored => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn copy_layer_as_bash(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = self.editor() else { return };
        let text = ed.to_bash();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.paste_status = Some(format!("Copied {} as bash", self.scope.label()));
        cx.notify();
    }

    pub(super) fn render_paste(&mut self, st: &Style, cx: &mut Context<Self>) -> AnyElement {
        let s = st.sp();
        let (lints, ok) = self.paste_plan();
        let focused = self.paste_focused;
        let text = self.paste.text().to_owned();
        let lines: Vec<&str> = text.split('\n').collect();
        let (caret_line, caret_col) = self.paste.caret_pos();
        let showing_placeholder = text.is_empty() && !focused;
        let line_count = if text.is_empty() {
            PLACEHOLDER.split('\n').count()
        } else {
            lines.len()
        };
        let visible = line_count.clamp(MIN_LINES, MAX_LINES);
        let bad: Vec<(usize, Severity)> = lints.iter().map(|l| (l.line, l.severity)).collect();
        let worst = |n: usize| bad.iter().filter(|(l, _)| *l == n).map(|(_, s)| *s).min();
        let mut body = div().flex().flex_col().min_w_0();
        if showing_placeholder {
            body = body.child(
                div().text_color(st.muted).whitespace_normal().children(
                    PLACEHOLDER
                        .split('\n')
                        .map(|l| div().h(px(LINE_H)).child(l.to_owned())),
                ),
            );
        } else {
            for (i, l) in lines.iter().enumerate() {
                let n = i + 1;
                let tint = match worst(n) {
                    Some(Severity::Error) => Some(st.error.opacity(0.10)),
                    Some(Severity::Warning) => Some(st.warning.opacity(0.10)),
                    _ => None,
                };
                let gutter = div()
                    .flex_none()
                    .w(px(GUTTER_W))
                    .pr(px(s.xs))
                    .flex()
                    .justify_end()
                    .text_color(st.muted.opacity(0.7))
                    .child(n.to_string());
                let content: AnyElement = if focused && i == caret_line {
                    let mut chars = l.chars();
                    let a: String = chars.by_ref().take(caret_col).collect();
                    let b: String = chars.collect();
                    div()
                        .flex()
                        .items_center()
                        .child(div().flex_none().child(a))
                        .child(div().flex_none().w(px(1.5)).h(px(LINE_H - 4.0)).bg(st.accent))
                        .child(div().flex_none().child(b))
                        .into_any_element()
                } else {
                    div().child(l.replace('\t', "    ")).into_any_element()
                };
                body = body.child(
                    div()
                        .flex()
                        .h(px(LINE_H))
                        .items_center()
                        .whitespace_nowrap()
                        .when_some(tint, |d, t| d.bg(t))
                        .child(gutter)
                        .child(div().min_w_0().overflow_hidden().child(content)),
                );
            }
        }
        let boxed = div()
            .id("paste-box")
            .debug_selector(|| "settings-paste-box".to_owned())
            .w_full()
            .h(px(visible as f32 * LINE_H + 2.0 * s.sm + 2.0))
            .overflow_y_scroll()
            .p(px(s.sm))
            .rounded(px(RADIUS_MD))
            .bg(if focused { st.card } else { st.field })
            .border_1()
            .border_color(if focused { st.accent } else { st.hairline })
            .when(focused, |d| {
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
            .child(body)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.focus_paste(window, cx);
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if this.paste_focused {
                    this.paste_focused = false;
                    cx.notify();
                }
            }));
        let importable: Vec<_> = ok
            .iter()
            .filter(|(k, v)| self.status_of(*k, v) != MergeStatus::Same)
            .collect();
        let n = importable.len();
        let import = {
            let label = match n {
                0 => "Import".to_owned(),
                1 => "Import 1 variable".to_owned(),
                n => format!("Import {n} variables"),
            };
            let b = div()
                .id("paste-import")
                .debug_selector(|| "settings-paste-import".to_owned())
                .flex()
                .flex_none()
                .items_center()
                .h(px(s.lg + s.sm))
                .px(px(s.md))
                .rounded(px(RADIUS_MD))
                .text_size(px(st.small()))
                .font_weight(st.medium())
                .whitespace_nowrap()
                .child(label)
                .child(
                    div()
                        .ml(px(s.sm))
                        .text_color(st.muted)
                        .child(zenterm_view_api::platform::shortcut_hint("⌘↩", "Ctrl+Enter")),
                );
            if n > 0 {
                b.bg(st.accent)
                    .text_color(gpui::white())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.import_paste(cx)))
            } else {
                b.bg(st.field).text_color(st.muted.opacity(0.6))
            }
        };
        let clear = st
            .button("paste-clear", "Clear", !self.paste.is_empty())
            .debug_selector(|| "settings-paste-clear".to_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                this.paste.clear();
                this.paste_status = None;
                cx.notify();
            }));
        let status = self.paste_status.clone();
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(s.sm))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(s.xxs))
                            .child(div().font_weight(st.medium()).child("Paste bash"))
                            .child(div().text_size(px(st.small())).text_color(st.muted).child(
                                "export / unset lines go to the selected layer; # @global, # @tab, # @page switch layers. Nothing is run.",
                            )),
                    ),
            )
            .child(boxed);
        if !lints.is_empty() {
            card = card.child(self.render_lints(st, &lints));
        }
        if !ok.is_empty() {
            card = card.child(self.render_import_preview(st, &ok));
        }
        card.child(
            div()
                .flex()
                .items_center()
                .gap(px(s.sm))
                .child(import)
                .child(clear)
                .when_some(status, |d, m| {
                    d.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(st.small()))
                            .text_color(st.success)
                            .child(m),
                    )
                }),
        )
        .into_any_element()
    }

    fn render_lints(&self, st: &Style, lints: &[Lint]) -> AnyElement {
        let s = st.sp();
        div()
            .id("paste-lints")
            .flex()
            .flex_col()
            .gap(px(s.xxs))
            .max_h(px(6.0 * LINE_H))
            .overflow_y_scroll()
            .text_size(px(st.small()))
            .children(lints.iter().map(|l| {
                let color = match l.severity {
                    Severity::Error => st.error,
                    Severity::Warning => st.warning,
                    Severity::Info => st.muted,
                };
                div()
                    .flex()
                    .gap(px(s.sm))
                    .child(
                        div()
                            .flex_none()
                            .w(px(84.0))
                            .font_family(st.mono())
                            .text_color(color)
                            .child(format!("L{} · {}", l.line, l.severity.label())),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_color(st.text_secondary)
                            .child(l.message.clone()),
                    )
            }))
            .into_any_element()
    }

    fn render_import_preview(&self, st: &Style, ok: &[(ScopeKind, ImportedVar)]) -> Div {
        let s = st.sp();
        div()
            .flex()
            .flex_col()
            .gap(px(s.xxs))
            .p(px(s.sm))
            .rounded(px(RADIUS_SM))
            .border_1()
            .border_color(st.hairline)
            .children(ok.iter().map(|(k, v)| {
                let status = self.status_of(*k, v);
                let label: &'static str = k.label();
                div()
                    .flex()
                    .items_center()
                    .gap(px(s.sm))
                    .h(px(LINE_H + 2.0))
                    .text_size(px(st.small()))
                    .child(st.chip(label, *k == self.scope))
                    .child(
                        div()
                            .flex_none()
                            .w(px(180.0))
                            .truncate()
                            .font_family(st.mono())
                            .text_color(st.text)
                            .child(v.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(56.0))
                            .text_color(st.muted)
                            .child(op_label(&v.op)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(st.mono())
                            .text_color(st.text_secondary)
                            .child(shown(v)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(match status {
                                MergeStatus::New => st.success,
                                MergeStatus::Changed => st.warning,
                                MergeStatus::Same => st.muted,
                            })
                            .child(status.label()),
                    )
            }))
    }
}
