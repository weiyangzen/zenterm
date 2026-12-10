//! [`FilesController`]: the headless half of the files view. It owns the
//! [`FilesModel`], turns user intents and hot-CWD ticks into [`UiEffect`]s, and builds
//! row models for exactly the rows on screen. The GPUI view only renders and applies
//! effects, so every behaviour here is unit-testable without a window.
use crate::format::{human_size, relative_time, truncate_tail};
use crate::hot_link::{HotLink, mirror_bus};
use crate::icons::{Glyph, glyph_for, kind_label};
use gpui::SharedString;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use zenterm_cwd::HotCwdBus;
use zenterm_files_model::{FilesModel, FollowState, SortKey, VfsFactory};
use zenterm_fs::Vfs;
use zenterm_view_api::{BlockCommand, BlockId, BlockSpec, HostError, HotCwdSnapshot, ShellState};

/// Git badges for a directory, keyed by entry name (`'M'`, `'A'`, `'?'`).
pub type GitBadges = BTreeMap<String, char>;
/// Replaces the model's background git overlay (fixtures, remote providers).
pub type GitProvider = Arc<dyn Fn(&str) -> GitBadges + Send + Sync>;

/// Source of "now" for relative timestamps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Clock {
    /// Wall clock.
    #[default]
    System,
    /// Fixed epoch milliseconds (golden scenes, tests).
    Fixed(i64),
}

impl Clock {
    /// Current time in Unix epoch milliseconds.
    pub fn now_ms(self) -> i64 {
        match self {
            Clock::Fixed(t) => t,
            Clock::System => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
        }
    }
}

/// What a user-initiated focus effect targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    /// The table (it also receives the inline filter's keystrokes).
    Table,
}

/// Side effects for the view to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEffect {
    /// Re-render.
    Changed,
    /// Reveal row `i`.
    ScrollTo(usize),
    /// Move keyboard focus. Only ever produced by explicit user intents.
    Focus(FocusTarget),
    /// Show `path` in the preview pane.
    OpenPreview(String),
    /// Close the preview pane.
    ClosePreview,
}

/// State of the "cd hot terminal here" action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CdHere {
    /// Enabled: send `cmd` to `block`.
    Ready { block: BlockId, cmd: BlockCommand },
    /// Disabled: the hot terminal is running something; offer a split terminal instead.
    Busy { tooltip: String },
    /// Disabled: no terminal-backed hot location on this connection.
    Unavailable { tooltip: String },
}

impl CdHere {
    /// Whether the button is clickable.
    pub fn enabled(&self) -> bool {
        matches!(self, CdHere::Ready { .. })
    }
    /// Tooltip text.
    pub fn tooltip(&self) -> String {
        match self {
            CdHere::Ready {
                cmd: BlockCommand::CdTo { path },
                ..
            } => {
                format!("cd hot terminal to {path}")
            }
            CdHere::Ready { .. } => "cd hot terminal here".into(),
            CdHere::Busy { tooltip } | CdHere::Unavailable { tooltip } => tooltip.clone(),
        }
    }
    /// "Open split terminal here" is offered prominently whenever cd is not possible.
    pub fn offers_split(&self) -> bool {
        !self.enabled()
    }
}

/// Header status pill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pill {
    /// `● Following <term>` (emerald).
    Following { label: String },
    /// `🔒 Pinned` (amber), optionally pinned by an opened file.
    Pinned { file: Option<String> },
}

/// One rendered table row (built only for visible rows).
#[derive(Clone, Debug, PartialEq)]
pub struct RowModel {
    pub index: usize,
    pub name: SharedString,
    pub path: SharedString,
    pub glyph: Glyph,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub hidden: bool,
    pub size: SharedString,
    pub modified: SharedString,
    pub kind: &'static str,
    pub badge: Option<char>,
    pub selected: bool,
}

/// Construction options.
#[derive(Clone, Default)]
pub struct ControllerOptions {
    /// Use the app's shared bus instead of mirroring host snapshots.
    pub bus: Option<Arc<HotCwdBus>>,
    /// Override git badges (fixtures / remote providers).
    pub git: Option<GitProvider>,
    /// Source of "now" for relative timestamps.
    pub clock: Clock,
    /// Ignore the mouse: no hover highlights or tooltips (deterministic golden renders).
    pub static_pointer: bool,
}

