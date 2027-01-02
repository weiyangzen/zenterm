//! `zenterm-term-view` — the GPUI terminal pane of the term leaf (`BlockViewFactory` kind
//! `term`).
//!
//! * **Rendering** ([`element`]): a cell-grid element. Rows are built from the VT core only
//!   when it reports them dirty; text is grouped into style runs and shaped with a forced
//!   cell advance (wide CJK clusters centred in two cells); box drawing, block elements and
//!   Powerline separators are drawn geometrically at exact, device-pixel-snapped cell bounds
//!   ([`glyphs`]). Cursor block/beam/underline (hollow and non-blinking when unfocused),
//!   selection, search highlights and 2 px prompt gutter ticks ([`ticks`]).
//! * **Input** ([`view`]): keys → `zenterm_vt::encode_key` ([`keys`]), text and IME
//!   composition through `EntityInputHandler` ([`ime`]), mouse selection + copy, wheel
//!   scrollback / mouse reporting ([`mouse`]), paste through `sanitize_paste` with a
//!   confirmation sheet, `Cmd+F` regex search pill ([`search`]), OSC 8 hover tooltip and
//!   Cmd-click per `link_verdict`.
//! * **Host bridge** ([`session`]): publishes `TermStateUpdate` on every Cwd/Shell signal,
//!   accepts `BlockCommand::CdTo` only at an idle prompt (else `HostError::TerminalBusy`)
//!   using shell-quoted `cd_command`, and keeps the `local · ~/path` header + agent badge.
//! * **Performance**: PTY bytes are parsed off the UI thread by `zenterm_vt::VtPipeline`;
//!   the UI is woken at most once per frame ([`io`]).
#![forbid(unsafe_code)]

pub mod agent_session;
pub mod backend;
pub mod channels;
pub mod durable;
pub mod element;
pub mod fonts;
pub mod glyphs;
pub mod grid;
pub mod ime;
pub mod io;
pub mod keys;
pub mod local;
pub mod mouse;
mod overlay;
pub mod palette;
pub mod restore;
pub mod search;
pub mod session;
pub mod session_log;
pub mod shell;
pub mod theme;
pub mod ticks;
pub mod view;

pub use backend::{BackendFactory, FakeBackend, GridSize, PtyBackend};
pub use channels::{
    META_AUTO_RECONNECT, META_LOG_PATH, META_STARTUP_SNIPPET, RemoteOpener, open_channel_backend,
};
pub use durable::{DurableBackend, DurableJobs};
pub use restore::{MetaSink, RestoreConfig};
pub use session::{Effect, LinkAction, PasteOutcome, TermSession, link_action};
pub use session_log::{TermLogWriter, strip_ansi_escapes};
pub use view::{
    ClearScrollback, ConfirmPaste, ConnPhase, Copy, Find, FindNext, FindPrevious, KEY_CONTEXT, Paste,
    ScrollPageDown, ScrollPageUp, SelectAll, TermBlockView, TermEvent, ViewOptions, ZtHandler, init,
};

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyView, App, AppContext, Entity, FocusHandle, Window};
use zenterm_view_api::host::{BlockView, BlockViewFactory, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockHeader, BlockId, BlockSpec, HostError, view_kind};
use zenterm_vt::Terminal;

/// Grid size used to spawn the process before the first layout.
const SPAWN_SIZE: GridSize = GridSize {
    rows: 24,
    cols: 80,
    pixel_width: 0,
    pixel_height: 0,
};

/// Factory for terminal panes.
#[derive(Clone)]
pub struct TermViewFactory {
    backend: BackendFactory,
    remote_opener: Option<RemoteOpener>,
    opts: ViewOptions,
    /// Crash restore for local panes (durable jobs and/or respawn); `None` = plain backend.
    restore: Option<RestoreConfig>,
    meta_sink: Option<MetaSink>,
}

impl Default for TermViewFactory {
    /// Local PTY running the user's login shell, default options.
    fn default() -> Self {
        Self {
            backend: local::local_backend(),
            remote_opener: None,
            opts: ViewOptions::default(),
            restore: None,
            meta_sink: None,
        }
    }
}

impl TermViewFactory {
    /// Register the production SSH/remote channel opener (`V15` §2.3, `TRM-012`).
    pub fn with_remote_opener(mut self, opener: RemoteOpener) -> Self {
        self.remote_opener = Some(opener);
        self
    }
    /// Run local panes as durable jobs of the holder at `socket`
    /// (`zenterm_durable_job::default_socket_path()`), with agent resume on. Shorthand for
    /// [`with_durable_jobs`](Self::with_durable_jobs)`(DurableJobs::new(socket))`.
    pub fn durable(self, socket: impl Into<PathBuf>) -> Self {
        self.with_durable_jobs(DurableJobs::new(socket))
    }

