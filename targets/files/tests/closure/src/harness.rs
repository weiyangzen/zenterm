//! Temp trees, hot-CWD bus helpers and a view-faithful tick driver.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_cwd::{ActiveContext, HotCwdBus, RootRef};
use zenterm_files_model::VfsFactory;
use zenterm_files_view::view::POLL_INTERVAL;
use zenterm_files_view::{Clock, ControllerOptions, FilesController, UiEffect};
use zenterm_view_api::{BlockId, ConnectionRef, CwdSource, HotCwdSnapshot, ShellState, TermStateUpdate};

/// A canonical temp directory with helpers to build trees in it.
pub struct Tree {
    _dir: tempfile::TempDir,
    /// Canonical root (macOS: `/private/var/...`).
    pub root: PathBuf,
}

impl Tree {
    /// Empty tree.
    pub fn new() -> Tree {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().canonicalize().expect("canonical");
        Tree { _dir: dir, root }
    }

    /// Absolute path string of `rel` (`""` = root).
    pub fn p(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.root.to_string_lossy().into_owned()
        } else {
            self.root.join(rel).to_string_lossy().into_owned()
        }
    }

    /// Create directory `rel` (and parents).
    pub fn dir(&self, rel: &str) -> String {
        std::fs::create_dir_all(self.root.join(rel)).expect("mkdir");
        self.p(rel)
    }

    /// Write file `rel` (creating parents).
    pub fn file(&self, rel: &str, body: &str) -> String {
        let p = self.root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(&p, body).expect("write");
        self.p(rel)
    }

    /// Path of this tree.
    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

/// A terminal state update as the term leaf publishes it.
pub fn term(block: &str, conn: &ConnectionRef, cwd: &str, st: ShellState) -> TermStateUpdate {
    TermStateUpdate {
        block_id: BlockId::from(block),
        connection: conn.clone(),
        cwd: Some(cwd.into()),
        source: CwdSource::Osc7,
        shell_state: Some(st),
        has_cur_cwd: true,
        agent_badge: None,
    }
}

/// A root reference (workspace or tab).
pub fn root(id: &str, conn: &ConnectionRef, path: &str) -> RootRef {
    RootRef {
        id: id.into(),
        connection: conn.clone(),
        root: path.into(),
        git_branch: None,
    }
}

/// Active context listing `terms` as the tab's terminal blocks.
pub fn ctx(workspace: Option<RootRef>, tab: Option<RootRef>, terms: &[&str]) -> ActiveContext {
    ActiveContext {
        workspace,
        tab,
        tab_term_blocks: terms.iter().map(|t| BlockId::from(*t)).collect(),
    }
}

/// A controller subscribed to the app's shared `bus` (production wiring of
/// `FilesViewFactory::with_bus`), with a fixed clock.
pub fn controller(bus: &Arc<HotCwdBus>, vfs: Arc<dyn VfsFactory>) -> FilesController {
    let opts = ControllerOptions {
        bus: Some(Arc::clone(bus)),
        clock: Clock::Fixed(1_773_482_400_000),
        ..Default::default()
    };
    FilesController::new(bus.resolve(), vfs, opts)
}

/// A controller fed by the host's polled snapshot (no shared bus: mirror mode).
pub fn controller_mirror(host: HotCwdSnapshot, vfs: Arc<dyn VfsFactory>) -> FilesController {
    FilesController::new(host, vfs, ControllerOptions::default())
}

/// Visible entry names (all rows).
pub fn names(c: &FilesController) -> Vec<String> {
    c.rows(0..c.len()).iter().map(|r| r.name.to_string()).collect()
}

/// What a [`Ticker`] observed while waiting.
#[derive(Debug, Default, Clone)]
pub struct TickReport {
    /// Time from the trigger to the tick that satisfied the condition.
    pub latency: Duration,
    /// Longest single `on_hot_tick` call (UI-thread work per frame).
    pub max_tick: Duration,
    /// Every effect produced by the ticks.
    pub effects: Vec<UiEffect>,
    /// Number of ticks run.
    pub ticks: usize,
}

impl TickReport {
    /// Whether any background tick tried to move keyboard focus.
    pub fn stole_focus(&self) -> bool {
        self.effects.iter().any(|e| matches!(e, UiEffect::Focus(_)))
    }
    /// Whether any background tick opened or closed the preview.
    pub fn touched_preview(&self) -> bool {
        self.effects
            .iter()
            .any(|e| matches!(e, UiEffect::OpenPreview(_) | UiEffect::ClosePreview))
    }
}

/// Drives `on_hot_tick` on the view's [`POLL_INTERVAL`] schedule.
///
/// The first tick after a trigger happens after `phase` (0..POLL_INTERVAL, varied by the
/// caller so latencies cover every alignment of the trigger against the view's timer).
pub fn tick_until(
    c: &mut FilesController,
    trigger: Instant,
    phase: Duration,
    timeout: Duration,
    mut done: impl FnMut(&FilesController) -> bool,
) -> Option<TickReport> {
    let mut rep = TickReport::default();
    let mut next = trigger + phase;
    loop {
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        }
        let t = Instant::now();
        let fx = c.on_hot_tick(None);
        rep.max_tick = rep.max_tick.max(t.elapsed());
        rep.ticks += 1;
        rep.effects.extend(fx);
        if done(c) {
            rep.latency = trigger.elapsed();
            return Some(rep);
        }
        if trigger.elapsed() > timeout {
            return None;
        }
        next += POLL_INTERVAL;
    }
}

/// Tick (fast) until the controller's last hot snapshot satisfies `pred` (the bus delivers
/// from its own thread). Panics after 2 s.
pub fn sync_hot(c: &mut FilesController, pred: impl Fn(&HotCwdSnapshot) -> bool) {
    let start = Instant::now();
    loop {
        let fx = c.on_hot_tick(None);
        assert!(
            !fx.iter().any(|e| matches!(e, UiEffect::Focus(_))),
            "background tick produced a focus effect"
        );
        if pred(c.model().hot()) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "hot snapshot never arrived"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Run ticks on the view schedule for `span`, collecting a report.
pub fn tick_for(c: &mut FilesController, span: Duration) -> TickReport {
    let start = Instant::now();
    let mut rep = TickReport::default();
    while start.elapsed() < span {
        let t = Instant::now();
        rep.effects.extend(c.on_hot_tick(None));
        rep.max_tick = rep.max_tick.max(t.elapsed());
        rep.ticks += 1;
        std::thread::sleep(POLL_INTERVAL);
    }
    rep
}

/// Deterministic phase sequence covering `[0, POLL_INTERVAL)`.
pub fn phase(i: usize, n: usize) -> Duration {
    POLL_INTERVAL.mul_f64(i as f64 / n.max(1) as f64)
}

/// Milliseconds with two decimals.
pub fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 100_000.0).round() / 100.0
}

/// Wait until the bus has been quiet long enough that the next change is emitted on the
/// leading edge (no trailing-edge coalescing from a previous trial).
pub fn quiet(bus: &HotCwdBus) {
    std::thread::sleep(bus.debounce() * 2 + Duration::from_millis(20));
}