static SPLIT_SEQ: AtomicU64 = AtomicU64::new(1);

/// Headless files-view controller.
pub struct FilesController {
    model: FilesModel,
    vfs: Arc<dyn VfsFactory>,
    link: HotLink,
    git: Option<GitProvider>,
    badges: GitBadges,
    clock: Clock,
    selected: Option<usize>,
    filter_open: bool,
}

impl FilesController {
    /// Open at the hot location. `host` is the host's current snapshot (used when no shared
    /// bus is configured).
    pub fn new(host: HotCwdSnapshot, vfs: Arc<dyn VfsFactory>, opts: ControllerOptions) -> Self {
        let (model, link) = match opts.bus {
            Some(bus) => {
                let model = FilesModel::new(Arc::clone(&bus), Arc::clone(&vfs));
                let rx = model.subscribe();
                (model, HotLink::Shared { rx, bus })
            }
            None => {
                let bus = mirror_bus(&host);
                let model = FilesModel::new(Arc::clone(&bus), Arc::clone(&vfs));
                (model, HotLink::mirror(bus, host))
            }
        };
        let mut c = Self {
            model,
            vfs,
            link,
            git: opts.git,
            badges: GitBadges::new(),
            clock: opts.clock,
            selected: None,
            filter_open: false,
        };
        c.refresh_badges();
        c
    }

    /// The model (read-only).
    pub fn model(&self) -> &FilesModel {
        &self.model
    }

    /// Filesystem of the current location. Never blocks on the network: a remote
    /// filesystem is only returned once the background loader has opened it.
    pub fn vfs(&self) -> Option<Arc<dyn Vfs>> {
        self.model.current_vfs().or_else(|| {
            let conn = self.model.location().0;
            if conn.is_local() {
                self.vfs.vfs_for(&conn).ok()
            } else {
                None
            }
        })
    }

    /// `true` while a remote listing is loading in the background.
    pub fn is_loading(&self) -> bool {
        self.model.is_loading()
    }

    /// Periodic tick: apply hot-CWD snapshots, finished background (remote) listings and
    /// git badges. Never blocks on I/O for remote folders. Produces at most
    /// [`UiEffect::Changed`] / [`UiEffect::ScrollTo`] — a background `cd` NEVER moves
    /// keyboard focus (DEC-05 "zero focus steal").
    pub fn on_hot_tick(&mut self, host: Option<HotCwdSnapshot>) -> Vec<UiEffect> {
        let mut fx = Vec::new();
        if self.link.pump(&mut self.model, host) {
            self.selected = None;
            fx.push(UiEffect::Changed);
            fx.push(UiEffect::ScrollTo(0));
        }
        let before = self.model.location();
        if self.model.poll_loads() {
            if self.model.location() != before {
                self.selected = None;
                if !fx.contains(&UiEffect::ScrollTo(0)) {
                    fx.push(UiEffect::ScrollTo(0));
                }
            } else if self.selected.is_some_and(|s| s >= self.model.visible_len()) {
                self.selected = None;
            }
            if !fx.contains(&UiEffect::Changed) {
                fx.insert(0, UiEffect::Changed);
            }
        }
        if self.refresh_badges() && fx.is_empty() {
            fx.push(UiEffect::Changed);
        }
        fx
    }

    fn refresh_badges(&mut self) -> bool {
        let dir = self.model.location().1;
        let fresh = match &self.git {
            Some(p) => p(&dir),
            None => self.model.git_status(),
        };
        if fresh != self.badges {
            self.badges = fresh;
            true
        } else {
            false
        }
    }

    fn moved(&mut self) -> Vec<UiEffect> {
        self.selected = None;
        self.refresh_badges();
        vec![UiEffect::Changed, UiEffect::ScrollTo(0)]
    }

    // ---- header ------------------------------------------------------------------------

    /// The header pill.
    pub fn pill(&self) -> Pill {
        match self.model.state() {
            FollowState::Following => Pill::Following {
                label: self.term_label(),
            },
            FollowState::AutoPinnedFile { file } => Pill::Pinned {
                file: Some(zenterm_view_api::platform::path_basename(file).to_string()),
            },
            FollowState::ManualPinned => Pill::Pinned { file: None },
        }
    }