    /// Run local panes as durable jobs of `jobs` (share the handle with the code that closes
    /// panes and quits), with agent resume on.
    pub fn with_durable_jobs(mut self, jobs: Arc<DurableJobs>) -> Self {
        let mut cfg = self.restore.take().unwrap_or_else(|| RestoreConfig {
            resume_agents: true,
            ..RestoreConfig::default()
        });
        cfg.durable = Some(jobs);
        self.restore = Some(cfg);
        self
    }

    /// Crash restore for local panes: reattach-or-respawn ([`restore::open`]) instead of the
    /// plain backend. `durable: None` respawns in-process PTYs with the captured cwd, env and
    /// agent resume (`term.durable = false`).
    pub fn with_restore(mut self, cfg: RestoreConfig) -> Self {
        self.restore = Some(cfg);
        self
    }

    /// The durable job handle, if local panes are durable.
    pub fn durable_jobs(&self) -> Option<Arc<DurableJobs>> {
        self.restore.as_ref()?.durable.clone()
    }

    /// Persist pane meta changes (`term:job`, `term:env`, `term:agent`; `null` removes a key),
    /// e.g. through `WindowShell::merge_block_meta`. Without a sink they go to the zt handler
    /// as `{"verb":"meta.set","block":…,"meta":…}`.
    pub fn with_meta_sink(
        mut self,
        sink: impl Fn(&BlockId, &serde_json::Map<String, serde_json::Value>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.meta_sink = Some(MetaSink(Rc::new(sink)));
        self
    }

    /// Use `backend` to start pane processes (remote channels, durable jobs, fakes).
    pub fn with_backend(mut self, backend: BackendFactory) -> Self {
        self.backend = backend;
        self
    }

    /// Route in-band `zt` requests (`OSC 16162;zt;{json}`) to the host — the desktop handles
    /// them exactly like the daemon's `zt:<verb>` events.
    pub fn with_zt_handler(
        mut self,
        handler: impl Fn(&BlockId, serde_json::Value, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.opts.zt_handler = Some(ZtHandler(Rc::new(handler)));
        self
    }

    /// Replace the view options.
    pub fn with_options(mut self, opts: ViewOptions) -> Self {
        self.opts = opts;
        self
    }

    /// The view options.
    pub fn options(&self) -> &ViewOptions {
        &self.opts
    }

    /// Create the pane entity directly (embedding, demos, golden scenes).
    pub fn build(
        &self,
        spec: &BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Entity<TermBlockView>> {
        init(cx);
        let mut spec = spec.clone();
        if spec.cwd.is_none() && spec.connection.is_local() {
            spec.cwd = Some(host.hot_cwd(cx).cwd);
        }
        let size = self.opts.spawn_size.unwrap_or(SPAWN_SIZE);
        let mut terminal = Terminal::new(size.rows, size.cols, self.opts.scrollback, self.opts.policy);
        let opts = self.opts.clone();
        let pipe_cfg = zenterm_vt::PipelineConfig {
            ring_bytes: opts.ring_bytes,
            ..zenterm_vt::PipelineConfig::default()
        };
        let Some(cfg) = self.restore.as_ref().filter(|_| spec.connection.is_local()) else {
            let is_remote_channel = !spec.connection.is_local()
                && (self.remote_opener.is_some()
                    || matches!(
                        spec.connection,
                        zenterm_view_api::ConnectionRef::Serial { .. }
                            | zenterm_view_api::ConnectionRef::Telnet { .. }
                            | zenterm_view_api::ConnectionRef::Mosh { .. }
                    ));
            if is_remote_channel && opts.settle_bytes.is_none() {
                // Non-blocking async remote connect (`TRM-014`, `R1`): return immediately on the
                // GPUI main thread so interactive TOFU / MITM / Password / 2FA modals never deadlock.
                let pending: Box<dyn PtyBackend> =
                    Box::new(backend::FakeBackend::replay(Vec::new(), shell::ShellKind::Bash));
                let (io, bell) = io::PaneIo::start_with_config(pending, terminal, pipe_cfg)?;
                let opener = self.remote_opener.clone();
                return Ok(cx.new(|cx| {
                    let mut v =
                        TermBlockView::new(spec, host, io, bell, shell::ShellKind::Bash, opts, window, cx);
                    if let Some(op) = opener {
                        v.set_remote_opener(op);
                    }
                    v.begin_async_connect(size, false, window, cx);
                    v
                }));
            }
            let backend = if is_remote_channel {
                channels::open_channel_backend(&spec, size, self.remote_opener.as_ref())?
            } else {
                (self.backend)(&spec, size)?
            };
            let backend = channels::maybe_wrap_logging(backend, &spec);
            let shell = backend.shell();
            let (io, bell) = io::PaneIo::start_with_config(backend, terminal, pipe_cfg)?;
            let opener = self.remote_opener.clone();
            return Ok(cx.new(|cx| {
                let mut v = TermBlockView::new(spec, host, io, bell, shell, opts, window, cx);
                if let Some(op) = opener {
                    v.set_remote_opener(op);
                }
                v
            }));
        };
        // A restored cwd that no longer exists falls back to the hot CWD (never `~`).
        let hot = host.hot_cwd(cx).cwd;
        if !spec
            .cwd
            .as_deref()
            .is_some_and(|c| std::path::Path::new(c).is_dir())
        {
            spec.cwd = Some(hot.clone());
        }
        let opened = restore::open(cfg, &spec, size, Some(&hot))?;
        let installed = self.installed(&spec, cfg, &opened, &mut terminal);
        let shell = opened.backend.shell();
        let (io, bell) = io::PaneIo::start_with_config(opened.backend, terminal, pipe_cfg)?;
        let restore_cfg = cfg.clone();
        Ok(cx.new(|cx| {
            let mut view = TermBlockView::new(spec, host, io, bell, shell, opts, window, cx);
            view.set_restore_config(restore_cfg);
            view.install_restore(installed, window, cx);
            view
        }))
    }

    /// The restore state for a pane opened by [`restore::open`]; the ring replay of a
    /// reattached job is parsed into `terminal` (its stale terminal replies are discarded).
    fn installed(
        &self,
        spec: &BlockSpec,
        cfg: &RestoreConfig,
        opened: &restore::Opened,
        terminal: &mut Terminal,
    ) -> restore::Installed {
        let replay_signals = opened.replay_into(terminal);
        let pane = opened.pane_restore(spec);
        let meta = opened.initial_meta(spec);
        restore::Installed {
            pane,
            view: restore::ViewRestore {
                durable: cfg.durable.clone().zip(opened.job.clone()),
                meta_sink: self.meta_sink.clone(),
            },
            meta,
            replay_signals,
        }
    }
}

impl BlockViewFactory for TermViewFactory {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let view = self.build(&spec, host, window, cx)?;
        let block_id = spec.block_id.clone();
        Ok(Box::new(TermBlock { block_id, view }))
    }
}

/// A mounted terminal block.
pub struct TermBlock {
    block_id: BlockId,
    view: Entity<TermBlockView>,
}

impl TermBlock {
    /// The pane entity.
    pub fn entity(&self) -> &Entity<TermBlockView> {
        &self.view
    }
}

impl BlockView for TermBlock {
    fn kind(&self) -> &'static str {
        view_kind::TERM
    }
    fn block_id(&self) -> &BlockId {
        &self.block_id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus.clone()
    }
    fn header(&self, cx: &App) -> BlockHeader {
        let v = self.view.read(cx);
        let mut h = v.session().header();
        match v.conn_phase() {
            ConnPhase::Connected => {}
            ConnPhase::Connecting => {
                h.status = zenterm_view_api::BlockStatus::Running;
                h.badge = Some("Connecting…".into());
            }
            ConnPhase::Failed(_) => {
                h.status = zenterm_view_api::BlockStatus::Error;
                h.badge = Some("Failed".into());
            }
        }
        h
    }
    fn handle_command(&self, cmd: BlockCommand, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        self.view.update(cx, |v, cx| v.handle_command(cmd, window, cx))
    }
    fn set_focused(&self, focused: bool, window: &mut Window, cx: &mut App) {
        if focused {
            let focus = self.view.read(cx).focus.clone();
            window.focus(&focus);
        }
    }
    fn set_visible(&self, visible: bool, cx: &mut App) {
        self.view.update(cx, |v, cx| v.set_visible(visible, cx));
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        self.view.read(cx).spec()
    }
    fn grid_size(&self, cx: &App) -> Option<(u16, u16)> {
        Some(self.view.read(cx).grid_size())
    }
    fn job_id(&self, cx: &App) -> Option<String> {
        self.view.read(cx).durable_job().map(str::to_owned)
    }
    fn is_alive(&self, cx: &App) -> bool {
        !self.view.read(cx).exited
    }
}
