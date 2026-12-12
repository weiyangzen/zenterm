//! `zenterm-files-view` — the GPUI front-end of the files leaf.
//!
//! * [`FilesViewFactory`] (kind `files`): hot-window-linked explorer. The header pill reads
//!   an emerald `● Following <term>` while it live-follows the hot terminal, or an amber
//!   `🔒 Pinned` with a 1-click `↻ Re-sync`; pill breadcrumbs, an inline `/` filter, a
//!   virtualized (`uniform_list`, `O(visible rows)`) table with vector file-type glyphs, git
//!   badges and `tabular-nums` sizes/relative timestamps, and a preview / quick-edit split.
//!   "cd hot terminal here" is disabled (with a tooltip) while the hot terminal is busy and
//!   "Open split terminal here" is offered instead. Background hot-CWD updates never take
//!   keyboard focus.
//! * [`PreviewViewFactory`] (kind `preview`): a standalone preview / quick-edit block
//!   (line-numbered highlighted code, native Markdown, CSV table, images, hex) with a dirty
//!   dot and `Cmd+S` atomic save.
//!
//! Every colour and size comes from [`zenterm_view_api::DesignTokens`] via [`theme::Theme`].
#![forbid(unsafe_code)]

pub mod controller;
pub mod dual_ui;
pub mod editor;
pub mod fixture;
pub mod format;
pub mod hot_link;
pub mod icons;
pub mod preview;
pub mod theme;
mod ui;
pub mod view;

pub use controller::{
    CdHere, Clock, ControllerOptions, FilesController, GitBadges, GitProvider, Pill, UiEffect,
};
pub use preview::{PreviewEvent, PreviewPane};
pub use theme::Theme;
pub use view::{FilesView, TermLabels};

use gpui::{AnyView, App, AppContext, Entity, FocusHandle, Focusable, Window};
use std::rc::Rc;
use std::sync::Arc;
use zenterm_cwd::HotCwdBus;
use zenterm_files_model::{ConnVfsFactory, VfsFactory};
use zenterm_view_api::host::{BlockView, BlockViewFactory, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, BlockStatus, HostError, view_kind};

/// Factory for the `files` explorer.
#[derive(Clone)]
pub struct FilesViewFactory {
    vfs: Arc<dyn VfsFactory>,
    opts: ControllerOptions,
    labels: Option<TermLabels>,
}

impl Default for FilesViewFactory {
    /// Local + registered-SSH filesystems, host-polled hot-CWD, wall clock, live git.
    fn default() -> Self {
        Self {
            vfs: Arc::new(ConnVfsFactory::new()),
            opts: ControllerOptions::default(),
            labels: None,
        }
    }
}

impl FilesViewFactory {
    /// Use `vfs` to reach connections.
    pub fn with_vfs(mut self, vfs: Arc<dyn VfsFactory>) -> Self {
        self.vfs = vfs;
        self
    }
    /// Label followed terminals ("Following <label>") through `labels` — typically the
    /// header title the shell shows for the block — instead of by block id.
    pub fn with_term_labels(mut self, labels: TermLabels) -> Self {
        self.labels = Some(labels);
        self
    }
    /// Subscribe to the app's shared hot-CWD bus instead of polling the host.
    pub fn with_bus(mut self, bus: Arc<HotCwdBus>) -> Self {
        self.opts.bus = Some(bus);
        self
    }
    /// Replace the git overlay (fixtures, remote providers).
    pub fn with_git(mut self, git: GitProvider) -> Self {
        self.opts.git = Some(git);
        self
    }
    /// Fix "now" for relative timestamps (golden scenes).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.opts.clock = clock;
        self
    }
    /// Ignore the mouse (no hover highlights or tooltips) so captures depend only on
    /// state — golden scenes.
    pub fn with_static_pointer(mut self) -> Self {
        self.opts.static_pointer = true;
        self
    }
    /// Create the view entity directly (embedding / demos).
    pub fn build(
        &self,
        spec: &BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<FilesView> {
        let (opts, vfs, labels) = (self.opts.clone(), Arc::clone(&self.vfs), self.labels.clone());
        cx.new(|cx| {
            let mut v = FilesView::new(spec, host, opts, vfs, window, cx);
            v.set_term_labels(labels);
            v
        })
    }
}

impl BlockViewFactory for FilesViewFactory {
    fn kind(&self) -> &'static str {
        view_kind::FILES
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let view = self.build(&spec, host, window, cx);
        Ok(Box::new(FilesBlock { spec, view }))
    }
}

/// Mounted `files` block.
pub struct FilesBlock {
    spec: BlockSpec,
    view: Entity<FilesView>,
}

impl FilesBlock {
    /// The view entity.
    pub fn entity(&self) -> &Entity<FilesView> {
        &self.view
    }
}

