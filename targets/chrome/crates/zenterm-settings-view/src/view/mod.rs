//! The GPUI [`SettingsView`]: state, loading / saving through the [`EnvBackend`] off the UI
//! thread, inline editing and the page layout. Sections render in [`env`] and [`about`].

mod about;
mod env;
pub(crate) mod icons;
pub(crate) mod input;
pub(crate) mod style;

use crate::SettingsOptions;
use crate::about::ContactKind;
use crate::model::{EnvBackend, EnvEditor, RowOp, ScopeKind, SettingsContext};
use gpui::{
    AnyWindowHandle, ClipboardItem, Context, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Window, div, px,
};
use input::{KeyOutcome, LineBuffer};
use serde_json::Value;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use style::Style;
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, Placement, view_kind};

/// How long "Copied" stays next to a copied contact.
const COPIED_TTL: Duration = Duration::from_millis(1600);
/// Widest the page content grows.
const PAGE_MAX_W: f32 = 760.0;
/// Index of the About card among the scroll container's children.
const ABOUT_ITEM: usize = 2;

/// Save state of one layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SaveStatus {
    /// Nothing pending.
    Clean,
    /// `env.set` in flight.
    Saving,
    /// The last save succeeded.
    Saved,
    /// Some rows are invalid; nothing was saved.
    Invalid,
    /// The backend refused or failed.
    Failed(String),
}

/// A loaded layer.
#[derive(Debug)]
pub(crate) struct LayerState {
    pub editor: EnvEditor,
    /// The entries last persisted (secret values stripped).
    saved: Value,
    in_flight: bool,
    again: bool,
    pub status: SaveStatus,
}

/// One scope's layer.
#[derive(Debug)]
pub(crate) enum Slot {
    /// No TAB / PAGE context (e.g. no workspace open).
    Missing,
    Loading,
    Ready(LayerState),
    Failed(String),
}

/// Which cell is being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Value,
}

/// An inline edit in progress.
#[derive(Clone, Debug)]
pub(crate) struct Edit {
    pub row: usize,
    pub field: Field,
    pub buf: LineBuffer,
}

fn idx(k: ScopeKind) -> usize {
    match k {
        ScopeKind::Global => 0,
        ScopeKind::Tab => 1,
        ScopeKind::Page => 2,
    }
}

/// `entries` with secret values replaced by the marker (what the backend now holds).
fn strip_secret_values(mut entries: Value) -> Value {
    if let Some(m) = entries.as_object_mut() {
        for v in m.values_mut() {
            if let Some(o) = v.as_object_mut() {
                o.remove("value");
            }
        }
    }
    entries
}

/// The Settings page entity.
pub struct SettingsView {
    host: Rc<dyn ShellHostApi>,
    spec: BlockSpec,
    backend: Arc<dyn EnvBackend>,
    pub(crate) opts: SettingsOptions,
    pub(crate) ctx: SettingsContext,
    pub(crate) scope: ScopeKind,
    slots: [Slot; 3],
    pub(crate) edit: Option<Edit>,
    pub(crate) op_menu: Option<usize>,
    /// The op menu closed by a press outside it (row, when): the same press landing on
    /// that row's op button must not reopen it.
    dismissed: Option<(usize, Instant)>,
    pub(crate) copied: Option<ContactKind>,
    pub(crate) secrets_available: bool,
    focus: FocusHandle,
    style: Style,
    window: AnyWindowHandle,
    scroll: ScrollHandle,
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SettingsView {
    pub(crate) fn new(
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        backend: Arc<dyn EnvBackend>,
        opts: SettingsOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ctx = SettingsContext::from_meta(&spec.meta);
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |this, _window, cx| this.commit_edit(cx))
            .detach();
        let style = Style::new(host.tokens(cx), opts.pointer_effects);
        let slot = |k: ScopeKind| {
            if ctx.scope(k).is_some() {
                Slot::Loading
            } else {
                Slot::Missing
            }
        };
        let mut this = Self {
            slots: [
                slot(ScopeKind::Global),
                slot(ScopeKind::Tab),
                slot(ScopeKind::Page),
            ],
            scope: ctx.initial,
            secrets_available: backend.secrets_available(),
            host,
            spec,
            backend,
            opts,
            ctx,
            edit: None,
            op_menu: None,
            dismissed: None,
            copied: None,
            focus,
            style,
            window: window.window_handle(),
            scroll: ScrollHandle::new(),
        };
        if this.opts.initial_section == crate::Section::About {
            this.scroll.scroll_to_item(ABOUT_ITEM);
        }
        for k in ScopeKind::ALL {
            this.load(k, cx);
        }
        this
    }

    /// The block header: the edited scope.
    pub fn header(&self) -> BlockHeader {
        BlockHeader {
            title: "Settings".into(),
            location: Some(format!("Environment · {}", self.scope_title(self.scope))),
            status: BlockStatus::Idle,
            badge: None,
        }
    }

