//! [`TermBlockView`]: the GPUI terminal pane entity — input routing (keys, IME, mouse,
//! wheel), clipboard, search, paste guard, links, and the bridge between PTY events and the
//! host (`publish_term_state`, header changes, attention).
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use futures::StreamExt;
use futures::channel::mpsc::UnboundedReceiver;
use gpui::{
    App, Bounds, ClipboardEntry, ClipboardItem, Context, EntityInputHandler, ExternalPaths, FocusHandle,
    Focusable, Global, KeyBinding, KeyDownEvent, Modifiers, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollWheelEvent, Subscription,
    Task, UTF16Selection, Window, actions,
};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{BlockCommand, BlockId, BlockSpec, HostError, Toast, ToastKind};
use zenterm_vt::SanitizerPolicy;

use crate::element::RenderState;
use crate::ime::Preedit;
use crate::io::{PaneIo, PtyEvent};
use crate::keys::{KeyModes, PaneKey, PromptDir, ScrollTo, Zoom, pane_key, prompt_jump};
use crate::mouse::{MouseAction, MouseButtonCode, MouseMods, alternate_scroll, encode_mouse};
use crate::search::SearchState;
use crate::session::{Effect, LinkAction, PasteOutcome, TermSession, link_action};
use crate::shell::ShellKind;
use crate::theme::{Theme, font_size_from_meta, set_font_size_meta, zoom_font_size};

actions!(
    zenterm_term,
    [
        Copy,
        Paste,
        Find,
        FindNext,
        FindPrevious,
        SelectAll,
        ClearScrollback,
        ScrollPageUp,
        ScrollPageDown,
        ConfirmPaste,
    ]
);

/// Key context of the pane (bindings installed by [`init`]).
pub const KEY_CONTEXT: &str = "ZentermTerm";

struct BindingsInstalled;
impl Global for BindingsInstalled {}

/// Install the pane's key bindings once per app.
pub fn init(cx: &mut App) {
    if cx.has_global::<BindingsInstalled>() {
        return;
    }
    cx.set_global(BindingsInstalled);
    let ctx = Some(KEY_CONTEXT);
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-c", Copy, ctx),
            KeyBinding::new("cmd-v", Paste, ctx),
            KeyBinding::new("cmd-f", Find, ctx),
            KeyBinding::new("cmd-g", FindNext, ctx),
            KeyBinding::new("cmd-shift-g", FindPrevious, ctx),
            KeyBinding::new("cmd-a", SelectAll, ctx),
            KeyBinding::new("cmd-k", ClearScrollback, ctx),
            KeyBinding::new("shift-pageup", ScrollPageUp, ctx),
            KeyBinding::new("shift-pagedown", ScrollPageDown, ctx),
            KeyBinding::new("cmd-enter", ConfirmPaste, ctx),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-c", Copy, ctx),
            KeyBinding::new("cmd-c", Copy, ctx),
            KeyBinding::new("copy", Copy, ctx),
            KeyBinding::new("ctrl-shift-v", Paste, ctx),
            KeyBinding::new("shift-insert", Paste, ctx),
            KeyBinding::new("cmd-v", Paste, ctx),
            KeyBinding::new("paste", Paste, ctx),
            KeyBinding::new("ctrl-shift-f", Find, ctx),
            KeyBinding::new("cmd-f", Find, ctx),
            KeyBinding::new("f3", FindNext, ctx),
            KeyBinding::new("ctrl-g", FindNext, ctx),
            KeyBinding::new("cmd-g", FindNext, ctx),
            KeyBinding::new("shift-f3", FindPrevious, ctx),
            KeyBinding::new("ctrl-shift-g", FindPrevious, ctx),
            KeyBinding::new("cmd-shift-g", FindPrevious, ctx),
            KeyBinding::new("ctrl-shift-a", SelectAll, ctx),
            KeyBinding::new("cmd-a", SelectAll, ctx),
            KeyBinding::new("ctrl-alt-k", ClearScrollback, ctx),
            KeyBinding::new("cmd-k", ClearScrollback, ctx),
            KeyBinding::new("shift-pageup", ScrollPageUp, ctx),
            KeyBinding::new("shift-pagedown", ScrollPageDown, ctx),
            KeyBinding::new("ctrl-enter", ConfirmPaste, ctx),
            KeyBinding::new("cmd-enter", ConfirmPaste, ctx),
        ]);
    }
}

/// Host callback for in-band `zt` requests (`OSC 16162;zt;{json}`): receives the pane's
/// block id and the request JSON (same shape as the daemon's `zt:<verb>` events, with
/// `"block"` set), so the desktop can handle both paths identically.
#[derive(Clone)]
pub struct ZtHandler(pub Rc<ZtHandlerFn>);

/// Signature of a [`ZtHandler`].
pub type ZtHandlerFn = dyn Fn(&BlockId, serde_json::Value, &mut Window, &mut App);

impl std::fmt::Debug for ZtHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ZtHandler(..)")
    }
}

/// Events a [`TermBlockView`] emits (`cx.subscribe` on the entity).
#[derive(Clone, Debug, PartialEq)]
pub enum TermEvent {
    /// An in-band `zt` request arrived (emitted whether or not a [`ZtHandler`] is set).
    ZtRequest(serde_json::Value),
}

impl gpui::EventEmitter<TermEvent> for TermBlockView {}

/// How a pane behaves (factory options).
#[derive(Clone, Debug)]
pub struct ViewOptions {
    /// Ignore the pointer for hover effects/tooltips (deterministic golden renders).
    pub static_pointer: bool,
    /// Blink the focused cursor.
    pub blink: bool,
    /// Draw the `local · ~/path` header inside the pane (the window shell normally does).
    pub show_header: bool,
    /// Treat Option as Meta (ESC prefix) instead of composing characters.
    pub option_as_meta: bool,
    /// Scrollback lines.
    pub scrollback: usize,
    /// Per-pane SPSC PTY→VT ring buffer capacity in bytes (`TRM-015`, default `512 KiB`).
    pub ring_bytes: usize,
    /// Home directory for `~` abbreviation.
    pub home: Option<String>,
    /// Force Reduce Motion on/off (`None`: follow the tokens).
    pub reduce_motion: Option<bool>,
    /// Block until this many bytes of output were parsed before the first frame (golden).
    pub settle_bytes: Option<u64>,
    /// Sanitizer policy (OSC 52, file links).
    pub policy: SanitizerPolicy,
    /// Grid size to start the process with (before the first layout); default 24×80.
    pub spawn_size: Option<crate::backend::GridSize>,
    /// Host handler for in-band `zt` requests; without one, `notify`/`badge` are handled in
    /// the pane.
    pub zt_handler: Option<ZtHandler>,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            static_pointer: false,
            blink: true,
            show_header: false,
            option_as_meta: false,
            scrollback: 10_000,
            ring_bytes: 512 * 1024,
            home: dirs::home_dir().map(|h| h.to_string_lossy().into_owned()),
            reduce_motion: None,
            settle_bytes: None,
            policy: SanitizerPolicy::default(),
            spawn_size: None,
            zt_handler: None,
        }
    }
}

/// The hovered OSC 8 link.
#[derive(Clone, Debug, PartialEq)]
pub struct HoverLink {
    pub row: usize,
    pub cols: Range<usize>,
    pub url: String,
    pub pos: Point<Pixels>,
}

/// Cursor blink half-period.
const BLINK: Duration = Duration::from_millis(530);
/// Foreground / exit / cwd polling period.
const POLL: Duration = Duration::from_millis(750);
/// Transient toast lifetime.
const TOAST_FOR: Duration = Duration::from_secs(4);
/// Search refresh throttle while output streams.
const SEARCH_REFRESH: Duration = Duration::from_millis(200);
/// Pulse frame interval (~30 fps is plenty for a 1.6 s sine).
const PULSE_FRAME: Duration = Duration::from_millis(33);
/// Output parsed since the last painted frame beyond which the pane is being flooded.
const FLOOD_BYTES: u64 = 512 * 1024;
/// Frame interval while flooded (~40 fps): nobody reads megabytes of scrolling text per
/// frame, and every frame not drawn leaves CPU to the process producing the output.
const FLOOD_FRAME: Duration = Duration::from_millis(25);
/// Settle pause between bracketed paste end (`\x1b[201~`) and trailing `\r` for `InjectInput`
/// so TUIs (`codex`, `claude`, `omp`) reliably finish reading the pasted prompt before submit.
const INJECT_ENTER_DELAY: Duration = Duration::from_millis(30);

/// Read the platform clipboard (including Linux Wayland/X11 CLI & primary selection fallbacks).
fn read_platform_clipboard(cx: &App) -> Option<ClipboardItem> {
    zenterm_view_api::clipboard::read_clipboard_item(cx)
}

/// How long to hold back the repaint for new output: zero normally; while a flood streams
/// in (at least [`FLOOD_BYTES`] parsed since the last paint at `last_paint`), until
/// [`FLOOD_FRAME`] has passed since that paint.
fn flood_wait(last_paint: Option<(Instant, u64)>, parsed: u64, now: Instant) -> Duration {
    match last_paint {
        Some((at, painted)) if parsed.saturating_sub(painted) >= FLOOD_BYTES => {
            FLOOD_FRAME.saturating_sub(now.saturating_duration_since(at))
        }
        _ => Duration::ZERO,
    }
}