impl BlockView for FilesBlock {
    fn kind(&self) -> &'static str {
        view_kind::FILES
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
    fn header(&self, cx: &App) -> BlockHeader {
        let v = self.view.read(cx);
        let (conn, path) = v.controller().model().location();
        let title = match v.header_pill(cx) {
            Pill::Following { label } => format!("Files · Following {label}"),
            Pill::Pinned { .. } => "Files · Pinned".into(),
        };
        BlockHeader {
            title,
            location: Some(format!("{} · {path}", conn.short_label())),
            status: BlockStatus::Idle,
            badge: None,
        }
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        match cmd {
            BlockCommand::OpenPath { path } => {
                self.view.update(cx, |v, cx| {
                    v.update_controller(window, cx, |c| {
                        let mut fx = c.navigate(&path);
                        if fx.is_empty() {
                            // Not a directory: open its folder, then preview the file.
                            let norm = zenterm_files_model::path::normalize_location(&path)
                                .unwrap_or_else(|_| path.clone());
                            let fallback_root = if cfg!(windows) { "C:/" } else { "/" };
                            let parent = zenterm_files_model::path::parent(&norm);
                            fx = c.navigate(parent.as_deref().unwrap_or(fallback_root));
                            if let Some(i) = (0..c.len()).find(|&i| {
                                let row_path = c.rows(i..i + 1)[0].path.clone();
                                row_path.as_ref() == path
                                    || row_path.as_ref() == norm
                                    || zenterm_files_model::path::normalize_location(row_path.as_ref())
                                        .ok()
                                        .as_deref()
                                        == Some(norm.as_str())
                            }) {
                                fx.extend(c.activate(i));
                            }
                        }
                        fx
                    })
                });
                Ok(())
            }
            BlockCommand::Focus => {
                let h = self.view.read(cx).focus_handle(cx);
                window.focus(&h);
                Ok(())
            }
            _ => Err(HostError::Unsupported),
        }
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        self.view.read(cx).spec(&self.spec)
    }
    fn set_visible(&self, visible: bool, cx: &mut App) {
        self.view.update(cx, |v, cx| v.set_visible(visible, cx));
    }
}

/// Factory for the standalone `preview` block.
#[derive(Clone)]
pub struct PreviewViewFactory {
    vfs: Arc<dyn VfsFactory>,
}

impl Default for PreviewViewFactory {
    fn default() -> Self {
        Self {
            vfs: Arc::new(ConnVfsFactory::new()),
        }
    }
}

/// Meta key naming the previewed file (falls back to `spec.cwd`).
pub const META_FILE: &str = "file";

impl PreviewViewFactory {
    /// Use `vfs` to reach connections.
    pub fn with_vfs(mut self, vfs: Arc<dyn VfsFactory>) -> Self {
        self.vfs = vfs;
        self
    }
    /// Create the pane entity directly.
    pub fn build(&self, spec: &BlockSpec, host: &dyn ShellHostApi, cx: &mut App) -> Entity<PreviewPane> {
        let path = spec
            .meta
            .get(META_FILE)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| spec.cwd.clone())
            .unwrap_or_default();
        let vfs = self.vfs.vfs_for(&spec.connection).ok();
        preview::new_pane(&path, vfs, Theme::new(host.tokens(cx)), false, cx)
    }
}

impl BlockViewFactory for PreviewViewFactory {
    fn kind(&self) -> &'static str {
        view_kind::PREVIEW
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let view = self.build(&spec, host.as_ref(), cx);
        Ok(Box::new(PreviewBlock { spec, view }))
    }
}

/// Mounted `preview` block.
pub struct PreviewBlock {
    spec: BlockSpec,
    view: Entity<PreviewPane>,
}

impl BlockView for PreviewBlock {
    fn kind(&self) -> &'static str {
        view_kind::PREVIEW
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
    fn header(&self, cx: &App) -> BlockHeader {
        let p = self.view.read(cx);
        let dirty = if p.is_dirty() { " ●" } else { "" };
        BlockHeader {
            title: format!("{}{dirty}", p.file_name()),
            location: Some(format!("{} · {}", self.spec.connection.short_label(), p.path())),
            status: if p.is_dirty() {
                BlockStatus::Attention
            } else {
                BlockStatus::Idle
            },
            badge: None,
        }
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        match cmd {
            BlockCommand::Focus => {
                let h = self.view.read(cx).focus_handle(cx);
                window.focus(&h);
                Ok(())
            }
            _ => Err(HostError::Unsupported),
        }
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        let mut s = self.spec.clone();
        s.meta.insert(META_FILE.into(), self.view.read(cx).path().into());
        s
    }
}