    /// The header pill, labelling a followed terminal by `title` (e.g. its header title —
    /// shell or foreground process) when known, else as [`pill`](Self::pill) does.
    pub fn pill_titled(&self, title: Option<&str>) -> Pill {
        match (self.pill(), title) {
            (Pill::Following { .. }, Some(t)) if self.model.hot().is_terminal_backed() && !t.is_empty() => {
                Pill::Following {
                    label: truncate_tail(t, 16),
                }
            }
            (pill, _) => pill,
        }
    }

    /// Short label of the hot location's source (terminal block id, else the level),
    /// truncated at 16 characters (canon §12).
    pub fn term_label(&self) -> String {
        let hot = self.model.hot();
        let raw = match (&hot.block_id, hot.is_terminal_backed()) {
            (Some(b), true) => b.as_str().to_string(),
            _ => match hot.level {
                zenterm_view_api::ResolutionLevel::TabRoot => "tab root".into(),
                zenterm_view_api::ResolutionLevel::WorkspaceRoot => "workspace".into(),
                _ => "home".into(),
            },
        };
        truncate_tail(&raw, 16)
    }

    /// Re-sync to the hot terminal (1 click).
    pub fn follow(&mut self) -> Vec<UiEffect> {
        self.model.follow();
        let mut fx = self.moved();
        fx.push(UiEffect::ClosePreview);
        fx
    }

    /// Pin explicitly.
    pub fn pin(&mut self) -> Vec<UiEffect> {
        self.model.pin();
        vec![UiEffect::Changed]
    }

    /// Breadcrumb segments `(label, path)`.
    pub fn breadcrumbs(&self) -> Vec<(String, String)> {
        self.model.breadcrumbs()
    }

    /// The "cd hot terminal here" state.
    pub fn cd_here(&self) -> CdHere {
        match self.model.cd_hot_term_here() {
            Ok((block, cmd)) => CdHere::Ready { block, cmd },
            Err(HostError::TerminalBusy) => {
                let what = match &self.model.hot().shell_state {
                    ShellState::Running { command: Some(c) } => format!("running `{}`", truncate_tail(c, 32)),
                    ShellState::Running { command: None } => "running a command".into(),
                    _ => "not at a prompt".into(),
                };
                CdHere::Busy {
                    tooltip: format!(
                        "Hot terminal is busy ({what}) — cd would be typed into it. Use “Open split terminal here”."
                    ),
                }
            }
            Err(_) => CdHere::Unavailable {
                tooltip: "No hot terminal on this connection — open a split terminal here instead.".into(),
            },
        }
    }

    /// Spec for "Open split terminal here" with a fresh block id.
    pub fn split_term_spec(&self) -> BlockSpec {
        let n = SPLIT_SEQ.fetch_add(1, Ordering::Relaxed);
        let t = Clock::System.now_ms();
        self.model
            .split_term_here(BlockId::new(format!("blk-files-split-{t:x}-{n}")))
    }

    // ---- navigation --------------------------------------------------------------------

    /// Navigate by hand (pins). Errors leave the location unchanged.
    pub fn navigate(&mut self, path: &str) -> Vec<UiEffect> {
        match self.model.navigate(path) {
            Ok(()) => self.moved(),
            Err(e) => {
                tracing::debug!(%path, error = %e, "files: navigate refused");
                vec![]
            }
        }
    }

    /// Parent directory.
    pub fn go_up(&mut self) -> Vec<UiEffect> {
        match self.model.go_up() {
            Ok(true) => self.moved(),
            _ => vec![],
        }
    }

    /// History back.
    pub fn back(&mut self) -> Vec<UiEffect> {
        if self.model.back() { self.moved() } else { vec![] }
    }

    /// History forward.
    pub fn forward(&mut self) -> Vec<UiEffect> {
        if self.model.forward() {
            self.moved()
        } else {
            vec![]
        }
    }

    /// Re-read the directory.
    pub fn refresh(&mut self) -> Vec<UiEffect> {
        let _ = self.model.refresh();
        self.refresh_badges();
        vec![UiEffect::Changed]
    }

    /// Open row `i`: directories navigate, files auto-pin and open the preview.
    pub fn activate(&mut self, i: usize) -> Vec<UiEffect> {
        let Some(e) = self.model.visible_entry(i) else {
            return vec![];
        };
        let (is_dir, path) = (e.is_dir, e.path.clone());
        if is_dir {
            self.navigate(&path)
        } else {
            self.selected = Some(i);
            self.model.open_file(&path);
            vec![UiEffect::Changed, UiEffect::OpenPreview(path)]
        }
    }