/// Asynchronous connection lifecycle for remote channels (`TRM-014`, `R1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnPhase {
    /// Local pane or established remote channel.
    Connected,
    /// Remote channel handshake running off the GPUI main thread.
    Connecting,
    /// Remote channel failed to connect (pane stays alive with in-pane Retry card).
    Failed(String),
}

/// The terminal pane.
pub struct TermBlockView {
    pub(crate) focus: FocusHandle,
    pub(crate) host: Rc<dyn ShellHostApi>,
    spec: BlockSpec,
    pub(crate) session: TermSession,
    pub(crate) io: PaneIo,
    pub(crate) theme: Theme,
    /// The host tokens `theme` was built from (re-checked on every render).
    tokens_seen: zenterm_view_api::DesignTokens,
    pub(crate) opts: ViewOptions,
    pub(crate) render: RenderState,
    pub(crate) preedit: Preedit,
    pub(crate) search: SearchState,
    pub(crate) toast: Option<Toast>,
    pub(crate) link_confirm: Option<String>,
    pub(crate) hover: Option<HoverLink>,
    pub(crate) cursor_on: bool,
    pub(crate) exited: bool,
    pub(crate) started: Instant,
    selecting: bool,
    scroll_px: f32,
    last_search: Instant,
    blink_epoch: u64,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
    pulse_task: Option<Task<()>>,
    /// The deferred repaint while output floods in (see [`FLOOD_FRAME`]).
    flood_task: Option<Task<()>>,
    blink_task: Option<Task<()>>,
    toast_task: Option<Task<()>>,
    /// Crash restore: durable job + meta sink ([`crate::restore`]).
    restore: crate::restore::ViewRestore,
    /// Local restore config so exited custom-`argv` panes (e.g. `agy`, `zt run`) drop cleanly
    /// back into the user's interactive shell instead of stalling on "Process exited".
    restore_cfg: Option<crate::restore::RestoreConfig>,
    /// True once an exited custom-`argv` pane has already dropped into an interactive shell.
    dropped_to_shell: bool,
    /// In-flight background task spawning the fallback local interactive shell.
    shell_fallback_task: Option<Task<()>>,
    /// Optional SSH/remote channel opener for live auto-reconnect (`V15` §2.3).
    remote_opener: Option<crate::channels::RemoteOpener>,
    /// Exponential-backoff reconnect policy for dropped remote sessions (`V15` §2.3).
    reconnect_policy: zenterm_conn::ReconnectPolicy,
    /// Seconds until next automatic reconnect attempt (`Some(n)` when disconnected).
    pub(crate) reconnect_countdown: Option<u64>,
    reconnect_task: Option<Task<()>>,
    /// Async remote channel connection phase (`TRM-014`, `R1`).
    pub(crate) conn_phase: ConnPhase,
    /// Background connection task handle (dropped on cancel/replacement).
    connect_task: Option<Task<()>>,
    /// Host Startup Snippet deferred until first remote output or fallback timer (`Y4`).
    pending_startup_snippet: Option<String>,
    startup_snippet_task: Option<Task<()>>,
    /// Watcher that re-injects `term:pending_input` once a respawned pane's prompt/TUI is ready.
    pending_input_restore_task: Option<Task<()>>,
    /// Broadcast Input state (`V15` §3.2, `DEC-15`): amber/coral border + keystroke fan-out.
    pub(crate) broadcast_active: bool,
    pub(crate) broadcast_peers: usize,
    /// Whether this pane is currently visible in the active tab's viewport (`TRM-015`).
    visible: bool,
    /// Prevents overlapping background `proc_info` UDS polls (`TRM-015`).
    poll_in_flight: bool,
}

