//! [`FilesView`]: the GPUI files explorer — header pill + breadcrumbs, inline `/` filter,
//! virtualized table and the preview / quick-edit split.
use crate::controller::{CdHere, ControllerOptions, FilesController, FocusTarget, Pill, RowModel, UiEffect};
use crate::format::thousands;
use crate::icons::{icon, search_icon};
use crate::preview::{PreviewEvent, PreviewPane, new_pane};
use crate::theme::{RADIUS_SM, Theme};
use crate::ui::{PointerFx, button, dot, icon_button, keycap, scrollbar};
use gpui::{
    AnyWindowHandle, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, ScrollStrategy, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, UniformListScrollHandle, Window, div,
    prelude::FluentBuilder, px, uniform_list,
};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;
use zenterm_files_model::SortKey;
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{BlockId, BlockSpec, Placement, Toast, ToastKind};

/// How often the view polls background listings, the git overlay and — without the app's
/// shared bus — the host's hot-CWD (with the bus, hot-CWD changes are pushed).
pub const POLL_INTERVAL: Duration = Duration::from_millis(40);
/// Meta key persisting a manual pin across workspace restore.
pub const META_PINNED: &str = "files:pinned";
/// Meta key launching the files view directly in Dual-Pane SFTP mode (`V15` §2.5).
pub const META_DUAL_PANE: &str = "files:dual";

/// Resolve `tokens`, dropping pointer effects in golden (static-pointer) mode.
fn theme_for(tokens: zenterm_view_api::DesignTokens, static_pointer: bool) -> Theme {
    let th = Theme::new(tokens);
    if static_pointer {
        th.without_pointer_effects()
    } else {
        th
    }
}

/// The files explorer view.
pub struct FilesView {
    ctl: FilesController,
    host: Rc<dyn ShellHostApi>,
    block_id: BlockId,
    pub(crate) theme: Theme,
    /// Golden mode: hover highlights and tooltips are never attached.
    static_pointer: bool,
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
    preview: Option<Entity<PreviewPane>>,
    preview_sub: Option<Subscription>,
    window: AnyWindowHandle,
    labels: Option<TermLabels>,
    vfs: std::sync::Arc<dyn zenterm_files_model::VfsFactory>,
    pub(crate) dual: Option<zenterm_files_model::DualPaneModel>,
    pub(crate) dual_endpoint_picker: Option<zenterm_files_model::PaneSide>,
    pub(crate) transfer_watch: std::collections::HashMap<
        String,
        (zenterm_files_model::PaneSide, zenterm_files_model::TransferState),
    >,
    pub(crate) queue_open: bool,
    pub(crate) chmod_modal: Option<crate::dual_ui::ChmodModal>,
    visible: bool,
    _tasks: Vec<Task<()>>,
}

/// Resolves a terminal block to the label the host shows for it (e.g. its header title:
/// the shell or the foreground process). Used for the "Following <label>" pill.
pub type TermLabels = Rc<dyn Fn(&BlockId, &App) -> Option<String>>;