    /// The preview pane was closed (auto-pin degrades to manual pin).
    pub fn close_preview(&mut self) -> Vec<UiEffect> {
        self.model.close_file();
        vec![UiEffect::Changed, UiEffect::ClosePreview]
    }

    // ---- selection & filter ------------------------------------------------------------

    /// Selected row.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Select row `i` (clamped).
    pub fn select(&mut self, i: usize) -> Vec<UiEffect> {
        let n = self.model.visible_len();
        if n == 0 {
            return vec![];
        }
        let i = i.min(n - 1);
        self.selected = Some(i);
        vec![UiEffect::Changed, UiEffect::ScrollTo(i)]
    }

    /// Move the selection by `delta` rows.
    pub fn move_selection(&mut self, delta: isize) -> Vec<UiEffect> {
        let cur = self
            .selected
            .map_or(if delta > 0 { -1 } else { 0 }, |s| s as isize);
        self.select((cur + delta).max(0) as usize)
    }

    /// Open the inline `/` filter (user intent → may focus the table).
    pub fn open_filter(&mut self) -> Vec<UiEffect> {
        self.filter_open = true;
        vec![UiEffect::Changed, UiEffect::Focus(FocusTarget::Table)]
    }

    /// Whether the filter bar is shown.
    pub fn filter_open(&self) -> bool {
        self.filter_open
    }

    /// Current filter query.
    pub fn filter(&self) -> &str {
        self.model.filter()
    }

    /// Replace the filter query.
    pub fn set_filter(&mut self, q: &str) -> Vec<UiEffect> {
        self.model.set_filter(q);
        self.selected = (self.model.visible_len() > 0 && !q.is_empty()).then_some(0);
        vec![UiEffect::Changed, UiEffect::ScrollTo(0)]
    }

    /// Close and clear the filter.
    pub fn close_filter(&mut self) -> Vec<UiEffect> {
        self.filter_open = false;
        self.set_filter("")
    }

    /// Toggle dot-files.
    pub fn toggle_hidden(&mut self) -> Vec<UiEffect> {
        self.model.toggle_hidden();
        self.selected = None;
        vec![UiEffect::Changed]
    }

    /// Sort by a column; clicking the active column flips direction.
    pub fn sort_by(&mut self, key: SortKey) -> Vec<UiEffect> {
        let (cur, desc) = self.model.sort();
        let desc = if cur == key {
            !desc
        } else {
            matches!(key, SortKey::Size | SortKey::Modified)
        };
        self.model.sort_by(key, desc);
        vec![UiEffect::Changed]
    }

    // ---- rows --------------------------------------------------------------------------

    /// Number of visible rows.
    pub fn len(&self) -> usize {
        self.model.visible_len()
    }

    /// No visible rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Badges for the current directory.
    pub fn badges(&self) -> &GitBadges {
        &self.badges
    }

    /// Row models for `range` only (clamped) — `O(range)`, never `O(entries)`.
    pub fn rows(&self, range: Range<usize>) -> Vec<RowModel> {
        let now = self.clock.now_ms();
        let end = range.end.min(self.len());
        (range.start.min(end)..end)
            .filter_map(|i| self.row(i, now))
            .collect()
    }

    fn row(&self, i: usize, now: i64) -> Option<RowModel> {
        let e = self.model.visible_entry(i)?;
        Some(RowModel {
            index: i,
            name: e.name.clone().into(),
            path: e.path.clone().into(),
            glyph: glyph_for(&e.name, e.is_dir),
            is_dir: e.is_dir,
            is_symlink: e.is_symlink,
            hidden: e.hidden,
            size: if e.is_dir {
                "—".into()
            } else {
                human_size(e.size).into()
            },
            modified: relative_time(e.modified_ms, now).into(),
            kind: kind_label(&e.name, e.is_dir),
            badge: self.badges.get(&e.name).copied(),
            selected: self.selected == Some(i),
        })
    }

    /// Persistable spec fields: `(cwd, pinned)`.
    pub fn persist(&self) -> (String, bool) {
        (self.model.location().1, !self.model.is_following())
    }
}

#[cfg(test)]
mod tests;