    /// The persistable spec.
    pub fn spec(&self) -> BlockSpec {
        self.spec.clone()
    }

    /// `GLOBAL`, `TAB: <name>` or `PAGE: <name>`.
    pub(crate) fn scope_title(&self, k: ScopeKind) -> String {
        match self.ctx.layer_ref(k) {
            Some(r) => format!("{}: {}", k.label(), r.name),
            None => k.label().to_owned(),
        }
    }

    pub(crate) fn slot(&self, k: ScopeKind) -> &Slot {
        &self.slots[idx(k)]
    }

    fn ready_mut(&mut self, k: ScopeKind) -> Option<&mut LayerState> {
        match &mut self.slots[idx(k)] {
            Slot::Ready(s) => Some(s),
            _ => None,
        }
    }

    /// The editor of the selected scope, if loaded.
    pub(crate) fn editor(&self) -> Option<&EnvEditor> {
        match self.slot(self.scope) {
            Slot::Ready(s) => Some(&s.editor),
            _ => None,
        }
    }

    // ----- loading / saving --------------------------------------------------------------

    fn load(&mut self, k: ScopeKind, cx: &mut Context<Self>) {
        let Some(scope) = self.ctx.scope(k) else { return };
        let backend = self.backend.clone();
        if self.opts.eager {
            let r = backend.get(&scope);
            self.loaded(k, r);
            return;
        }
        let task = cx.background_executor().spawn(async move { backend.get(&scope) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| {
                s.loaded(k, r);
                cx.notify();
            });
        })
        .detach();
    }

    fn loaded(&mut self, k: ScopeKind, r: anyhow::Result<zenterm_config::env::EnvLayer>) {
        self.slots[idx(k)] = match r {
            Ok(layer) => Slot::Ready(LayerState {
                editor: EnvEditor::from_layer(&layer),
                saved: layer.to_json(),
                in_flight: false,
                again: false,
                status: SaveStatus::Clean,
            }),
            Err(e) => {
                tracing::warn!(scope = k.label(), error = %format!("{e:#}"), "cannot load env layer");
                Slot::Failed(format!("{e:#}"))
            }
        };
    }

    /// Persist the selected layer if it is valid and changed (`env.set`, off the UI thread;
    /// saves are serialised per layer so the last edit always wins).
    fn save(&mut self, k: ScopeKind, cx: &mut Context<Self>) {
        let Some(scope) = self.ctx.scope(k) else { return };
        let backend = self.backend.clone();
        let Some(st) = self.ready_mut(k) else { return };
        let entries = match st.editor.to_entries() {
            Ok(e) => e,
            Err(_) => {
                st.status = SaveStatus::Invalid;
                cx.notify();
                return;
            }
        };
        if entries == st.saved {
            if st.status == SaveStatus::Invalid {
                st.status = SaveStatus::Clean;
            }
            cx.notify();
            return;
        }
        if st.in_flight {
            st.again = true;
            return;
        }
        st.in_flight = true;
        st.status = SaveStatus::Saving;
        cx.notify();
        let persisted = strip_secret_values(entries.clone());
        let task = cx
            .background_executor()
            .spawn(async move { backend.set(&scope, entries) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| s.saved(k, persisted, r, cx));
        })
        .detach();
    }

    fn saved(&mut self, k: ScopeKind, persisted: Value, r: anyhow::Result<()>, cx: &mut Context<Self>) {
        let Some(st) = self.ready_mut(k) else { return };
        st.in_flight = false;
        let ok = r.is_ok();
        match r {
            Ok(()) => {
                st.saved = persisted;
                st.editor.mark_saved();
                st.status = SaveStatus::Saved;
            }
            Err(e) => {
                tracing::warn!(scope = k.label(), error = %format!("{e:#}"), "env.set failed");
                st.status = SaveStatus::Failed(format!("{e:#}"));
            }
        }
        let again = std::mem::take(&mut st.again);
        if again {
            self.save(k, cx);
        }
        if ok {
            // Lets the shell refresh its ENV indicators and cached layers.
            let block_id = self.spec.block_id.clone();
            let (host, handle) = (self.host.clone(), self.window);
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    host.request(HostRequest::HeaderChanged { block_id }, window, cx)
                });
            });
        }
        cx.notify();
    }

    // ----- editing -----------------------------------------------------------------------

    pub(crate) fn select_scope(&mut self, k: ScopeKind, cx: &mut Context<Self>) {
        if matches!(self.slot(k), Slot::Missing) {
            return;
        }
        self.commit_edit(cx);
        self.op_menu = None;
        self.scope = k;
        cx.notify();
    }

    pub(crate) fn begin_edit(
        &mut self,
        row: usize,
        field: Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_edit(cx);
        self.op_menu = None;
        let Some(ed) = self.editor() else { return };
        let Some(r) = ed.rows().get(row) else { return };
        if field == Field::Value && r.op == RowOp::Unset {
            return;
        }
        let text = match field {
            Field::Name => r.name.clone(),
            Field::Value => r.value.clone(),
        };
        self.edit = Some(Edit {
            row,
            field,
            buf: LineBuffer::new(&text),
        });
        window.focus(&self.focus);
        cx.notify();
    }

    /// Apply the field being edited and save.
    pub(crate) fn commit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.edit.take() else { return };
        let k = self.scope;
        if let Some(st) = self.ready_mut(k) {
            match e.field {
                Field::Name => st.editor.set_name(e.row, e.buf.text()),
                Field::Value => st.editor.set_value(e.row, e.buf.text()),
            }
        }
        self.save(k, cx);
        cx.notify();
    }

    pub(crate) fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_edit(cx);
        let k = self.scope;
        let Some(st) = self.ready_mut(k) else { return };
        let i = st.editor.add_row();
        self.begin_edit(i, Field::Name, window, cx);
    }

    /// Mutate the selected layer's editor and save.
    pub(crate) fn mutate(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EnvEditor)) {
        self.commit_edit(cx);
        self.op_menu = None;
        let k = self.scope;
        if let Some(st) = self.ready_mut(k) {
            f(&mut st.editor);
        }
        self.save(k, cx);
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        if self.edit.is_none() {
            if ks.key == "escape" && self.op_menu.take().is_some() {
                cx.notify();
                cx.stop_propagation();
            }
            return;
        }
        if m.platform && ks.key == "v" {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
                && let Some(e) = self.edit.as_mut()
            {
                e.buf.insert(&text);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        let Some(e) = self.edit.as_mut() else { return };
        match e.buf.key(&ks.key, ks.key_char.as_deref(), m.platform, m.control) {
            KeyOutcome::Edited => cx.notify(),
            KeyOutcome::Commit => self.commit_edit(cx),
            KeyOutcome::Cancel => {
                self.edit = None;
                cx.notify();
            }
            KeyOutcome::Next => {
                let (row, field) = (e.row, e.field);
                self.commit_edit(cx);
                if field == Field::Name {
                    self.begin_edit(row, Field::Value, window, cx);
                }
            }
            KeyOutcome::Ignored => return,
        }
        cx.stop_propagation();
    }

    pub(crate) fn toggle_op_menu(&mut self, row: usize) {
        let just_closed = self
            .dismissed
            .take()
            .is_some_and(|(r, t)| r == row && t.elapsed() < Duration::from_millis(400));
        self.op_menu = if self.op_menu == Some(row) || just_closed {
            None
        } else {
            Some(row)
        };
    }

    pub(crate) fn dismiss_op_menu(&mut self) {
        if let Some(row) = self.op_menu.take() {
            self.dismissed = Some((row, Instant::now()));
        }
    }

    // ----- about actions -----------------------------------------------------------------

    pub(crate) fn copy(&mut self, kind: ContactKind, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(kind);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_TTL).await;
            let _ = this.update(cx, |s, cx| {
                if s.copied == Some(kind) {
                    s.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Open `settings.toml` in a preview / quick-edit pane next to this one (in-app: no
    /// external program is launched).
    pub(crate) fn open_settings_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.opts.config_dir.join(zenterm_config::SETTINGS_FILE);
        let spec = BlockSpec::new(
            BlockId::new(zenterm_core::new_id(BlockId::PREFIX)),
            view_kind::PREVIEW,
        )
        .with_cwd(path.to_string_lossy());
        let req = HostRequest::OpenBlock {
            spec,
            placement: Placement::SplitRight,
        };
        if let Err(e) = self.host.request(req, window, cx) {
            tracing::warn!(error = %e, "cannot open settings.toml");
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.host.tokens(cx);
        if tokens.mode != self.style.tokens.mode {
            self.style = Style::new(tokens, self.opts.pointer_effects);
        }
        let st = self.style.clone();
        let s = st.sp();
        let env = self.render_env(&st, cx);
        let about = self.render_about(&st, cx);
        div()
            .id("settings-view")
            .track_focus(&self.focus)
            .key_context("SettingsView")
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .bg(st.canvas)
            .font_family(st.tokens.typography.ui_family.clone())
            .text_size(px(st.ui()))
            .text_color(st.text)
            .child(
                div()
                    .id("settings-scroll")
                    .track_scroll(&self.scroll)
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(s.xl))
                    .px(px(s.xl))
                    .py(px(s.xl))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(PAGE_MAX_W))
                            .flex()
                            .flex_col()
                            .gap(px(s.xxs))
                            .child(
                                div()
                                    .text_size(px(st.ui() * 1.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Settings"),
                            )
                            .child(div().text_size(px(st.small())).text_color(st.muted).child(
                                "Environment variables for new terminals, and about zenterm. Everything else lives in settings.toml.",
                            )),
                    )
                    .child(div().w_full().max_w(px(PAGE_MAX_W)).flex_none().child(env))
                    .child(div().w_full().max_w(px(PAGE_MAX_W)).flex_none().child(about)),
            )
    }
}