impl Focusable for FilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FilesView {
    /// Create the view for `spec`. A spec carrying `files:pinned = true` reopens pinned at
    /// its `cwd`; otherwise the view follows the hot terminal.
    pub fn new(
        spec: &BlockSpec,
        host: Rc<dyn ShellHostApi>,
        opts: ControllerOptions,
        vfs: std::sync::Arc<dyn zenterm_files_model::VfsFactory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let static_pointer = opts.static_pointer;
        let theme = theme_for(host.tokens(cx), static_pointer);
        let bus = opts.bus.clone();
        let vfs_shared = std::sync::Arc::clone(&vfs);
        let mut ctl = FilesController::new(host.hot_cwd(cx), vfs, opts);
        let pinned = spec.meta.get(META_PINNED).and_then(|v| v.as_bool()) == Some(true);
        if let (true, Some(cwd)) = (pinned, &spec.cwd) {
            let _ = ctl.navigate(cwd);
        }
        let open_dual = spec.meta.get(META_DUAL_PANE).and_then(|v| v.as_bool()) == Some(true);
        let dual = if open_dual {
            let left_conn = spec
                .meta
                .get("files:left_conn")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok())
                .unwrap_or(zenterm_view_api::ConnectionRef::Local);
            let right_conn = spec
                .meta
                .get("files:right_conn")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| spec.connection.clone());
            let left_path = spec
                .meta
                .get("files:left_path")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| ctl.model().location().1.clone());
            let right_path = spec
                .meta
                .get("files:right_path")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if cfg!(windows) && right_conn.is_local() {
                        crate::hot_link::home_dir()
                    } else {
                        "/".into()
                    }
                });
            Some(zenterm_files_model::DualPaneModel::new_deferred(
                std::sync::Arc::clone(&vfs_shared),
                left_conn,
                left_path,
                right_conn,
                right_path,
                std::sync::Arc::new(zenterm_files_model::TransferEngine::new()),
            ))
        } else {
            None
        };
        let mut tasks = vec![cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL_INTERVAL).await;
                if this.update_in(cx, |v, window, cx| v.tick(window, cx)).is_err() {
                    break;
                }
            }
        })];
        // With the app's shared bus, hot-CWD changes are pushed: apply each as it lands.
        match bus.as_ref().map(crate::hot_link::doorbell) {
            Some(Ok(mut bell)) => tasks.push(cx.spawn_in(window, async move |this, cx| {
                while futures::StreamExt::next(&mut bell).await.is_some() {
                    if this.update_in(cx, |v, window, cx| v.tick(window, cx)).is_err() {
                        break;
                    }
                }
            })),
            Some(Err(e)) => tracing::warn!(error = %e, "files: no hot-CWD doorbell; polling only"),
            None => {}
        }
        let mut this = Self {
            ctl,
            host,
            block_id: spec.block_id.clone(),
            theme,
            static_pointer,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            preview: None,
            preview_sub: None,
            window: window.window_handle(),
            labels: None,
            vfs: vfs_shared,
            dual,
            dual_endpoint_picker: None,
            transfer_watch: std::collections::HashMap::new(),
            queue_open: open_dual,
            chmod_modal: None,
            visible: true,
            _tasks: tasks,
        };
        if this.dual.is_some() {
            this.spawn_dual_refresh(zenterm_files_model::PaneSide::Left, cx);
            this.spawn_dual_refresh(zenterm_files_model::PaneSide::Right, cx);
        }
        this
    }

    /// Non-blocking background listing for one Dual-Pane SFTP side (`FIL-007`, `R5`).
    pub(crate) fn spawn_dual_refresh(&mut self, side: zenterm_files_model::PaneSide, cx: &mut Context<Self>) {
        let Some(d) = &mut self.dual else {
            return;
        };
        let factory = d.factory();
        let (conn, path) = {
            let s = d.side_mut(side);
            s.loading = true;
            (s.connection.clone(), s.path.clone())
        };
        cx.spawn(async move |this, cx| {
            let conn_bg = conn.clone();
            let path_bg = path.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    zenterm_files_model::DualPaneModel::read_side_blocking(&factory, &conn_bg, &path_bg)
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                if let Some(d) = &mut v.dual {
                    d.apply_refresh(side, &conn, &path, res);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn dual_navigate(
        &mut self,
        side: zenterm_files_model::PaneSide,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = &mut self.dual {
            let norm =
                zenterm_files_model::path::normalize_location(path).unwrap_or_else(|_| path.to_owned());
            let s = d.side_mut(side);
            s.path = norm;
            s.selected = None;
            self.spawn_dual_refresh(side, cx);
            cx.notify();
        }
    }

    pub(crate) fn dual_go_up(&mut self, side: zenterm_files_model::PaneSide, cx: &mut Context<Self>) {
        let cur = self.dual.as_ref().map(|d| d.side(side).path.clone());
        if let Some(path) = cur
            && let Some(parent) = zenterm_files_model::path::parent(&path)
        {
            self.dual_navigate(side, &parent, cx);
        }
    }

    pub(crate) fn dual_set_endpoint(
        &mut self,
        side: zenterm_files_model::PaneSide,
        conn: zenterm_view_api::ConnectionRef,
        cx: &mut Context<Self>,
    ) {
        self.dual_endpoint_picker = None;
        if let Some(d) = &mut self.dual {
            let default_path = if conn.is_local() {
                crate::hot_link::home_dir()
            } else {
                "/".into()
            };
            let s = d.side_mut(side);
            s.connection = conn;
            s.path = default_path;
            s.selected = None;
            s.entries.clear();
            s.last_error = None;
            self.spawn_dual_refresh(side, cx);
            cx.notify();
        }
    }

    /// Toggle between Hot-CWD Single-Pane default (`DEC-05`) and Dual-Pane SFTP (`DEC-10`).
    pub fn toggle_dual_pane(&mut self, cx: &mut Context<Self>) {
        if self.dual.is_some() {
            self.dual = None;
            self.dual_endpoint_picker = None;
            self.transfer_watch.clear();
        } else {
            let (conn, path) = self.ctl.model().location().clone();
            let local_home = crate::hot_link::home_dir();
            let (l_conn, l_path, r_conn, r_path) = if conn.is_local() {
                (conn, path.clone(), zenterm_view_api::ConnectionRef::Local, path)
            } else {
                (zenterm_view_api::ConnectionRef::Local, local_home, conn, path)
            };
            self.dual = Some(zenterm_files_model::DualPaneModel::new_deferred(
                std::sync::Arc::clone(&self.vfs),
                l_conn,
                l_path,
                r_conn,
                r_path,
                std::sync::Arc::new(zenterm_files_model::TransferEngine::new()),
            ));
            self.queue_open = true;
            self.spawn_dual_refresh(zenterm_files_model::PaneSide::Left, cx);
            self.spawn_dual_refresh(zenterm_files_model::PaneSide::Right, cx);
        }
        cx.notify();
    }

    /// Whether Dual-Pane SFTP mode is currently active.
    pub fn is_dual_pane(&self) -> bool {
        self.dual.is_some()
    }

    pub(crate) fn dual_copy_entry(
        &mut self,
        from: zenterm_files_model::PaneSide,
        entry_name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = &self.dual else {
            return;
        };
        let plan = match d.plan_copy_to_opposite(from, entry_name.as_deref()) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(error = %e, "dual pane copy plan failed");
                return;
            }
        };
        let (src_conn, src_path, to_side, dst_conn, dst_path, policy) = plan;
        let factory = d.factory();
        let engine = std::sync::Arc::clone(&d.engine);
        self.queue_open = true;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    zenterm_files_model::DualPaneModel::copy_to_opposite_params(
                        &factory, &engine, &src_conn, &src_path, &dst_conn, &dst_path, policy,
                    )
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                match res {
                    Ok(id) => {
                        v.transfer_watch
                            .insert(id, (to_side, zenterm_files_model::TransferState::Queued));
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "dual pane copy failed");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn dual_copy(&mut self, from: zenterm_files_model::PaneSide, cx: &mut Context<Self>) {
        self.dual_copy_entry(from, None, cx);
    }

    pub(crate) fn open_chmod_for_dual(
        &mut self,
        side: zenterm_files_model::PaneSide,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.dual.as_ref().map(|d| d.side(side))
            && !(cfg!(windows) && pane.connection.is_local())
            && let Some(entry) = pane.selected_entry()
        {
            self.chmod_modal = Some(crate::dual_ui::ChmodModal::new(
                Some(side),
                entry.path.clone(),
                entry.name.clone(),
                entry.mode,
            ));
            cx.notify();
        }
    }

    pub(crate) fn apply_chmod(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.chmod_modal.take() else {
            return;
        };
        let res = match modal.side {
            Some(side) => {
                if let Some(d) = &self.dual {
                    let conn = d.side(side).connection.clone();
                    let factory = d.factory();
                    let path = modal.path.clone();
                    let mode = modal.mode & 0o7777;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_executor()
                            .spawn(async move { factory.vfs_for(&conn)?.chmod(&path, mode) })
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            match res {
                                Ok(()) => v.spawn_dual_refresh(side, cx),
                                Err(e) => {
                                    tracing::warn!(error = %e, "dual chmod failed");
                                    v.host_request(
                                        HostRequest::Notify(Toast {
                                            kind: ToastKind::Error,
                                            message: format!("chmod failed: {e}"),
                                        }),
                                        cx,
                                    );
                                }
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
                Ok(())
            }
            None => {
                let conn = self.ctl.model().location().0.clone();
                self.vfs
                    .vfs_for(&conn)
                    .and_then(|v| v.chmod(&modal.path, modal.mode))
            }
        };
        if let Err(e) = res {
            let _ = self.host.request(
                HostRequest::Notify(Toast {
                    kind: ToastKind::Error,
                    message: format!("chmod failed: {e}"),
                }),
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// The headless controller.
    pub fn controller(&self) -> &FilesController {
        &self.ctl
    }

    /// Label followed terminals through `labels` instead of by block id.
    pub fn set_term_labels(&mut self, labels: Option<TermLabels>) {
        self.labels = labels;
    }

    /// The header pill, with the followed terminal labelled through [`TermLabels`].
    pub fn header_pill(&self, cx: &App) -> Pill {
        let hot = self.ctl.model().hot().block_id.clone();
        let title = self.labels.as_ref().zip(hot).and_then(|(f, b)| f(&b, cx));
        self.ctl.pill_titled(title.as_deref())
    }

    /// Mutate the controller (demos/tests) and apply the resulting effects.
    pub fn update_controller(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut FilesController) -> Vec<UiEffect>,
    ) {
        let fx = f(&mut self.ctl);
        self.apply(fx, window, cx);
    }

    /// The open preview pane.
    pub fn preview(&self) -> Option<&Entity<PreviewPane>> {
        self.preview.as_ref()
    }

    /// Scroll so row `i` is centred (e.g. restoring a position).
    pub fn reveal_centered(&self, i: usize) {
        self.scroll.scroll_to_item_strict(i, ScrollStrategy::Center);
    }

    /// Persistable spec.
    pub fn spec(&self, base: &BlockSpec) -> BlockSpec {
        let (cwd, pinned) = self.ctl.persist();
        let mut s = base
            .clone()
            .with_connection(self.ctl.model().location().0)
            .with_cwd(cwd);
        s.meta.insert(META_PINNED.into(), pinned.into());
        if let Some(dual) = &self.dual {
            s.meta.insert(META_DUAL_PANE.into(), true.into());
            s.meta
                .insert("files:left_conn".into(), dual.left.connection.to_string().into());
            s.meta.insert(
                "files:right_conn".into(),
                dual.right.connection.to_string().into(),
            );
            s.meta
                .insert("files:left_path".into(), dual.left.path.clone().into());
            s.meta
                .insert("files:right_path".into(), dual.right.path.clone().into());
        } else {
            s.meta.remove(META_DUAL_PANE);
        }
        s
    }

    /// Pick up a theme change made by the host (the shell notifies mounted blocks when it
    /// switches tokens; a hidden pane catches up when it is shown again).
    fn sync_theme(&mut self, cx: &mut Context<Self>) {
        let tokens = self.host.tokens(cx);
        if *self.theme.tokens != tokens {
            self.theme = theme_for(tokens, self.static_pointer);
            if let Some(p) = &self.preview {
                let th = self.theme.clone();
                p.update(cx, |p, cx| p.set_theme(th, cx));
            }
            cx.notify();
        }
    }

    /// Visibility lifecycle hook (`FIL-008`): suspends 40 ms background polling while hidden
    /// and catches up immediately when becoming visible again.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            let snapshot = self.host.hot_cwd(cx);
            let fx = self.ctl.on_hot_tick(Some(snapshot));
            self.apply_passive(fx, cx);
            self.poll_dual_transfers(cx);
            cx.notify();
        }
    }

    /// Whether this files view is currently visible in the shell viewport.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Background tick (poll / hot-CWD doorbell / Transfer Queue progress). Applies
    /// hot-CWD snapshots WITHOUT touching focus and auto-refreshes destination panes (`FIL-007`).
    fn tick(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let snapshot = self.host.hot_cwd(cx);
        let fx = self.ctl.on_hot_tick(Some(snapshot));
        self.apply_passive(fx, cx);
        self.poll_dual_transfers(cx);
    }

    pub(crate) fn poll_dual_transfers(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.dual else {
            return;
        };
        let snap = d.queue();
        if snap.is_empty() {
            return;
        }
        let mut changed = false;
        let mut refresh_left = false;
        let mut refresh_right = false;
        for item in &snap {
            let active_now = matches!(
                item.state,
                zenterm_files_model::TransferState::Queued | zenterm_files_model::TransferState::Running
            );
            if active_now {
                changed = true;
            }
            if let Some((to_side, prev_state)) = self.transfer_watch.get_mut(&item.id)
                && *prev_state != item.state
            {
                *prev_state = item.state;
                changed = true;
                if item.state == zenterm_files_model::TransferState::Completed {
                    match to_side {
                        zenterm_files_model::PaneSide::Left => refresh_left = true,
                        zenterm_files_model::PaneSide::Right => refresh_right = true,
                    }
                }
            }
        }
        if refresh_left {
            self.spawn_dual_refresh(zenterm_files_model::PaneSide::Left, cx);
        }
        if refresh_right {
            self.spawn_dual_refresh(zenterm_files_model::PaneSide::Right, cx);
        }
        if changed {
            cx.notify();
        }
    }

    /// Apply background effects: re-render and scroll only (focus effects are dropped).
    fn apply_passive(&mut self, fx: Vec<UiEffect>, cx: &mut Context<Self>) {
        let mut moved = false;
        for e in fx {
            match e {
                UiEffect::Changed => cx.notify(),
                UiEffect::ScrollTo(i) => {
                    moved |= i == 0;
                    self.scroll.scroll_to_item(i, ScrollStrategy::Top);
                }
                UiEffect::Focus(_) | UiEffect::OpenPreview(_) | UiEffect::ClosePreview => {}
            }
        }
        if moved {
            self.header_changed(cx);
        }
    }

    /// Apply effects of a user intent.
    fn apply(&mut self, fx: Vec<UiEffect>, window: &mut Window, cx: &mut Context<Self>) {
        let before = (self.ctl.model().location(), self.ctl.pill());
        for e in fx {
            match e {
                UiEffect::Changed => cx.notify(),
                UiEffect::ScrollTo(i) => self.scroll.scroll_to_item(i, ScrollStrategy::Top),
                UiEffect::Focus(FocusTarget::Table) => window.focus(&self.focus),
                UiEffect::OpenPreview(path) => self.open_preview(&path, cx),
                // Never drop unsaved quick-edits: a dirty pane stays open (re-sync or not).
                UiEffect::ClosePreview if !self.preview.as_ref().is_some_and(|p| p.read(cx).is_dirty()) => {
                    self.preview = None;
                    self.preview_sub = None;
                }
                UiEffect::ClosePreview => {}
            }
        }
        if (self.ctl.model().location(), self.ctl.pill()) != before {
            self.header_changed(cx);
        }
    }

    fn header_changed(&self, cx: &mut Context<Self>) {
        let req = HostRequest::HeaderChanged {
            block_id: self.block_id.clone(),
        };
        self.host_request(req, cx);
    }

    /// Send a host request outside of our own update (the host may call back into us).
    fn host_request(&self, req: HostRequest, cx: &mut Context<Self>) {
        let host = Rc::clone(&self.host);
        let handle = self.window;
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                if let Err(e) = host.request(req, window, cx) {
                    tracing::debug!(error = %e, "files: host request failed");
                }
            });
        });
    }

    fn open_preview(&mut self, path: &str, cx: &mut Context<Self>) {
        let pane = new_pane(path, self.ctl.vfs(), self.theme.clone(), true, cx);
        self.preview_sub = Some(cx.subscribe(&pane, |this, _, ev: &PreviewEvent, cx| match ev {
            PreviewEvent::Close => {
                let fx = this.ctl.close_preview();
                this.apply_passive(fx, cx);
                this.preview = None;
                this.preview_sub = None;
                cx.notify();
            }
            PreviewEvent::Saved(_) => {
                let fx = this.ctl.refresh();
                this.apply_passive(fx, cx);
            }
            PreviewEvent::DirtyChanged(_) => cx.notify(),
        }));
        self.preview = Some(pane);
    }

    // ---- intents -----------------------------------------------------------------------

    fn cd_here(&mut self, cx: &mut Context<Self>) {
        match self.ctl.cd_here() {
            CdHere::Ready { block, cmd } => {
                self.host_request(HostRequest::SendToBlock { block_id: block, cmd }, cx)
            }
            other => self.host_request(
                HostRequest::Notify(Toast {
                    kind: ToastKind::Warning,
                    message: other.tooltip(),
                }),
                cx,
            ),
        }
    }

    fn split_here(&mut self, cx: &mut Context<Self>) {
        let spec = self.ctl.split_term_spec();
        self.host_request(
            HostRequest::OpenBlock {
                spec,
                placement: Placement::SplitRight,
            },
            cx,
        );
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        use zenterm_view_api::platform::{
            is_input_paste, is_primary_edit_modifier, is_text_input_char_modifier,
        };
        let ks = &ev.keystroke;
        let m = ks.modifiers;
        let fx = if self.ctl.filter_open() {
            if is_input_paste(&ks.key, m.control, m.alt, m.shift, m.platform) {
                let clean: String = cx
                    .read_from_clipboard()
                    .and_then(|c| c.text())
                    .map(|t| t.chars().filter(|c| !c.is_control()).collect())
                    .unwrap_or_default();
                if clean.is_empty() {
                    vec![]
                } else {
                    let q = format!("{}{clean}", self.ctl.filter());
                    self.ctl.set_filter(&q)
                }
            } else {
                match ks.key.as_str() {
                    "escape" => self.ctl.close_filter(),
                    "enter" => self
                        .ctl
                        .selected()
                        .map(|i| self.ctl.activate(i))
                        .unwrap_or_default(),
                    "up" => self.ctl.move_selection(-1),
                    "down" => self.ctl.move_selection(1),
                    "backspace" => {
                        let mut q = self.ctl.filter().to_string();
                        if q.pop().is_none() {
                            self.ctl.close_filter()
                        } else {
                            self.ctl.set_filter(&q)
                        }
                    }
                    _ => match ks.key_char.as_deref() {
                        Some(ch)
                            if is_text_input_char_modifier(m.control, m.alt, m.platform)
                                && !ch.chars().any(char::is_control) =>
                        {
                            let q = format!("{}{ch}", self.ctl.filter());
                            self.ctl.set_filter(&q)
                        }
                        _ => return,
                    },
                }
            }
        } else {
            let primary = is_primary_edit_modifier(m.control, m.alt, m.platform);
            let alt_only = !cfg!(target_os = "macos") && m.alt && !m.control && !m.platform;
            let no_nav_mod = if cfg!(target_os = "macos") {
                !m.platform
            } else {
                !m.platform && !m.control && !m.alt
            };
            match ks.key.as_str() {
                "/" if no_nav_mod || (m.control && m.alt && !m.platform) => self.ctl.open_filter(),
                "f" if (cfg!(target_os = "macos") && m.platform) || primary => self.ctl.open_filter(),
                "up" | "k" if no_nav_mod => self.ctl.move_selection(-1),
                "down" | "j" if no_nav_mod => self.ctl.move_selection(1),
                "enter" => self
                    .ctl
                    .selected()
                    .map(|i| self.ctl.activate(i))
                    .unwrap_or_default(),
                "right" if no_nav_mod => self
                    .ctl
                    .selected()
                    .map(|i| self.ctl.activate(i))
                    .unwrap_or_default(),
                "backspace" | "left" if no_nav_mod => self.ctl.go_up(),
                "up" if (cfg!(target_os = "macos") && m.platform) || alt_only => self.ctl.go_up(),
                "[" if cfg!(target_os = "macos") && m.platform => self.ctl.back(),
                "left" if alt_only => self.ctl.back(),
                "]" if cfg!(target_os = "macos") && m.platform => self.ctl.forward(),
                "right" if alt_only => self.ctl.forward(),
                "." if (cfg!(target_os = "macos") && m.platform) || primary => self.ctl.toggle_hidden(),
                "h" if !cfg!(target_os = "macos") && primary => self.ctl.toggle_hidden(),
                "escape" if no_nav_mod && self.preview.is_some() => self.ctl.close_preview(),
                _ => return,
            }
        };
        cx.stop_propagation();
        self.apply(fx, window, cx);
    }

    // ---- rendering ---------------------------------------------------------------------

    fn pill(&self, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let base = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(th.space(1) + px(2.0))
            .h(px(20.0))
            .px(th.space(2))
            .rounded_full()
            .text_size(th.small_size())
            .font(th.ui_font(FontWeight::MEDIUM))
            .whitespace_nowrap();
        match self.header_pill(cx) {
            Pill::Following { label } => div().min_w(px(0.0)).flex_shrink().child(
                base.flex_shrink()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .bg(th.success_bg)
                    .text_color(th.pill_on_success)
                    .child(dot(6.0, th.success))
                    .child(
                        div()
                            .max_w(px(112.0))
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format!("Following {label}")),
                    ),
            ),
            Pill::Pinned { file } => div()
                .flex()
                .items_center()
                .gap(th.space(1))
                .child(
                    base.bg(th.warning_bg)
                        .text_color(th.pill_on_warning)
                        .child(div().text_size(px(10.0)).child("🔒"))
                        .child("Pinned")
                        .when_some(file, |d, f| {
                            d.child(div().text_color(th.muted).child(format!("· {f}")))
                        }),
                )
                .child(
                    button("resync", "↻ Re-sync", th, true)
                        .tip("Follow the hot terminal again", th)
                        .on_click(cx.listener(|this, _, window, cx| {
                            let fx = this.ctl.follow();
                            this.apply(fx, window, cx);
                        })),
                ),
        }
    }

    fn breadcrumbs(&self, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let crumbs = self.ctl.breadcrumbs();
        let n = crumbs.len();
        let conn = self.ctl.model().location().0.short_label();
        // Collapse long paths: keep root, …, and the last two segments (or all when <= 4,
        // or <= 5 on macOS where SF Pro metrics are narrower) so the active folder is not clipped
        // beside `>_ cd here` and `⇄ Dual`.
        let max_full = if cfg!(target_os = "macos") { 5 } else { 4 };
        let keep_tail = if cfg!(target_os = "macos") { 3 } else { 2 };
        let shown: Vec<(usize, String, String)> = crumbs
            .into_iter()
            .enumerate()
            .filter(|(i, _)| n <= max_full || *i == 0 || *i + keep_tail >= n)
            .map(|(i, (l, p))| (i, if i == 0 { conn.clone() } else { l }, p))
            .collect();
        let mut row = div()
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .overflow_hidden()
            .gap(px(2.0));
        for (k, (i, label, path)) in shown.into_iter().enumerate() {
            if k > 0 {
                let sep = if i > k && k == 1 { "/ … /" } else { "/" };
                row = row.child(div().flex_none().text_color(th.muted).child(sep));
            }
            let last = i + 1 == n;
            row = row.child(
                div()
                    .id(("crumb", i))
                    .flex_none()
                    .h(px(20.0))
                    .px(th.space(1) + px(2.0))
                    .flex()
                    .items_center()
                    .rounded(px(RADIUS_SM))
                    .whitespace_nowrap()
                    .text_color(if last { th.text } else { th.text_secondary })
                    .when(last, |d| d.font_weight(FontWeight::MEDIUM))
                    .when(i == 0, |d| {
                        d.text_size(th.small_size())
                            .bg(th.selected)
                            .text_color(th.text_secondary)
                    })
                    .cursor_pointer()
                    .hover_bg(th)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let fx = this.ctl.navigate(&path);
                        this.apply(fx, window, cx);
                    }))
                    .child(label),
            );
        }
        row
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let model = self.ctl.model();
        let cd = self.ctl.cd_here();
        let cd_enabled = cd.enabled();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(th.space(1) + px(2.0))
            .h(px(36.0))
            .px(th.space(1) + px(2.0))
            .overflow_hidden()
            .bg(th.header)
            .border_b_1()
            .border_color(th.hairline_strong)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(2.0))
                    .child(
                        icon_button("back", "←", th, model.can_back())
                            .tip(
                                zenterm_view_api::platform::shortcut_hint("Back  ⌘[", "Back  Alt+←"),
                                th,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                let fx = this.ctl.back();
                                this.apply(fx, window, cx);
                            })),
                    )
                    .child(
                        icon_button("fwd", "→", th, model.can_forward())
                            .tip(
                                zenterm_view_api::platform::shortcut_hint("Forward  ⌘]", "Forward  Alt+→"),
                                th,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                let fx = this.ctl.forward();
                                this.apply(fx, window, cx);
                            })),
                    )
                    .child(
                        icon_button(
                            "up",
                            "↑",
                            th,
                            !zenterm_files_model::path::is_root_location(&model.location().1),
                        )
                        .tip(
                            zenterm_view_api::platform::shortcut_hint(
                                "Enclosing folder  ⌘↑",
                                "Enclosing folder  Alt+↑",
                            ),
                            th,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            let fx = this.ctl.go_up();
                            this.apply(fx, window, cx);
                        })),
                    ),
            )
            .child(self.pill(cx))
            .child(self.breadcrumbs(cx))
            .child(
                button("cd-here", ">_ cd here", th, cd_enabled)
                    .tip(cd.tooltip(), th)
                    .when(cd_enabled, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| this.cd_here(cx)))
                    }),
            )
            .when(cd.offers_split(), |d| {
                d.child(
                    button("split-here", "⊞ Open split terminal here", th, true)
                        .bg(th.selected)
                        .text_color(th.text)
                        .tip("New terminal split starting in this folder", th)
                        .on_click(cx.listener(|this, _, _, cx| this.split_here(cx))),
                )
            })
            .child(
                button(
                    "dual-pane-toggle",
                    if self.dual.is_some() { "Single" } else { "⇄ Dual" },
                    th,
                    true,
                )
                .tip("Toggle Dual-Pane SFTP transfer mode", th)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_dual_pane(cx))),
            )
            .child(
                icon_button("filter", search_icon(th.text_secondary), th, true)
                    .tip("Filter  /", th)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let fx = this.ctl.open_filter();
                        this.apply(fx, window, cx);
                    })),
            )
    }

    fn filter_bar(&self) -> Div {
        let th = &self.theme;
        let q = self.ctl.filter().to_string();
        let total = self.ctl.model().all_entries().len();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(th.space(2))
            .h(px(32.0))
            .px(th.space(3))
            .bg(th.canvas)
            .border_b_1()
            .border_color(th.hairline)
            .child(search_icon(th.muted))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .h(px(24.0))
                    .px(th.space(2))
                    .rounded(px(RADIUS_SM))
                    .bg(th.selected)
                    .border_1()
                    .border_color(th.focus)
                    .child(
                        div()
                            .text_color(if q.is_empty() { th.muted } else { th.text })
                            .child(if q.is_empty() {
                                "Filter files…".to_string()
                            } else {
                                q
                            }),
                    )
                    // Static caret (no blink: deterministic, Reduce-Motion friendly).
                    .child(div().w(px(1.5)).h(px(14.0)).bg(th.focus)),
            )
            .child(
                div()
                    .font(th.ui_tabular(FontWeight::NORMAL))
                    .text_size(th.small_size())
                    .text_color(th.muted)
                    .whitespace_nowrap()
                    .child(format!("{} of {}", thousands(self.ctl.len()), thousands(total))),
            )
            .child(keycap("esc", th))
    }

    fn columns(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let (key, desc) = self.ctl.model().sort();
        let arrow = if desc { " ↓" } else { " ↑" };
        let col = |id: &'static str, label: &'static str, k: SortKey, cx: &mut Context<Self>| {
            let active = key == k;
            div()
                .id(id)
                .cursor_pointer()
                .text_color(if active { th.text_secondary } else { th.muted })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let fx = this.ctl.sort_by(k);
                    this.apply(fx, window, cx);
                }))
                .child(format!("{label}{}", if active { arrow } else { "" }))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(24.0))
            .px(th.space(3))
            .gap(th.space(2))
            .text_size(th.small_size())
            .font(th.ui_font(FontWeight::MEDIUM))
            .border_b_1()
            .border_color(th.hairline)
            .overflow_hidden()
            .child(div().flex_none().w(px(16.0)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.0))
                    .child(col("col-name", "Name", SortKey::Name, cx)),
            )
            .child(div().flex_none().w(px(16.0)))
            .child(div().flex_none().w(px(72.0)).flex().justify_end().child(col(
                "col-size",
                "Size",
                SortKey::Size,
                cx,
            )))
            .child(div().flex_none().w(px(104.0)).flex().justify_end().child(col(
                "col-mod",
                "Modified",
                SortKey::Modified,
                cx,
            )))
            .when(wide, |d| {
                d.child(div().flex_none().w(px(96.0)).pl(th.space(3)).child(col(
                    "col-kind",
                    "Kind",
                    SortKey::Kind,
                    cx,
                )))
            })
    }

    fn badge(c: char, th: &Theme) -> Div {
        let color = match c {
            'M' => th.warning,
            'A' => th.success,
            _ => th.muted,
        };
        div()
            .w(px(16.0))
            .flex()
            .justify_center()
            .font(th.ui_tabular(FontWeight::SEMIBOLD))
            .text_size(th.small_size())
            .text_color(color)
            .child(c.to_string())
    }

    /// The element tree of one table row (no window needed; the list processor attaches the
    /// click handler). Public so frame-cost benchmarks can drive the exact render path.
    pub fn row(r: &RowModel, th: &Theme, wide: bool, focused: bool) -> gpui::Stateful<Div> {
        let name_color = if r.hidden { th.muted } else { th.text };
        div()
            .id(("row", r.index))
            .flex()
            .w_full()
            .items_center()
            .h(th.row_height())
            .mx(th.space(1))
            .px(th.space(2))
            .gap(th.space(2))
            .overflow_hidden()
            .rounded(px(RADIUS_SM))
            .when(r.selected, |d| {
                d.bg(if focused { th.accent_bg } else { th.selected })
            })
            .when(!r.selected, |d| d.hover_bg(th))
            .child(div().flex_none().child(icon(r.glyph, th)))
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.0))
                    .flex()
                    .items_center()
                    .gap(th.space(1))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(name_color)
                            .when(r.is_dir, |d| d.font_weight(FontWeight::MEDIUM))
                            .child(r.name.clone()),
                    )
                    .when(r.is_symlink, |d| {
                        d.child(div().flex_none().text_color(th.muted).child("↗"))
                    }),
            )
            .child(div().flex_none().child(match r.badge {
                Some(c) => Self::badge(c, th),
                None => div().w(px(16.0)),
            }))
            .child(
                div()
                    .flex_none()
                    .w(px(72.0))
                    .text_right()
                    .whitespace_nowrap()
                    .font(th.ui_tabular(FontWeight::NORMAL))
                    .text_color(if r.is_dir { th.muted } else { th.text_secondary })
                    .child(r.size.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(104.0))
                    .text_right()
                    .whitespace_nowrap()
                    .font(th.ui_tabular(FontWeight::NORMAL))
                    .text_color(th.muted)
                    .child(r.modified.clone()),
            )
            .when(wide, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(96.0))
                        .pl(th.space(3))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(th.muted)
                        .child(r.kind),
                )
            })
    }

    fn table(&self, wide: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let focused = self.focus.contains_focused(window, cx);
        let n = self.ctl.len();
        let body = if n == 0 {
            let (title, detail): (SharedString, SharedString) = match self.ctl.model().last_error() {
                _ if self.ctl.is_loading() => (
                    "Loading…".into(),
                    self.ctl.model().location().0.short_label().into(),
                ),
                Some(e) => ("Cannot read this folder".into(), e.to_string().into()),
                None if !self.ctl.filter().is_empty() => ("No matches".into(), "Try a shorter filter".into()),
                None => ("Empty folder".into(), "".into()),
            };
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(th.space(1))
                .child(div().text_color(th.text_secondary).child(title))
                .child(
                    div()
                        .text_size(th.small_size())
                        .text_color(th.muted)
                        .child(detail),
                )
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .pt(th.space(1))
                .child(
                    uniform_list(
                        "files-rows",
                        n,
                        cx.processor(move |this, range: Range<usize>, _window, cx| {
                            let th = this.theme.clone();
                            this.ctl
                                .rows(range)
                                .iter()
                                .map(|r| {
                                    let i = r.index;
                                    Self::row(r, &th, wide, focused).on_click(cx.listener(
                                        move |this, ev: &ClickEvent, window, cx| {
                                            let mut fx = this.ctl.select(i);
                                            if ev.click_count() >= 2 {
                                                fx.extend(this.ctl.activate(i));
                                            }
                                            fx.push(UiEffect::Focus(FocusTarget::Table));
                                            this.apply(fx, window, cx);
                                        },
                                    ))
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(self.scroll.clone())
                    .size_full(),
                )
                .child(scrollbar(
                    self.scroll.clone(),
                    n,
                    th.row_height(),
                    th.muted.opacity(0.35),
                ))
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h_0()
            .child(self.columns(wide, cx))
            .child(body)
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let th = &self.theme;
        let badges = self.ctl.badges();
        let changed = badges.values().filter(|c| **c != '?').count();
        let untracked = badges.values().filter(|c| **c == '?').count();
        let hot = self.ctl.model().hot();
        let level = match hot.level {
            zenterm_view_api::ResolutionLevel::FocusedTerm => "focused terminal",
            zenterm_view_api::ResolutionLevel::MruTerm => "recent terminal",
            zenterm_view_api::ResolutionLevel::TabRoot => "tab root",
            zenterm_view_api::ResolutionLevel::WorkspaceRoot => "workspace root",
            zenterm_view_api::ResolutionLevel::Home => "home",
        };
        let show_hidden = self.ctl.model().show_hidden();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(th.space(3))
            .h(px(24.0))
            .px(th.space(3))
            .bg(th.header)
            .border_t_1()
            .border_color(th.hairline)
            .text_size(th.small_size())
            .font(th.ui_tabular(FontWeight::NORMAL))
            .text_color(th.muted)
            .child(format!("{} items", thousands(self.ctl.len())))
            .when(changed > 0, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(th.space(1))
                        .child(dot(6.0, th.warning))
                        .child(format!("{changed} changed")),
                )
            })
            .when(untracked > 0, |d| d.child(format!("{untracked} untracked")))
            .child(div().flex_1())
            .child(
                div()
                    .id("hidden-toggle")
                    .cursor_pointer()
                    .text_color(if show_hidden { th.text_secondary } else { th.muted })
                    .on_click(cx.listener(|this, _, window, cx| {
                        let fx = this.ctl.toggle_hidden();
                        this.apply(fx, window, cx);
                    }))
                    .child(if show_hidden {
                        "Hidden files shown"
                    } else {
                        "Hidden files hidden"
                    }),
            )
            .when_some(hot.git_branch.clone(), |d, b| {
                d.child(
                    div()
                        .px(th.space(1) + px(2.0))
                        .rounded(px(RADIUS_SM))
                        .border_1()
                        .border_color(th.hairline_strong)
                        .font(th.mono_font())
                        .text_color(th.text_secondary)
                        .child(format!("⎇ {b}")),
                )
            })
            .child(format!("{} · {level}", hot.connection.short_label()))
    }
}

impl Render for FilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_theme(cx);
        let th = self.theme.clone();
        let has_preview = self.preview.is_some();
        let wide = !has_preview && window.viewport_size().width > px(720.0);
        let toolbar = self.toolbar(cx);
        let status = self.status_bar(cx);
        let queue_drawer = self.render_transfer_queue(cx);
        let chmod_overlay = self.render_chmod_modal(cx);
        let main = if self.dual.is_some() {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.render_dual_panes(cx))
        } else {
            let table = self.table(wide, window, cx);
            let mut row = div().flex().flex_row().flex_1().min_h_0().child(table);
            if let Some(p) = &self.preview {
                row = row.child(
                    div()
                        .flex_none()
                        .w(gpui::relative(0.58))
                        .h_full()
                        .overflow_hidden()
                        .border_l_1()
                        .border_color(th.hairline_strong)
                        .child(p.clone()),
                );
            }
            row
        };
        div()
            .relative()
            .track_focus(&self.focus)
            .key_context("FilesView")
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .bg(th.canvas)
            .font(th.ui_font(FontWeight::NORMAL))
            .text_size(th.ui_size())
            .text_color(th.text)
            .child(toolbar)
            .when(self.ctl.filter_open(), |d| d.child(self.filter_bar()))
            .child(main)
            .children(queue_drawer)
            .child(status)
            .children(chmod_overlay)
    }
}
