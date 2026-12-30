//! The GPUI [`SettingsView`]: state, loading / saving through the [`EnvBackend`] off the UI
//! thread, inline editing and the page layout. Sections render in [`env`] and [`about`].

mod about;
mod appearance;
mod env;
pub(crate) mod icons;
pub(crate) mod input;
mod paste;
mod security;
pub(crate) mod style;
mod text;

use crate::SettingsOptions;
use crate::about::ContactKind;
use crate::model::{EnvBackend, EnvEditor, RowOp, ScopeKind, SettingsContext};
use gpui::{
    AnyWindowHandle, App, ClipboardItem, Context, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Task, Window, div,
    px,
};
use input::{KeyOutcome, LineBuffer};
pub use paste::PasteState;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use style::Style;
use text::TextBuffer;
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec, BlockStatus, Placement, view_kind};

/// How long "Copied" stays next to a copied contact.
const COPIED_TTL: Duration = Duration::from_millis(1600);
/// Widest the page content grows.
const PAGE_MAX_W: f32 = 760.0;
/// Index of the About card among the scroll container's children.
const ABOUT_ITEM: usize = 3;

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

/// Ordered `env.set` calls. Every save takes a ticket; a write older than the last one done
/// for its scope is skipped, so the newest edit wins even when a save made while the page
/// closes races one still in flight.
#[derive(Clone)]
struct Writer {
    backend: Arc<dyn EnvBackend>,
    tickets: Arc<AtomicU64>,
    done: Arc<Mutex<HashMap<String, u64>>>,
}

impl Writer {
    fn new(backend: Arc<dyn EnvBackend>) -> Self {
        Self {
            backend,
            tickets: Arc::default(),
            done: Arc::default(),
        }
    }