impl TermBlockView {
    /// Build the pane around a started [`PaneIo`]; `bell` wakes the UI for PTY events.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        io: PaneIo,
        bell: UnboundedReceiver<()>,
        shell: ShellKind,
        opts: ViewOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tokens_seen = host.tokens(cx);
        let theme = Theme::new(tokens_seen.clone(), opts.reduce_motion)
            .with_font_size(font_size_from_meta(&spec.meta));
        let mut session = TermSession::new(
            spec.block_id.clone(),
            spec.connection.clone(),
            shell,
            spec.cwd.clone(),
            opts.home.clone(),
        );
        session.set_restore(crate::restore::PaneRestore::from_spec(&spec));
        let focus = cx.focus_handle();
        let mut tasks = vec![cx.spawn_in(window, async move |this, cx| {
            let mut bell = bell;
            while bell.next().await.is_some() {
                if this.update_in(cx, |v, w, cx| v.drain_events(w, cx)).is_err() {
                    break;
                }
            }
        })];
        if opts.settle_bytes.is_none() {
            tasks.push(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    if this.update_in(cx, |v, w, cx| v.poll_process(w, cx)).is_err() {
                        break;
                    }
                }
            }));
        }
        let subs = vec![
            cx.on_focus(&focus, window, |v, w, cx| v.focus_changed(true, w, cx)),
            cx.on_blur(&focus, window, |v, w, cx| v.focus_changed(false, w, cx)),
            cx.observe_window_appearance(window, |v, _, cx| v.refresh_theme(cx)),
        ];
        let mut view = Self {
            focus,
            host,
            spec,
            session,
            io,
            theme,
            tokens_seen,
            opts,
            render: RenderState::default(),
            preedit: Preedit::default(),
            search: SearchState::default(),
            toast: None,
            link_confirm: None,
            hover: None,
            cursor_on: true,
            exited: false,
            started: Instant::now(),
            selecting: false,
            scroll_px: 0.0,
            last_search: Instant::now(),
            blink_epoch: 0,
            _tasks: tasks,
            _subs: subs,
            pulse_task: None,
            flood_task: None,
            blink_task: None,
            toast_task: None,
            restore: crate::restore::ViewRestore::default(),
            restore_cfg: None,
            dropped_to_shell: false,
            shell_fallback_task: None,
            remote_opener: None,
            reconnect_policy: zenterm_conn::ReconnectPolicy::default(),
            reconnect_countdown: None,
            reconnect_task: None,
            conn_phase: ConnPhase::Connected,
            connect_task: None,
            pending_startup_snippet: None,
            startup_snippet_task: None,
            pending_input_restore_task: None,
            broadcast_active: false,
            broadcast_peers: 0,
            visible: true,
            poll_in_flight: false,
        };
        if let Some(snippet) = view
            .spec
            .meta
            .get(crate::channels::META_STARTUP_SNIPPET)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        {
            if view.opts.settle_bytes.is_some() {
                if let Ok((bytes, deferred_enter)) =
                    crate::session::prepare_inject_input(&snippet, true, false)
                {
                    if !bytes.is_empty() {
                        view.io.write(bytes);
                    }
                    if deferred_enter {
                        view.io.write(b"\r".to_vec());
                    }
                }
            } else {
                // Defer until first output chunk or 600 ms fallback (`TRM-014`, `Y4`).
                view.pending_startup_snippet = Some(snippet);
                if view.spec.connection.is_local() {
                    view.arm_startup_snippet_timer(window, cx);
                }
            }
        }
        if let Some(bytes) = view.opts.settle_bytes {
            if !view.io.wait_parsed(bytes, Duration::from_secs(5)) {
                tracing::warn!("golden replay did not finish parsing in time");
            }
            view.drain_events(window, cx);
        }
        view
    }

    /// The pane's block id.
    pub fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }

    /// Current terminal grid dimensions `(cols, rows)`.
    pub fn grid_size(&self) -> (u16, u16) {
        let (rows, cols) = self.render.size;
        if rows > 0 && cols > 0 {
            return (cols, rows);
        }
        let t = self.io.terminal().lock();
        (t.cols() as u16, t.rows() as u16)
    }

    /// Total bytes of process output parsed so far (diagnostics, throughput probes).
    pub fn bytes_parsed(&self) -> u64 {
        self.io.bytes_parsed()
    }

    /// When the parser thread last put process output into the grid — the moment the
    /// latest bytes became render-ready, independent of when the UI thread next runs.
    pub fn last_parsed_at(&self) -> Option<Instant> {
        self.io.last_parsed_at()
    }

    /// When the grid was last painted and how many output bytes were parsed by then — the
    /// frame that shows a given byte is the first paint whose count covers it (latency and
    /// throughput probes).
    pub fn last_paint(&self) -> Option<(Instant, u64)> {
        self.render.last_paint
    }

    /// Headless session state (shell state, cwd, header).
    pub fn session(&self) -> &TermSession {
        &self.session
    }

    /// The spec, with the live cwd for workspace restore.
    pub fn spec(&self) -> BlockSpec {
        let mut spec = self.spec.clone();
        if let Some(cwd) = self.session.cwd() {
            spec.cwd = Some(cwd.to_owned());
        }
        spec
    }

    /// Re-read theme tokens from the host (appearance change).
    pub fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        self.tokens_seen = self.host.tokens(cx);
        self.theme = Theme::new(self.tokens_seen.clone(), self.opts.reduce_motion)
            .with_font_size(font_size_from_meta(&self.spec.meta));
        self.render.metrics = None;
        self.render.cache.clear();
        cx.notify();
    }

    /// Pick up a theme change made by the host (the shell notifies mounted blocks when it
    /// switches tokens; a hidden pane catches up when it is shown again).
    pub(crate) fn sync_theme(&mut self, cx: &mut Context<Self>) {
        if self.host.tokens(cx) != self.tokens_seen {
            self.refresh_theme(cx);
        }
    }

    // ── PTY events ────────────────────────────────────────────────────────────────────────

    fn drain_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut redraw = false;
        for ev in self.io.drain() {
            match ev {
                PtyEvent::Signals(signals) => {
                    let fx = self.session.on_signals(signals);
                    self.apply(fx, window, cx);
                }
                PtyEvent::Wake => {
                    redraw = true;
                    if self.conn_phase == ConnPhase::Connected && self.pending_startup_snippet.is_some() {
                        self.deliver_pending_startup_snippet();
                    }
                }
                PtyEvent::Eof => {
                    if self.conn_phase == ConnPhase::Connected {
                        if self.should_auto_drop_to_shell() {
                            self.drop_to_local_shell(window, cx);
                        } else {
                            self.exited = true;
                            redraw = true;
                            if !self.spec.connection.is_local() && self.auto_reconnect_enabled() {
                                self.schedule_reconnect(window, cx);
                            }
                        }
                    }
                }
            }
        }
        if redraw {
            if self.search.is_open() && self.last_search.elapsed() >= SEARCH_REFRESH {
                self.search.refresh(&self.io.terminal().lock());
                self.last_search = Instant::now();
            }
            self.repaint_output(cx);
        }
    }

    /// Repaint for new output: next frame, or — while a flood is streaming in — once
    /// [`FLOOD_FRAME`] has passed since the last paint. Hidden panes skip redraws until shown.
    fn repaint_output(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let wait = if self.exited {
            Duration::ZERO
        } else {
            flood_wait(self.render.last_paint, self.io.bytes_parsed(), Instant::now())
        };
        if wait.is_zero() {
            self.flood_task = None;
            cx.notify();
        } else if self.flood_task.is_none() {
            self.flood_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |v, cx| {
                    v.flood_task = None;
                    cx.notify();
                });
            }));
        }
    }

    fn apply(&mut self, effects: Vec<Effect>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.spec.block_id.clone();
        for fx in effects {
            match fx {
                Effect::Publish(update) => self.host.publish_term_state(update, cx),
                Effect::HeaderChanged => {
                    let _ =
                        self.host
                            .request(HostRequest::HeaderChanged { block_id: id.clone() }, window, cx);
                    cx.notify();
                }
                Effect::Clipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                Effect::Attention => {
                    let _ = self
                        .host
                        .request(HostRequest::Attention { block_id: id.clone() }, window, cx);
                }
                Effect::Toast(t) => self.show_toast(t, cx),
                Effect::Write(bytes) => self.io.write(bytes),
                Effect::Meta(updates) => self.persist_meta(updates, window, cx),
                Effect::ZtRequest(req) => {
                    cx.emit(TermEvent::ZtRequest(req.clone()));
                    match self.opts.zt_handler.clone() {
                        Some(ZtHandler(h)) => h(&id, req, window, cx),
                        None => {
                            let fx = self.session.zt_fallback(&req);
                            self.apply(fx, window, cx);
                        }
                    }
                }
            }
        }
    }

    /// Update pane visibility (`TRM-015`): hidden panes suspend blink/pulse/poll timers and drop
    /// their GPU `RowCache<RowPaint>` to reclaim memory; returning to visible resumes cleanly.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if !visible {
            self.blink_task = None;
            self.pulse_task = None;
            self.flood_task = None;
            self.hover = None;
            self.render.cache.clear();
        } else {
            self.sync_pulse(cx);
            cx.notify();
        }
    }

    /// Whether this pane is currently visible in the shell viewport.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    fn poll_process(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible || self.conn_phase != ConnPhase::Connected || self.poll_in_flight {
            return;
        }
        self.poll_in_flight = true;
        let backend = std::sync::Arc::clone(self.io.backend());
        let need_cwd = !self.session.has_cur_cwd();
        // Run potentially blocking backend/UDS `proc_info` strictly off the GPUI main thread (`TRM-015`).
        cx.spawn_in(window, async move |this, cx| {
            let (fg, cwd, exit) = cx
                .background_executor()
                .spawn(async move {
                    let mut b = backend.lock();
                    let cwd = if need_cwd { b.process_cwd() } else { None };
                    (b.foreground_name(), cwd, b.try_wait())
                })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.poll_in_flight = false;
                if !v.visible || v.conn_phase != ConnPhase::Connected {
                    return;
                }
                let mut fx = v.session.on_foreground(fg.as_deref());
                fx.extend(v.session.tick(Instant::now()));
                if let Some(cwd) = cwd {
                    fx.extend(v.session.on_process_cwd(&cwd.to_string_lossy()));
                }
                if exit.is_some() && !v.exited {
                    if v.should_auto_drop_to_shell() {
                        v.drop_to_local_shell(w, cx);
                    } else {
                        v.exited = true;
                        cx.notify();
                    }
                }
                v.apply(fx, w, cx);
            });
        })
        .detach();
    }

    // ── Crash restore (`crate::restore`) ─────────────────────────────────────────────────

    /// Store the local restore config used for shell fallback when a custom `argv` exits.
    pub(crate) fn set_restore_config(&mut self, cfg: crate::restore::RestoreConfig) {
        self.restore_cfg = Some(cfg);
    }

    /// Whether an exited local pane can start a fresh interactive shell in-place.
    pub(crate) fn can_restart_local_shell(&self) -> bool {
        self.spec.connection.is_local()
            && self.restore_cfg.is_some()
            && self.shell_fallback_task.is_none()
    }

    fn should_auto_drop_to_shell(&self) -> bool {
        if !self.can_restart_local_shell() || self.dropped_to_shell {
            return false;
        }
        if self
            .spec
            .meta
            .get("close_on_exit")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            return false;
        }
        self.restore_cfg
            .as_ref()
            .and_then(|cfg| cfg.argv_of.as_ref())
            .and_then(|f| f(&self.spec))
            .is_some()
    }

    /// Drop cleanly into the user's normal interactive shell inside this pane (`cwd` preserved)
    /// when a custom `argv` command (such as `agy` or `zt run`) exits, or when clicking
    /// "Restart shell" on an exited local pane.
    pub(crate) fn drop_to_local_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cfg) = self.restore_cfg.clone() else {
            return;
        };
        if !self.spec.connection.is_local() || self.shell_fallback_task.is_some() {
            return;
        }
        self.dropped_to_shell = true;
        self.exited = false;
        let (rows, cols) = if self.render.size.0 > 0 && self.render.size.1 > 0 {
            self.render.size
        } else {
            (24, 80)
        };
        let size = crate::backend::GridSize {
            rows: rows.max(1),
            cols: cols.max(2),
            pixel_width: 0,
            pixel_height: 0,
        };
        let hot = self.host.hot_cwd(cx).cwd;
        let mut shell_spec = self.spec.clone();
        if let Some(cur) = self.session.cwd()
            && std::path::Path::new(cur).is_dir()
        {
            shell_spec.cwd = Some(cur.to_owned());
        } else if !shell_spec
            .cwd
            .as_deref()
            .is_some_and(|c| std::path::Path::new(c).is_dir())
        {
            shell_spec.cwd = Some(hot.clone());
        }
        shell_spec.meta.remove(crate::restore::META_JOB);
        shell_spec.meta.remove(crate::restore::META_AGENT);
        shell_spec.meta.remove(crate::restore::META_PENDING_INPUT);

        let shell_cfg = crate::restore::RestoreConfig {
            durable: cfg.durable.clone(),
            shell: cfg.shell.clone(),
            argv_of: None,
            resume_agents: false,
        };
        self.shell_fallback_task = Some(cx.spawn_in(window, async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { crate::restore::open(&shell_cfg, &shell_spec, size, Some(&hot)) })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.finish_local_shell_fallback(res, size, cfg, w, cx);
            });
        }));
        cx.notify();
    }

    fn finish_local_shell_fallback(
        &mut self,
        result: std::io::Result<crate::restore::Opened>,
        size: crate::backend::GridSize,
        cfg: crate::restore::RestoreConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shell_fallback_task = None;
        match result {
            Ok(opened) => {
                let (rows, cols) = if self.render.size.0 > 0 && self.render.size.1 > 0 {
                    self.render.size
                } else {
                    (size.rows.max(1), size.cols.max(2))
                };
                let terminal = zenterm_vt::Terminal::new(rows, cols, self.opts.scrollback, self.opts.policy);
                let pipe_cfg = zenterm_vt::PipelineConfig {
                    ring_bytes: self.opts.ring_bytes,
                    ..zenterm_vt::PipelineConfig::default()
                };
                let meta = opened.initial_meta(&self.spec);
                let pane_restore = opened.pane_restore(&self.spec);
                let durable = cfg.durable.zip(opened.job.clone());
                match PaneIo::start_with_config(opened.backend, terminal, pipe_cfg) {
                    Ok((io, bell)) => {
                        self.io = io;
                        if rows > 0 && cols > 0 {
                            self.io.resize(crate::backend::GridSize {
                                rows,
                                cols,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        }
                        self.exited = false;
                        self.session.set_restore(pane_restore);
                        self.restore.durable = durable;
                        crate::restore::merge_meta(&mut self.spec, &meta);
                        if !meta.is_empty() {
                            self.persist_meta(meta, window, cx);
                        }
                        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
                            let mut bell = bell;
                            while bell.next().await.is_some() {
                                if this.update_in(cx, |v, w, cx| v.drain_events(w, cx)).is_err() {
                                    break;
                                }
                            }
                        }));
                        let _ = self.host.request(
                            HostRequest::HeaderChanged {
                                block_id: self.spec.block_id.clone(),
                            },
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "fallback shell pipeline start failed");
                        self.exited = true;
                        cx.notify();
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "fallback local shell spawn failed");
                self.exited = true;
                cx.notify();
            }
        }
    }

    /// Install the restore state chosen by the factory (job id, replayed state, tokens).
    pub(crate) fn install_restore(
        &mut self,
        r: crate::restore::Installed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.session.set_restore(r.pane);
        self.restore = r.view;
        crate::restore::merge_meta(&mut self.spec, &r.meta);
        let mut fx = Vec::new();
        if !r.meta.is_empty() {
            fx.push(Effect::Meta(r.meta));
        }
        fx.extend(self.session.on_signals(r.replay_signals));
        let needs_pending = self.session.restore().needs_pending_input_restore();
        // The host learns about the block once mounting finishes.
        cx.defer_in(window, move |v, w, cx| {
            v.apply(fx, w, cx);
            if needs_pending {
                v.arm_pending_input_restore(w, cx);
            }
        });
    }

    /// Watch a respawned pane until its shell prompt or TUI composer (bracketed paste) settles,
    /// then re-inject `term:pending_input` so unsubmitted injected prompts survive restarts.
    fn arm_pending_input_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.restore().needs_pending_input_restore() {
            return;
        }
        if self.opts.settle_bytes.is_some() {
            self.deliver_pending_input_restore(window, cx);
            return;
        }
        let is_argv = self.session.restore().is_argv();
        self.pending_input_restore_task = Some(cx.spawn_in(window, async move |this, cx| {
            const POLL_STEP: Duration = Duration::from_millis(100);
            const MAX_POLLS: usize = 250; // 25 s bounded wait
            for _ in 0..MAX_POLLS {
                let decision = this.update_in(cx, |v, w, cx| {
                    if v.exited || !v.session.restore().needs_pending_input_restore() {
                        v.pending_input_restore_task = None;
                        return true;
                    }
                    let bracketed = v.io.terminal().lock().mode_bracketed_paste();
                    let parsed = v.io.bytes_parsed();
                    let quiet =
                        v.io.last_parsed_at()
                            .map(|t| t.elapsed())
                            .unwrap_or(Duration::ZERO);
                    let elapsed = v.started.elapsed();
                    let waiting_agent = v.session.restore().is_awaiting_agent_resume();
                    let tui_or_agent = waiting_agent || is_argv;
                    let ready = (!waiting_agent && v.session.is_ready())
                        || (bracketed
                            && parsed > 0
                            && quiet >= Duration::from_millis(600)
                            && elapsed >= Duration::from_millis(600))
                        || (!tui_or_agent
                            && parsed > 0
                            && elapsed >= Duration::from_millis(1500)
                            && quiet >= Duration::from_millis(1000))
                        || (tui_or_agent
                            && parsed > 0
                            && elapsed >= Duration::from_secs(12)
                            && quiet >= Duration::from_millis(1200))
                        || (parsed > 0 && elapsed >= Duration::from_secs(20));
                    if ready {
                        v.deliver_pending_input_restore(w, cx);
                        return true;
                    }
                    false
                });
                match decision {
                    Ok(true) | Err(_) => return,
                    Ok(false) => cx.background_executor().timer(POLL_STEP).await,
                }
            }
            let _ = this.update_in(cx, |v, w, cx| {
                if !v.exited && v.session.restore().needs_pending_input_restore() {
                    v.deliver_pending_input_restore(w, cx);
                } else {
                    v.pending_input_restore_task = None;
                }
            });
        }));
    }

    fn deliver_pending_input_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_input_restore_task = None;
        let Some(draft) = self.session.restore().pending_input().cloned() else {
            return;
        };
        if !self.session.restore().needs_pending_input_restore() {
            return;
        }
        let bracketed = self.io.terminal().lock().mode_bracketed_paste();
        let Ok((bytes, deferred_enter)) =
            crate::session::prepare_inject_input(&draft.text, draft.submit, bracketed)
        else {
            if let Some(fx) = self.session.restore_mut().clear_pending_input() {
                self.apply(vec![fx], window, cx);
            }
            return;
        };
        if !bytes.is_empty() {
            self.write_input(bytes, cx);
        }
        let job_id = self.durable_job().map(str::to_owned);
        if deferred_enter {
            if bracketed && self.opts.settle_bytes.is_none() {
                if let Some(fx) = self
                    .session
                    .restore_mut()
                    .mark_pending_input_delivered(job_id.as_deref(), false)
                {
                    self.apply(vec![fx], window, cx);
                }
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(INJECT_ENTER_DELAY).await;
                    let _ = this.update_in(cx, |v, w, cx| {
                        v.write_input(b"\r".to_vec(), cx);
                        if let Some(fx) = v.session.restore_mut().clear_pending_input() {
                            v.apply(vec![fx], w, cx);
                        }
                    });
                })
                .detach();
            } else {
                self.write_input(b"\r".to_vec(), cx);
                if let Some(fx) = self
                    .session
                    .restore_mut()
                    .mark_pending_input_delivered(job_id.as_deref(), true)
                {
                    self.apply(vec![fx], window, cx);
                }
            }
        } else if let Some(fx) = self
            .session
            .restore_mut()
            .mark_pending_input_delivered(job_id.as_deref(), false)
        {
            self.apply(vec![fx], window, cx);
        }
        self.show_toast(
            Toast {
                kind: ToastKind::Info,
                message: "Restored injected input draft".into(),
            },
            cx,
        );
    }

    fn note_outgoing_user_bytes(&mut self, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let job_id = self.durable_job().map(str::to_owned);
        if let Some(fx) = self
            .session
            .restore_mut()
            .on_user_input_bytes(bytes, job_id.as_deref())
        {
            self.apply(vec![fx], window, cx);
        }
    }

    /// Merge into the spec meta and hand the change to the host (explicit meta sink, else
    /// direct `ShellHostApi::merge_block_meta`, else the zt handler's `meta.set` route).
    fn persist_meta(
        &mut self,
        updates: serde_json::Map<String, serde_json::Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::restore::merge_meta(&mut self.spec, &updates);
        let id = self.spec.block_id.clone();
        if let Some(crate::restore::MetaSink(sink)) = self.restore.meta_sink.clone() {
            sink(&id, &updates, window, cx);
        } else if self.host.merge_block_meta(&id, &updates, window, cx) {
            // Persisted directly through the bound shell host (works even during startup
            // before `Hub::bind` runs, and commits synchronously to SQLite).
        } else if let Some(ZtHandler(h)) = self.opts.zt_handler.clone() {
            let req = serde_json::json!({"verb": "meta.set", "block": id.as_str(), "meta": updates});
            h(&id, req, window, cx);
        }
    }

    /// The pane is being closed by the user: kill its durable job and remove the record
    /// (dropping the view only detaches, so a crash-like teardown keeps the job).
    pub fn close_pane(&mut self) {
        if let Some((jobs, job)) = self.restore.durable.take()
            && !jobs.close_block(&self.spec.block_id)
        {
            jobs.close_job(job);
        }
    }

    /// The durable job behind this pane, if any.
    pub fn durable_job(&self) -> Option<&str> {
        self.restore.durable.as_ref().map(|(_, j)| j.as_str())
    }

    /// The restore notice shown at the first prompt (`Resumed claude session 0b7c2a3e`).
    pub fn restore_notice(&self) -> Option<&str> {
        self.session.restore().notice()
    }

    /// The currently displayed transient toast, if any.
    pub fn active_toast(&self) -> Option<&Toast> {
        self.toast.as_ref()
    }

    /// Show a transient toast (auto-hides; stays put in deterministic mode).
    pub fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.toast = Some(toast);
        if self.opts.settle_bytes.is_none() {
            self.toast_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TOAST_FOR).await;
                let _ = this.update(cx, |v, cx| {
                    v.toast = None;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    // ── Output to the PTY ─────────────────────────────────────────────────────────────────

    /// Install the remote channel opener used for auto-reconnect / manual retry (`V15` §2.3).
    pub fn set_remote_opener(&mut self, opener: crate::channels::RemoteOpener) {
        self.remote_opener = Some(opener);
    }

    fn auto_reconnect_enabled(&self) -> bool {
        self.spec
            .meta
            .get(crate::channels::META_AUTO_RECONNECT)
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
            && self.opts.settle_bytes.is_none()
    }

    fn schedule_reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reconnect_task.is_some() {
            return;
        }
        let Some(delay) = self.reconnect_policy.next_delay() else {
            return;
        };
        self.reconnect_countdown = Some(delay.as_secs().max(1));
        self.reconnect_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.reconnect_task = None;
                v.reconnect_now(w, cx);
            });
        }));
    }

    /// Current asynchronous connection phase (`TRM-014`).
    pub fn conn_phase(&self) -> &ConnPhase {
        &self.conn_phase
    }

    fn arm_startup_snippet_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_startup_snippet.is_none() {
            return;
        }
        self.startup_snippet_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |v, _| {
                if v.conn_phase == ConnPhase::Connected {
                    v.deliver_pending_startup_snippet();
                }
            });
        }));
    }

    fn deliver_pending_startup_snippet(&mut self) {
        self.startup_snippet_task = None;
        let Some(snippet) = self.pending_startup_snippet.take() else {
            return;
        };
        let bracketed = self.io.terminal().lock().mode_bracketed_paste();
        if let Ok((bytes, deferred_enter)) = crate::session::prepare_inject_input(&snippet, true, bracketed) {
            if !bytes.is_empty() {
                self.io.write(bytes);
            }
            if deferred_enter {
                self.io.write(b"\r".to_vec());
            }
        }
    }

    /// Connect (or reconnect) a remote channel off the GPUI main thread (`TRM-014`, `R1`).
    pub(crate) fn begin_async_connect(
        &mut self,
        size: crate::backend::GridSize,
        is_reconnect: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.conn_phase == ConnPhase::Connecting {
            return;
        }
        self.conn_phase = ConnPhase::Connecting;
        self.exited = false;
        self.reconnect_task = None;
        self.reconnect_countdown = None;
        let spec = self.spec.clone();
        let opener = self.remote_opener.clone();
        self.connect_task = Some(cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::channels::open_channel_backend(&spec, size, opener.as_ref()) })
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.finish_async_connect(result, size, is_reconnect, w, cx);
            });
        }));
        cx.notify();
    }

    fn finish_async_connect(
        &mut self,
        result: std::io::Result<Box<dyn crate::backend::PtyBackend>>,
        size: crate::backend::GridSize,
        is_reconnect: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.connect_task = None;
        match result {
            Ok(backend) => {
                let backend = crate::channels::maybe_wrap_logging(backend, &self.spec);
                let (rows, cols) = if self.render.size.0 > 0 && self.render.size.1 > 0 {
                    self.render.size
                } else {
                    (size.rows.max(1), size.cols.max(1))
                };
                let terminal = zenterm_vt::Terminal::new(rows, cols, self.opts.scrollback, self.opts.policy);
                let pipe_cfg = zenterm_vt::PipelineConfig {
                    ring_bytes: self.opts.ring_bytes,
                    ..zenterm_vt::PipelineConfig::default()
                };
                match PaneIo::start_with_config(backend, terminal, pipe_cfg) {
                    Ok((io, bell)) => {
                        self.io = io;
                        if rows > 0 && cols > 0 {
                            self.io.resize(crate::backend::GridSize {
                                rows,
                                cols,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        }
                        self.conn_phase = ConnPhase::Connected;
                        self.exited = false;
                        self.reconnect_policy.reset();
                        self._tasks.push(cx.spawn_in(window, async move |this, cx| {
                            let mut bell = bell;
                            while bell.next().await.is_some() {
                                if this.update_in(cx, |v, w, cx| v.drain_events(w, cx)).is_err() {
                                    break;
                                }
                            }
                        }));
                        // Re-arm startup snippet on initial connect (`Y4`).
                        if !is_reconnect && self.pending_startup_snippet.is_some() {
                            self.arm_startup_snippet_timer(window, cx);
                        }
                        if is_reconnect {
                            self.show_toast(
                                Toast {
                                    kind: ToastKind::Success,
                                    message: format!("Reconnected to {}", self.spec.connection.short_label()),
                                },
                                cx,
                            );
                        }
                        let _ = self.host.request(
                            HostRequest::HeaderChanged {
                                block_id: self.spec.block_id.clone(),
                            },
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                    Err(e) => {
                        self.conn_phase = ConnPhase::Failed(e.to_string());
                        self.exited = true;
                        let _ = self.host.request(
                            HostRequest::HeaderChanged {
                                block_id: self.spec.block_id.clone(),
                            },
                            window,
                            cx,
                        );
                        cx.notify();
                    }
                }
            }
            Err(e) => {
                let msg = e.to_string();
                let terminal_refusal = msg.contains("host key")
                    || msg.contains("cancelled")
                    || msg.contains("man-in-the-middle");
                self.conn_phase = ConnPhase::Failed(msg.clone());
                self.exited = true;
                if is_reconnect {
                    self.show_toast(
                        Toast {
                            kind: ToastKind::Warning,
                            message: format!("Reconnect failed: {msg}"),
                        },
                        cx,
                    );
                    if self.auto_reconnect_enabled() && !terminal_refusal {
                        self.schedule_reconnect(window, cx);
                    }
                }
                let _ = self.host.request(
                    HostRequest::HeaderChanged {
                        block_id: self.spec.block_id.clone(),
                    },
                    window,
                    cx,
                );
                cx.notify();
            }
        }
    }

    /// Manually reconnect a dropped or failed remote session off the UI thread (`TRM-014`, `R1`).
    pub fn reconnect_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.conn_phase == ConnPhase::Connecting {
            return;
        }
        let (rows, cols) = self.render.size;
        let size = crate::backend::GridSize {
            rows: if rows > 0 { rows } else { 24 },
            cols: if cols > 0 { cols } else { 80 },
            pixel_width: 0,
            pixel_height: 0,
        };
        self.begin_async_connect(size, true, window, cx);
    }

    /// Send user-typed bytes to this pane AND fan out via Broadcast Input when active (`V15` §3.2).
    pub fn write_user_input(&mut self, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        self.write_user_input_inner(bytes, true, window, cx);
    }

    fn write_user_input_inner(
        &mut self,
        bytes: Vec<u8>,
        track_pending: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if bytes.is_empty() {
            return;
        }
        if track_pending {
            self.note_outgoing_user_bytes(&bytes, window, cx);
        }
        let fanout = self.broadcast_active.then(|| bytes.clone());
        self.write_input(bytes, cx);
        if let Some(b) = fanout {
            let _ = self.host.request(
                HostRequest::BroadcastBytes {
                    source_block: self.spec.block_id.clone(),
                    bytes: b,
                },
                window,
                cx,
            );
        }
    }

    /// Send user input: snaps the viewport back to live output and clears the selection.
    pub fn write_input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        let local_echo = matches!(
            self.spec.connection,
            zenterm_view_api::ConnectionRef::Serial { .. }
        ) && self.spec.meta.get("serial:local_echo").and_then(|v| v.as_bool()) == Some(true);
        // Repaint now only when the input itself changed what is shown (viewport snap,
        // selection cleared, cursor un-blinked); an echo repaints through the PTY wake-up.
        // A speculative repaint here would present a frame without the echo and, with the
        // drawable queue full, hold the UI thread until the next vsync — delaying the echo.
        let changed = {
            let mut t = self.io.terminal().lock();
            let scrolled = t.display_offset() > 0;
            if scrolled {
                t.scroll_to_bottom();
            }
            let sel = t.term_mut().selection.take().is_some();
            if local_echo {
                for &b in &bytes {
                    if b == b'\r' {
                        t.advance(b"\r\n");
                    } else if b == 0x7f || b == 0x08 {
                        t.advance(b"\x08 \x08");
                    } else if b == b'\n' || b == b'\t' || (0x20..0x7f).contains(&b) || b >= 0x80 {
                        t.advance(&[b]);
                    }
                }
            }
            scrolled || sel || local_echo
        };
        self.io.write(bytes);
        let was_on = self.cursor_on;
        self.restart_blink(cx);
        if changed || !was_on {
            cx.notify();
        }
    }

    /// Route a host command.
    pub fn handle_command(
        &mut self,
        cmd: BlockCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), HostError> {
        match cmd {
            BlockCommand::CdTo { path } => {
                let bytes = self.session.cd_to(&path)?;
                self.write_input(bytes, cx);
                Ok(())
            }
            BlockCommand::Paste { text } => {
                self.paste_text_in(&text, Some(window), cx);
                Ok(())
            }
            BlockCommand::InjectInput { text, enter } => {
                let bracketed = self.io.terminal().lock().mode_bracketed_paste();
                let clean_text = crate::session::sanitize_inject_text(&text)?;
                let (bytes, deferred_enter) = crate::session::prepare_inject_input(&text, enter, bracketed)?;
                self.pending_input_restore_task = None;
                let job_id = self.durable_job().map(str::to_owned);
                // Persist unsubmitted injected text immediately to SQLite so crash/restart never
                // loses it; also guard the 30 ms deferred-Enter window before `\r` is written.
                if !clean_text.is_empty() && !enter {
                    if let Some(fx) =
                        self.session
                            .restore_mut()
                            .record_injected(&clean_text, false, job_id.as_deref())
                    {
                        self.apply(vec![fx], window, cx);
                    }
                } else if !clean_text.is_empty()
                    && deferred_enter
                    && bracketed
                    && self.opts.settle_bytes.is_none()
                {
                    if let Some(fx) =
                        self.session
                            .restore_mut()
                            .record_injected(&clean_text, true, job_id.as_deref())
                    {
                        self.apply(vec![fx], window, cx);
                    }
                } else if enter && let Some(fx) = self.session.restore_mut().clear_pending_input() {
                    self.apply(vec![fx], window, cx);
                }
                if !bytes.is_empty() {
                    self.write_input(bytes, cx);
                }
                if deferred_enter {
                    if bracketed && self.opts.settle_bytes.is_none() {
                        cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor().timer(INJECT_ENTER_DELAY).await;
                            let _ = this.update_in(cx, |v, w, cx| {
                                v.write_input(b"\r".to_vec(), cx);
                                if let Some(fx) = v.session.restore_mut().clear_pending_input() {
                                    v.apply(vec![fx], w, cx);
                                }
                            });
                        })
                        .detach();
                    } else {
                        self.write_input(b"\r".to_vec(), cx);
                    }
                }
                Ok(())
            }
            BlockCommand::FillSnippet { text, execute } => {
                // Explicit user-triggered snippet/credential fill (`V15` §2.3, `DEC-13`),
                // passing through T-05 bracketed-paste & NUL hygiene.
                let bracketed = self.io.terminal().lock().mode_bracketed_paste();
                let clean_text = crate::session::sanitize_inject_text(&text)?;
                let (bytes, deferred_enter) =
                    crate::session::prepare_inject_input(&text, execute, bracketed)?;
                self.pending_input_restore_task = None;
                let job_id = self.durable_job().map(str::to_owned);
                if !clean_text.is_empty() && !execute && !crate::restore::looks_like_secret(&clean_text) {
                    if let Some(fx) =
                        self.session
                            .restore_mut()
                            .record_injected(&clean_text, false, job_id.as_deref())
                    {
                        self.apply(vec![fx], window, cx);
                    }
                } else if execute && let Some(fx) = self.session.restore_mut().clear_pending_input() {
                    self.apply(vec![fx], window, cx);
                }
                if !bytes.is_empty() {
                    self.write_user_input_inner(bytes, false, window, cx);
                }
                if deferred_enter {
                    self.write_user_input_inner(b"\r".to_vec(), false, window, cx);
                }
                Ok(())
            }
            BlockCommand::SetBroadcast { active, peer_count } => {
                self.broadcast_active = active;
                self.broadcast_peers = peer_count;
                cx.notify();
                Ok(())
            }
            BlockCommand::ReceiveBroadcastBytes { bytes } => {
                self.note_outgoing_user_bytes(&bytes, window, cx);
                self.write_input(bytes, cx);
                Ok(())
            }
            BlockCommand::Focus => {
                window.focus(&self.focus);
                Ok(())
            }
            BlockCommand::OpenPath { .. } => Err(HostError::Unsupported),
        }
    }

    /// Paste through the guard (confirmation sheet when confirmation is needed).
    pub fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.paste_text_in(text, None, cx);
    }

    pub(crate) fn paste_text_in(&mut self, text: &str, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let (bracketed, alt_screen) = {
            let t = self.io.terminal().lock();
            (t.mode_bracketed_paste(), t.mode_alt_screen())
        };
        match self.session.paste_for(text, bracketed, alt_screen) {
            PasteOutcome::Write(bytes) => {
                let was_active = self.session.restore().has_pending_input();
                if let Some(w) = window {
                    if !was_active
                        && bracketed
                        && self.session.paste_target(bracketed, alt_screen)
                            == zenterm_vt::PasteTarget::Composer
                        && !crate::restore::looks_like_secret(text)
                    {
                        let job_id = self.durable_job().map(str::to_owned);
                        if let Some(fx) =
                            self.session
                                .restore_mut()
                                .record_injected(text, false, job_id.as_deref())
                        {
                            self.apply(vec![fx], w, cx);
                        }
                        self.write_user_input_inner(bytes, false, w, cx);
                    } else {
                        self.write_user_input(bytes, w, cx);
                    }
                } else {
                    self.write_input(bytes, cx);
                }
            }
            PasteOutcome::NeedsConfirm => cx.notify(),
            PasteOutcome::Empty => {}
        }
    }

    pub(crate) fn confirm_paste(&mut self, cx: &mut Context<Self>) {
        self.confirm_paste_in(None, cx);
    }

    pub(crate) fn confirm_paste_in(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        if let Some(bytes) = self.session.confirm_paste() {
            let (bracketed, alt_screen) = {
                let t = self.io.terminal().lock();
                (t.mode_bracketed_paste(), t.mode_alt_screen())
            };
            let was_active = self.session.restore().has_pending_input();
            if let Some(w) = window {
                if !was_active
                    && bracketed
                    && self.session.paste_target(bracketed, alt_screen) == zenterm_vt::PasteTarget::Composer
                {
                    let inner = bytes
                        .strip_prefix(b"[200~")
                        .and_then(|b| b.strip_suffix(b"[201~"))
                        .unwrap_or(&bytes);
                    if let Ok(text) = std::str::from_utf8(inner)
                        && !crate::restore::looks_like_secret(text)
                    {
                        let job_id = self.durable_job().map(str::to_owned);
                        if let Some(fx) =
                            self.session
                                .restore_mut()
                                .record_injected(text, false, job_id.as_deref())
                        {
                            self.apply(vec![fx], w, cx);
                        }
                        self.write_user_input_inner(bytes, false, w, cx);
                        cx.notify();
                        return;
                    }
                }
                self.write_user_input(bytes, w, cx);
            } else {
                self.write_input(bytes, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn cancel_paste(&mut self, cx: &mut Context<Self>) {
        self.session.cancel_paste();
        cx.notify();
    }

    pub(crate) fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        match link_action(url, self.opts.policy.allow_file_links) {
            LinkAction::Open(u) => cx.open_url(&u),
            LinkAction::Confirm(u) => {
                self.link_confirm = Some(u);
                cx.notify();
            }
            LinkAction::Deny(u) => self.show_toast(
                Toast {
                    kind: ToastKind::Error,
                    message: format!(
                        "Blocked link: {}",
                        u.chars().filter(|c| !c.is_control()).take(80).collect::<String>()
                    ),
                },
                cx,
            ),
        }
    }

    pub(crate) fn resolve_link_confirm(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(url) = self.link_confirm.take()
            && open
        {
            cx.open_url(&url);
        }
        cx.notify();
    }

    // ── Focus & blink ─────────────────────────────────────────────────────────────────────

    fn focus_changed(&mut self, focused: bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.session.set_focused(focused);
        let report = {
            let mut t = self.io.terminal().lock();
            t.set_focused(focused);
            t.term().mode().contains(TermMode::FOCUS_IN_OUT)
        };
        if report {
            self.io.write(if focused {
                b"\x1b[I".to_vec()
            } else {
                b"\x1b[O".to_vec()
            });
        }
        if focused {
            self.restart_blink(cx);
        } else {
            self.hover = None;
            self.blink_task = None;
            self.cursor_on = true;
        }
        cx.notify();
    }

    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_on = true;
        if !self.opts.blink || !self.visible {
            return;
        }
        self.blink_epoch += 1;
        let epoch = self.blink_epoch;
        let task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let alive = this.update(cx, |v, cx| {
                    if v.blink_epoch != epoch {
                        return false;
                    }
                    v.cursor_on = !v.cursor_on;
                    cx.notify();
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        });
        self.blink_task = Some(task);
    }

    /// Keep a ~30 fps repaint running while a pulsing tick is visible.
    pub(crate) fn sync_pulse(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            self.pulse_task = None;
            return;
        }
        if self.render.needs_pulse && self.pulse_task.is_none() {
            self.pulse_task = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(PULSE_FRAME).await;
                    let keep = this.update(cx, |v, cx| {
                        if v.visible && v.render.needs_pulse {
                            cx.notify();
                            true
                        } else {
                            v.pulse_task = None;
                            false
                        }
                    });
                    if !matches!(keep, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    // ── Keyboard ──────────────────────────────────────────────────────────────────────────

    pub(crate) fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let plain = !k.modifiers.platform && !k.modifiers.control && !k.modifiers.alt;
        if self.session.pending_paste().is_some() {
            let primary_only = zenterm_view_api::platform::is_primary_edit_modifier(
                k.modifiers.control,
                k.modifiers.alt,
                k.modifiers.platform,
            ) && !k.modifiers.shift;
            let cmd_only =
                k.modifiers.platform && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.shift;
            match k.key.as_str() {
                "escape" => self.cancel_paste(cx),
                "enter" if plain || primary_only || cmd_only => self.confirm_paste_in(Some(window), cx),
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if self.link_confirm.is_some() {
            match k.key.as_str() {
                "escape" => self.resolve_link_confirm(false, cx),
                "enter" => self.resolve_link_confirm(true, cx),
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if self.search.is_open() {
            if zenterm_view_api::platform::is_input_paste(
                k.key.as_str(),
                k.modifiers.control,
                k.modifiers.alt,
                k.modifiers.shift,
                k.modifiers.platform,
            ) {
                self.paste(&Paste, window, cx);
                cx.stop_propagation();
                return;
            }
            if zenterm_view_api::platform::is_text_input_char_modifier(
                k.modifiers.control,
                k.modifiers.alt,
                k.modifiers.platform,
            ) {
                let handled = match k.key.as_str() {
                    "escape" => {
                        self.search.close();
                        true
                    }
                    "enter" => {
                        let m = if k.modifiers.shift {
                            self.search.prev_match()
                        } else {
                            self.search.next_match()
                        };
                        self.reveal(m);
                        true
                    }
                    "backspace" => {
                        self.search.backspace(&self.io.terminal().lock());
                        self.reveal(self.search.current_match());
                        true
                    }
                    _ => false,
                };
                if handled {
                    cx.notify();
                    cx.stop_propagation();
                }
                return;
            }
        }
        let modes = {
            let t = self.io.terminal().lock();
            KeyModes {
                app_cursor: t.mode_app_cursor(),
                option_as_meta: self.opts.option_as_meta,
                kitty_disambiguate: t.term().mode().contains(TermMode::DISAMBIGUATE_ESC_CODES),
            }
        };
        match pane_key(k, modes) {
            // With the search pill open, editing chords must not reach the shell.
            Some(PaneKey::Bytes(_)) if self.search.is_open() => return,
            Some(PaneKey::Bytes(bytes)) => self.write_user_input(bytes, window, cx),
            Some(PaneKey::Scroll(to)) => self.scroll_to(to, cx),
            Some(PaneKey::Prompt(dir)) => self.jump_prompt(dir, cx),
            Some(PaneKey::Zoom(z)) => self.zoom_font(z, cx),
            Some(PaneKey::Copy) => self.copy(&Copy, window, cx),
            Some(PaneKey::Paste) => {
                let raw_ctrl_v = k.modifiers.control
                    && !k.modifiers.shift
                    && !k.modifiers.alt
                    && !k.modifiers.platform
                    && k.key.eq_ignore_ascii_case("v");
                self.paste_with_fallback(raw_ctrl_v, window, cx);
            }
            None => return,
        }
        cx.stop_propagation();
    }

    /// `⇧Home`/`⇧End`/`⌘Home`/`⌘End`: scrollback top / live screen (no bytes).
    pub fn scroll_to(&mut self, to: ScrollTo, cx: &mut Context<Self>) {
        let mut t = self.io.terminal().lock();
        match to {
            ScrollTo::Top => {
                let up = t.history_size().saturating_sub(t.display_offset()) as i32;
                t.scroll_display(up);
            }
            ScrollTo::Bottom => t.scroll_to_bottom(),
        }
        drop(t);
        cx.notify();
    }

    /// `⌘↑`/`⌘↓`: scroll the previous / next prompt mark to the top of the viewport.
    pub fn jump_prompt(&mut self, dir: PromptDir, cx: &mut Context<Self>) {
        let mut t = self.io.terminal().lock();
        let offset = t.display_offset();
        if let Some(target) = prompt_jump(&t.prompt_marks(), offset, t.history_size(), dir) {
            t.scroll_display(target as i32 - offset as i32);
            drop(t);
            cx.notify();
        }
    }

    /// The pane's VT core (viewport and scrollback inspection in tests and probes).
    pub fn terminal(&self) -> &zenterm_vt::SharedTerminal {
        self.io.terminal()
    }

    /// The pane font size in points (zoomed or the theme size).
    pub fn font_size(&self) -> f32 {
        f32::from(self.theme.mono_size())
    }

    /// `⌘=`/`⌘-`/`⌘0`: zoom the pane font in 1 pt steps (8–32 pt), persist it in
    /// `spec.meta["term:fontsize"]` and re-measure cells (the next layout resizes the PTY).
    pub fn zoom_font(&mut self, z: Zoom, cx: &mut Context<Self>) {
        let next = zoom_font_size(self.font_size(), z);
        set_font_size_meta(&mut self.spec.meta, next);
        self.theme = self.theme.clone().with_font_size(next);
        self.render.metrics = None;
        self.render.cache.clear();
        cx.notify();
    }

    /// Scroll so a search match is visible (centred when off-screen).
    fn reveal(&mut self, m: Option<crate::search::Match>) {
        let Some((line, _, _)) = m else { return };
        let mut t = self.io.terminal().lock();
        let rows = t.rows() as i32;
        let offset = t.display_offset() as i32;
        let r = line + offset;
        if r < 0 || r >= rows {
            let target = (rows / 2 - line).clamp(0, t.history_size() as i32);
            t.scroll_display(target - offset);
        }
    }

    // ── Actions ───────────────────────────────────────────────────────────────────────────

    pub(crate) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.io.terminal().lock().term().selection_to_string()
            && !text.is_empty()
        {
            let item = ClipboardItem::new_string(text);
            cx.write_to_clipboard(item.clone());
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            cx.write_to_primary(item);
        }
    }

    pub(crate) fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_with_fallback(false, window, cx);
    }

    fn paste_with_fallback(
        &mut self,
        forward_raw_ctrl_v_if_empty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.session.pending_paste().is_some() || self.link_confirm.is_some() {
            return;
        }
        let item = read_platform_clipboard(cx);
        let Some(item) = item else {
            if forward_raw_ctrl_v_if_empty && !self.search.is_open() {
                self.write_user_input(vec![0x16], window, cx);
            }
            return;
        };
        if let Some(text) = item.text().filter(|s| !s.is_empty()) {
            self.preedit.clear();
            if self.search.is_open() {
                let line = text.lines().next().unwrap_or_default().to_owned();
                self.search.push_str(&line, &self.io.terminal().lock());
                cx.notify();
            } else {
                self.paste_text_in(&text, Some(window), cx);
            }
            return;
        }
        if !self.search.is_open()
            && item
                .entries()
                .iter()
                .any(|e| matches!(e, ClipboardEntry::Image(_)))
        {
            let (bracketed, alt_screen) = {
                let t = self.io.terminal().lock();
                (t.mode_bracketed_paste(), t.mode_alt_screen())
            };
            if forward_raw_ctrl_v_if_empty
                || self.session.should_forward_clipboard_image(bracketed, alt_screen)
            {
                self.preedit.clear();
                self.write_user_input(vec![0x16], window, cx);
            }
            return;
        }
        if forward_raw_ctrl_v_if_empty && !self.search.is_open() {
            self.write_user_input(vec![0x16], window, cx);
        }
    }

    pub(crate) fn drop_external_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let formatted = crate::session::format_dropped_paths(paths.paths(), self.session.shell());
        if formatted.is_empty() {
            return;
        }
        window.focus(&self.focus);
        self.preedit.clear();
        let bracketed = self.io.terminal().lock().mode_bracketed_paste();
        self.write_user_input(crate::session::paste_bytes(&formatted, bracketed), window, cx);
    }

    /// Open the search pill with `query` and focus the newest match.
    pub fn open_search(&mut self, query: &str, cx: &mut Context<Self>) {
        self.search.open();
        self.search.set_query(query, &self.io.terminal().lock());
        let m = self.search.current_match();
        self.reveal(m);
        cx.notify();
    }

    pub(crate) fn find(&mut self, _: &Find, _: &mut Window, cx: &mut Context<Self>) {
        self.search.open();
        let q = self.search.query().to_owned();
        self.search.set_query(&q, &self.io.terminal().lock());
        cx.notify();
    }

    pub(crate) fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        let m = self.search.next_match();
        self.reveal(m);
        cx.notify();
    }

    pub(crate) fn find_previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        let m = self.search.prev_match();
        self.reveal(m);
        cx.notify();
    }

    pub(crate) fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        let mut t = self.io.terminal().lock();
        let top = -(t.history_size() as i32);
        let bottom = t.rows() as i32 - 1;
        let cols = t.cols();
        let mut sel = Selection::new(
            SelectionType::Simple,
            GridPoint::new(Line(top), Column(0)),
            Side::Left,
        );
        sel.update(
            GridPoint::new(Line(bottom), Column(cols.saturating_sub(1))),
            Side::Right,
        );
        t.term_mut().selection = Some(sel);
        drop(t);
        cx.notify();
    }

    pub(crate) fn clear_scrollback(&mut self, _: &ClearScrollback, _: &mut Window, cx: &mut Context<Self>) {
        // Form feed asks the shell to redraw; history is dropped by ED 3 handled by the VT.
        self.io.terminal().lock().advance(b"\x1b[3J");
        self.write_input(b"\x0c".to_vec(), cx);
    }

    pub(crate) fn page_up(&mut self, _: &ScrollPageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_lines(i32::from(self.render.size.0.max(2)) - 1, cx);
    }

    pub(crate) fn page_down(&mut self, _: &ScrollPageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.scroll_lines(-(i32::from(self.render.size.0.max(2)) - 1), cx);
    }

    pub(crate) fn confirm_paste_action(
        &mut self,
        _: &ConfirmPaste,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_paste_in(Some(window), cx);
    }

    // ── Mouse ─────────────────────────────────────────────────────────────────────────────

    fn grid_point(&self, row: usize, col: usize) -> GridPoint {
        let offset = self.io.terminal().lock().display_offset() as i32;
        GridPoint::new(Line(row as i32 - offset), Column(col))
    }

    /// Mouse reporting is active and not bypassed with Shift.
    fn reporting(&self, mods: &Modifiers) -> Option<bool> {
        let mode = *self.io.terminal().lock().term().mode();
        let on =
            mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION);
        (on && !mods.shift).then_some(mode.contains(TermMode::SGR_MOUSE))
    }

    fn mods(m: &Modifiers) -> MouseMods {
        MouseMods {
            shift: m.shift,
            alt: m.alt,
            ctrl: m.control,
        }
    }

    pub(crate) fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let Some((row, col, right)) = self.render.cell_at(ev.position) else {
            return;
        };
        let link =
            if zenterm_view_api::platform::is_link_open_modifier(ev.modifiers.control, ev.modifiers.platform)
            {
                self.io.terminal().lock().hyperlink_at(row, col)
            } else {
                None
            };
        if let Some(url) = link {
            self.open_link(&url, cx);
            return;
        }
        if let Some(sgr) = self.reporting(&ev.modifiers) {
            let button = match ev.button {
                MouseButton::Middle => MouseButtonCode::Middle,
                MouseButton::Right => MouseButtonCode::Right,
                _ => MouseButtonCode::Left,
            };
            if let Some(bytes) = encode_mouse(
                button,
                MouseAction::Press,
                row,
                col,
                Self::mods(&ev.modifiers),
                sgr,
            ) {
                self.io.write(bytes);
            }
            return;
        }
        if ev.button == MouseButton::Middle {
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if let Some(text) = zenterm_view_api::clipboard::read_primary_text(cx) {
                self.preedit.clear();
                self.paste_text_in(&text, Some(window), cx);
            }
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        let point = self.grid_point(row, col);
        let side = if right { Side::Right } else { Side::Left };
        let ty = match ev.click_count {
            2 => SelectionType::Semantic,
            n if n >= 3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let mut t = self.io.terminal().lock();
        match (&mut t.term_mut().selection, ev.modifiers.shift) {
            (Some(sel), true) => sel.update(point, side),
            (slot, _) => *slot = Some(Selection::new(ty, point, side)),
        }
        drop(t);
        self.selecting = true;
        cx.notify();
    }

    pub(crate) fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some((row, col, right)) = self.render.cell_at(ev.position) else {
            return;
        };
        if self.selecting && ev.pressed_button == Some(MouseButton::Left) {
            let point = self.grid_point(row, col);
            if let Some(sel) = self.io.terminal().lock().term_mut().selection.as_mut() {
                sel.update(point, if right { Side::Right } else { Side::Left });
            }
            cx.notify();
            return;
        }
        if ev.pressed_button.is_some()
            && let Some(sgr) = self.reporting(&ev.modifiers)
        {
            if let Some(bytes) = encode_mouse(
                MouseButtonCode::Left,
                MouseAction::Drag,
                row,
                col,
                Self::mods(&ev.modifiers),
                sgr,
            ) {
                self.io.write(bytes);
            }
            return;
        }
        self.update_hover(
            ev.position,
            zenterm_view_api::platform::is_link_open_modifier(ev.modifiers.control, ev.modifiers.platform),
            cx,
        );
    }

    pub(crate) fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.selecting = false;
            let mut t = self.io.terminal().lock();
            if t.term().selection.as_ref().is_some_and(Selection::is_empty) {
                t.term_mut().selection = None;
            }
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            let primary_text = t
                .term()
                .selection_to_string()
                .filter(|s| !s.is_empty());
            drop(t);
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            if let Some(text) = primary_text {
                cx.write_to_primary(ClipboardItem::new_string(text));
            }
            cx.notify();
            return;
        }
        if let (Some(sgr), Some((row, col, _))) =
            (self.reporting(&ev.modifiers), self.render.cell_at(ev.position))
            && let Some(bytes) = encode_mouse(
                MouseButtonCode::Left,
                MouseAction::Release,
                row,
                col,
                Self::mods(&ev.modifiers),
                sgr,
            )
        {
            self.io.write(bytes);
        }
    }

    pub(crate) fn modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = window.mouse_position();
        self.update_hover(
            pos,
            zenterm_view_api::platform::is_link_open_modifier(ev.modifiers.control, ev.modifiers.platform),
            cx,
        );
    }

    /// Cmd-hover over an OSC 8 link: underline it and show its URL.
    fn update_hover(&mut self, pos: Point<Pixels>, cmd: bool, cx: &mut Context<Self>) {
        if self.opts.static_pointer {
            return;
        }
        let next = if cmd {
            self.render.cell_at(pos).and_then(|(row, col, _)| {
                let t = self.io.terminal().lock();
                let url = t.hyperlink_at(row, col)?;
                let (mut a, mut b) = (col, col + 1);
                while a > 0 && t.hyperlink_at(row, a - 1).as_deref() == Some(url.as_str()) {
                    a -= 1;
                }
                while b < t.cols() && t.hyperlink_at(row, b).as_deref() == Some(url.as_str()) {
                    b += 1;
                }
                Some(HoverLink {
                    row,
                    cols: a..b,
                    url,
                    pos,
                })
            })
        } else {
            None
        };
        if next.as_ref().map(|h| (&h.url, h.row)) != self.hover.as_ref().map(|h| (&h.url, h.row)) {
            self.hover = next;
            cx.notify();
        }
    }

    pub(crate) fn scroll_wheel(&mut self, ev: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let lh = self.render.metrics.map_or(16.0, |m| f32::from(m.line_h));
        let dy = match ev.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(l) => l.y * lh,
        };
        self.scroll_px += dy;
        let lines = (self.scroll_px / lh).trunc() as i32;
        if lines == 0 {
            return;
        }
        self.scroll_px -= lines as f32 * lh;
        let (mode, app_cursor) = {
            let t = self.io.terminal().lock();
            (*t.term().mode(), t.mode_app_cursor())
        };
        if let Some(sgr) = self.reporting(&ev.modifiers) {
            let (row, col, _) = self.render.cell_at(ev.position).unwrap_or((0, 0, false));
            let button = if lines > 0 {
                MouseButtonCode::WheelUp
            } else {
                MouseButtonCode::WheelDown
            };
            for _ in 0..lines.unsigned_abs().min(10) {
                if let Some(bytes) = encode_mouse(
                    button,
                    MouseAction::Press,
                    row,
                    col,
                    Self::mods(&ev.modifiers),
                    sgr,
                ) {
                    self.io.write(bytes);
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            self.io.write(alternate_scroll(lines, app_cursor));
        } else {
            self.scroll_lines(lines, cx);
        }
    }

    fn scroll_lines(&mut self, lines: i32, cx: &mut Context<Self>) {
        self.io.terminal().lock().scroll_display(lines);
        cx.notify();
    }

    pub(crate) fn jump_to_bottom(&mut self, cx: &mut Context<Self>) {
        self.io.terminal().lock().scroll_to_bottom();
        cx.notify();
    }
}