    fn ticket(&self) -> u64 {
        self.tickets.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Blocking: run it off the UI thread.
    fn write(&self, scope: &str, entries: Value, ticket: u64) -> anyhow::Result<()> {
        let mut done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        if done.get(scope).is_some_and(|&d| d > ticket) {
            return Ok(());
        }
        self.backend.set(scope, entries)?;
        done.insert(scope.to_owned(), ticket);
        Ok(())
    }
}

/// A read-only snapshot of the Environment section ([`SettingsView::page_state`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvPageState {
    /// The selected scope.
    pub scope: ScopeKind,
    /// `(name, value)` of every row as edited (committed fields only).
    pub rows: Vec<(String, String)>,
    /// The field being edited: `(row, "name" | "value", text typed so far)`.
    pub editing: Option<(usize, &'static str, String)>,
    /// `(row, reason)` of every invalid row.
    pub errors: Vec<(usize, String)>,
    /// The save status (`Clean`, `Saving`, `Saved`, `Invalid`, `Failed(..)`), or the load
    /// state.
    pub status: String,
    /// The Paste bash box.
    pub paste: PasteState,
}

/// The Settings page entity.
pub struct SettingsView {
    host: Rc<dyn ShellHostApi>,
    spec: BlockSpec,
    backend: Arc<dyn EnvBackend>,
    writer: Writer,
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
    /// The Paste bash box (V131_ENV_PASTE_SPEC §2.2).
    pub(crate) paste: TextBuffer,
    pub(crate) paste_focused: bool,
    pub(crate) paste_status: Option<String>,
    paste_cache: RefCell<Option<(String, zenterm_config::env::Import)>>,
    /// The Appearance choice (`None`: System) and the theme last rendered.
    theme_pin: Option<zenterm_view_api::ThemeMode>,
    /// Opt-in `term.allow_pty_inject` switch (`V141` §2.3) and inline double-confirm state.
    allow_pty_inject: bool,
    pending_inject_confirm: bool,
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
        // Every exit path commits and saves (V12_FIXES_SPEC §3): focus leaving the page
        // (clicks elsewhere are handled by the edited field's mouse-down-out), the window
        // losing activation, the page being closed or remounted, and quitting.
        cx.on_blur(&focus, window, |this, _window, cx| {
            this.paste_focused = false;
            this.commit_edit(cx);
        })
        .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.flush_edit(cx);
            }
        })
        .detach();
        cx.on_release(|this, cx| {
            for t in this.flush_all(cx) {
                t.detach();
            }
        })
        .detach();
        cx.on_app_quit(|this, cx| {
            let tasks = this.flush_all(cx);
            async move {
                for t in tasks {
                    t.await;
                }
            }
        })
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
            writer: Writer::new(backend.clone()),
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
            paste: TextBuffer::default(),
            paste_focused: false,
            paste_status: None,
            paste_cache: RefCell::default(),
            theme_pin: None,
            allow_pty_inject: false,
            pending_inject_confirm: false,
        };
        this.refresh_theme_pin();
        this.refresh_pty_inject();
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

    /// What the Environment section shows for the selected scope (tests, diagnostics).
    pub fn page_state(&self) -> EnvPageState {
        let (rows, errors, status) = match self.slot(self.scope) {
            Slot::Ready(l) => (
                l.editor
                    .rows()
                    .iter()
                    .map(|r| (r.name.clone(), r.value.clone()))
                    .collect(),
                l.editor.to_entries().err().unwrap_or_default(),
                format!("{:?}", l.status),
            ),
            Slot::Missing => (Vec::new(), Vec::new(), "Missing".to_owned()),
            Slot::Loading => (Vec::new(), Vec::new(), "Loading".to_owned()),
            Slot::Failed(m) => (Vec::new(), Vec::new(), format!("Failed({m})")),
        };
        EnvPageState {
            scope: self.scope,
            rows,
            editing: self.edit.as_ref().map(|e| {
                let field = match e.field {
                    Field::Name => "name",
                    Field::Value => "value",
                };
                (e.row, field, e.buf.text().to_owned())
            }),
            errors,
            status,
            paste: self.paste_state(),
        }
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

    /// Persist the valid rows of layer `k` if they changed (`env.set`, off the UI thread;
    /// saves are serialised per layer and ordered by [`Writer`], so the last edit always
    /// wins). Invalid rows stay in the editor with their reason and are not sent.
    fn save(&mut self, k: ScopeKind, cx: &mut Context<Self>) {
        let Some(scope) = self.ctx.scope(k) else { return };
        let writer = self.writer.clone();
        let Some(st) = self.ready_mut(k) else { return };
        let (entries, errors) = st.editor.partial_entries();
        let invalid = !errors.is_empty();
        if entries == st.saved {
            if invalid {
                st.status = SaveStatus::Invalid;
            } else if st.status == SaveStatus::Invalid {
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
        let ticket = writer.ticket();
        let task = cx
            .background_executor()
            .spawn(async move { writer.write(&scope, entries, ticket) });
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
                st.status = if st.editor.partial_entries().1.is_empty() {
                    SaveStatus::Saved
                } else {
                    SaveStatus::Invalid
                };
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
        self.paste_focused = false;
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

    /// Copy the text of edit `e` into its row (the field stays as typed, valid or not).
    fn apply_edit(&mut self, e: &Edit) {
        let k = self.scope;
        if let Some(st) = self.ready_mut(k) {
            match e.field {
                Field::Name => st.editor.set_name(e.row, e.buf.text()),
                Field::Value => st.editor.set_value(e.row, e.buf.text()),
            }
        }
    }

    /// Apply the field being edited and save.
    pub(crate) fn commit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.edit.take() else { return };
        self.apply_edit(&e);
        self.save(self.scope, cx);
        cx.notify();
    }

    /// Save what has been typed so far but keep editing (the window lost activation).
    fn flush_edit(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.edit.clone() else { return };
        self.apply_edit(&e);
        self.save(self.scope, cx);
    }

    /// The page is going away (closed, remounted, app quitting): apply the open edit and
    /// write every layer whose valid rows differ from what was last saved. Returns the
    /// background writes.
    fn flush_all(&mut self, cx: &App) -> Vec<Task<()>> {
        if let Some(e) = self.edit.take() {
            self.apply_edit(&e);
        }
        let mut tasks = Vec::new();
        for k in ScopeKind::ALL {
            let (Some(scope), Slot::Ready(st)) = (self.ctx.scope(k), &self.slots[idx(k)]) else {
                continue;
            };
            let (entries, _) = st.editor.partial_entries();
            if entries == st.saved {
                continue;
            }
            let writer = self.writer.clone();
            let ticket = writer.ticket();
            tasks.push(cx.background_executor().spawn(async move {
                if let Err(e) = writer.write(&scope, entries, ticket) {
                    tracing::warn!(scope = %scope, error = %format!("{e:#}"), "env.set on close failed");
                }
            }));
        }
        tasks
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
        if self.paste_focused && self.edit.is_none() {
            return self.paste_key(ev, cx);
        }
        if self.edit.is_none() {
            if ks.key == "escape" {
                if self.pending_inject_confirm {
                    self.cancel_pty_inject(cx);
                    cx.stop_propagation();
                    return;
                }
                if self.op_menu.take().is_some() {
                    cx.notify();
                    cx.stop_propagation();
                }
            }
            return;
        }
        if zenterm_view_api::platform::is_input_paste(&ks.key, m.control, m.alt, m.shift, m.platform) {
            if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                && let Some(e) = self.edit.as_mut()
            {
                e.buf.insert(&text);
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        let primary = zenterm_view_api::platform::is_primary_edit_modifier(m.control, m.alt, m.platform);
        let allow_text =
            zenterm_view_api::platform::is_text_input_char_modifier(m.control, m.alt, m.platform);
        if primary && ks.key.eq_ignore_ascii_case("c") {
            if let Some(e) = self.edit.as_ref() {
                let is_secret = e.field == Field::Value
                    && self
                        .editor()
                        .and_then(|ed| ed.rows().get(e.row))
                        .is_some_and(|r| r.secret);
                if !is_secret && !e.buf.text().is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(e.buf.text().to_owned()));
                }
            }
            cx.stop_propagation();
            return;
        }
        if primary && ks.key.eq_ignore_ascii_case("a") {
            cx.stop_propagation();
            return;
        }
        let Some(e) = self.edit.as_mut() else { return };
        match e.buf.key(&ks.key, ks.key_char.as_deref(), primary, allow_text) {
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
            self.refresh_theme_pin();
        }
        let st = self.style.clone();
        let s = st.sp();
        let env = self.render_env(&st, cx);
        let appearance = self.render_appearance(&st, cx);
        let security = self.render_security(&st, cx);
        let about = self.render_about(&st, cx);
        div()
            .id("settings-view")
            .debug_selector(|| "settings-view".to_owned())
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
                                "Environment variables for new terminals, the theme, security boundaries, and about zenterm. Everything else lives in settings.toml.",
                            )),
                    )
                    .child(div().w_full().max_w(px(PAGE_MAX_W)).flex_none().child(env))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(PAGE_MAX_W))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(px(s.xl))
                            .child(appearance)
                            .child(security),
                    )
                    .child(div().w_full().max_w(px(PAGE_MAX_W)).flex_none().child(about)),
            )
    }
}