impl Focusable for TermBlockView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for TermBlockView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, actual) = self.preedit.text_for_range(range);
        *adjusted = Some(actual);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.preedit.selected_range(),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.preedit.marked_range()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.preedit.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.preedit.commit(text);
        if self.session.pending_paste().is_some() || self.link_confirm.is_some() {
            cx.notify();
            return;
        }
        if self.search.is_open() {
            let clean: String = text.chars().filter(|c| !c.is_control()).collect();
            self.search.push_str(&clean, &self.io.terminal().lock());
            let m = self.search.current_match();
            self.reveal(m);
            cx.notify();
            return;
        }
        // Typed text: newlines from the IME are carriage returns, like Enter.
        self.write_user_input(text.replace('\n', "\r").into_bytes(), window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preedit.set_marked(range, text, selected);
        self.restart_blink(cx);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _element: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let cell = self.render.cursor_cell?;
        let (x, y, w, h) = self.preedit.anchor(
            range,
            (f32::from(cell.origin.x), f32::from(cell.origin.y)),
            (f32::from(cell.size.width), f32::from(cell.size.height)),
        );
        Some(Bounds::new(
            gpui::point(gpui::px(x), gpui::px(y)),
            gpui::size(gpui::px(w), gpui::px(h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod flood_tests {
    use super::*;

    #[test]
    fn floods_repaint_at_a_reduced_rate() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        // Normal output, or nothing painted yet: repaint on the next frame.
        assert_eq!(flood_wait(None, 10 * FLOOD_BYTES, t0), Duration::ZERO);
        assert_eq!(flood_wait(Some((t0, 0)), FLOOD_BYTES - 1, ms(1)), Duration::ZERO);
        // A flood: hold the repaint until a flood frame has passed since the last paint.
        assert_eq!(
            flood_wait(Some((t0, 0)), FLOOD_BYTES, ms(5)),
            FLOOD_FRAME - Duration::from_millis(5)
        );
        assert_eq!(
            flood_wait(Some((t0, 0)), FLOOD_BYTES, t0 + FLOOD_FRAME),
            Duration::ZERO
        );
    }
}
