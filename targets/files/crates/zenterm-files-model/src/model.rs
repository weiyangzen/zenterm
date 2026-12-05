//! [`FilesModel`]: the hot-window-linked explorer state machine.
use crate::git::GitOverlay;
use crate::history::{History, Location};
use crate::listing::{Listing, SortKey};
use crate::path::{breadcrumbs, normalize_location, parent};
use crate::vfs::VfsFactory;
use crossbeam_channel::Receiver;
use std::collections::BTreeMap;
use std::sync::Arc;
use zenterm_cwd::HotCwdBus;
use zenterm_fs::{DirEntry, FsError, Vfs};
use zenterm_view_api::{
    BlockCommand, BlockId, BlockSpec, ConnectionRef, HostError, HotCwdSnapshot, view_kind,
};

/// Whether the explorer tracks the hot terminal.
///
/// ```text
/// Following --open_file--> AutoPinnedFile --close_file/pin/navigate--> ManualPinned
/// Following --pin/navigate/back/forward--> ManualPinned
/// AutoPinnedFile | ManualPinned --follow() (1-click re-sync)--> Following
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum FollowState {
    /// Live-follows the hot terminal (default, DEC-05).
    #[default]
    Following,
    /// A file was opened for preview/edit; background `cd`s no longer move the explorer.
    AutoPinnedFile {
        /// The opened file.
        file: String,
    },
    /// The user pinned explicitly or navigated by hand.
    ManualPinned,
}

/// Headless explorer controller. Not tied to any UI toolkit; a view drives it from its
/// own executor (all I/O goes through the blocking [`Vfs`] API, so remote locations should
/// be driven off the UI thread).
pub struct FilesModel {
    bus: Arc<HotCwdBus>,
    factory: Arc<dyn VfsFactory>,
    /// Filesystem of the current connection (cached across same-connection moves).
    vfs: Option<(ConnectionRef, Arc<dyn Vfs>)>,
    state: FollowState,
    location: Location,
    hot: HotCwdSnapshot,
    history: History,
    listing: Listing,
    opened: Option<String>,
    last_error: Option<FsError>,
    git: GitOverlay,
}

impl std::fmt::Debug for FilesModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesModel")
            .field("state", &self.state)
            .field("location", &self.location)
            .field("hot", &self.hot)
            .field("entries", &self.listing.len())
            .field("last_error", &self.last_error)
            .finish_non_exhaustive()
    }
}

/// The location a snapshot points at, if its cwd is a valid absolute path.
fn location_of(snap: &HotCwdSnapshot) -> Option<Location> {
    normalize_location(&snap.cwd)
        .ok()
        .map(|p| (snap.connection.clone(), p))
}

impl FilesModel {
    /// A model opened at the bus's current resolution — the 5-level chain, so `$HOME` only
    /// when no focused/MRU terminal, tab root or workspace root exists. Starts
    /// [`FollowState::Following`] and lists the directory best-effort (see
    /// [`last_error`](Self::last_error)).
    pub fn new(bus: Arc<HotCwdBus>, vfs: Arc<dyn VfsFactory>) -> Self {
        let hot = bus.resolve();
        let location = location_of(&hot).unwrap_or_else(|| (hot.connection.clone(), hot.cwd.clone()));
        let mut model = Self {
            bus,
            factory: vfs,
            vfs: None,
            state: FollowState::Following,
            location,
            hot,
            history: History::default(),
            listing: Listing::default(),
            opened: None,
            last_error: None,
            git: GitOverlay::new(),
        };
        let _ = model.reload();
        model
    }

    /// Current follow state.
    pub fn state(&self) -> &FollowState {
        &self.state
    }

    /// `true` while live-following the hot terminal.
    pub fn is_following(&self) -> bool {
        self.state == FollowState::Following
    }

    /// Current `(connection, absolute path)`.
    pub fn location(&self) -> (ConnectionRef, String) {
        self.location.clone()
    }

    /// The last hot-CWD snapshot seen (applied or not).
    pub fn hot(&self) -> &HotCwdSnapshot {
        &self.hot
    }

    /// The file opened via [`open_file`](Self::open_file), if still open.
    pub fn opened_file(&self) -> Option<&str> {
        self.opened.as_deref()
    }

    /// Error of the last directory load, if it failed.
    pub fn last_error(&self) -> Option<&FsError> {
        self.last_error.as_ref()
    }

    /// Subscribe to the bus's debounced hot-CWD snapshots; feed them to
    /// [`on_hot_cwd`](Self::on_hot_cwd) or [`drain`](Self::drain).
    pub fn subscribe(&self) -> Receiver<HotCwdSnapshot> {
        self.bus.subscribe()
    }

    /// Apply a hot-CWD snapshot. Stale snapshots (older `seq`) are dropped. The snapshot
    /// is always remembered as [`hot`](Self::hot) (it gates
    /// [`cd_hot_term_here`](Self::cd_hot_term_here)), but only moves the explorer while
    /// [`FollowState::Following`]. Returns `true` if the location changed.
    pub fn on_hot_cwd(&mut self, snap: HotCwdSnapshot) -> bool {
        if snap.seq < self.hot.seq {
            return false;
        }
        self.hot = snap;
        if !self.is_following() {
            return false;
        }
        match location_of(&self.hot) {
            Some(loc) if loc != self.location => {
                self.go(loc, true);
                true
            }
            _ => false,
        }
    }

    /// Coalesce every snapshot queued on `rx` and apply only the newest.
    pub fn drain(&mut self, rx: &Receiver<HotCwdSnapshot>) -> bool {
        match rx.try_iter().last() {
            Some(snap) => self.on_hot_cwd(snap),
            None => false,
        }
    }

    /// Re-read the current directory (and kick the background git overlay).
    pub fn refresh(&mut self) -> Result<(), FsError> {
        self.reload()
    }

    /// Visible entries: hidden-filtered, fuzzy-filtered, sorted with directories first.
    pub fn entries(&self) -> Vec<DirEntry> {
        self.listing.iter().cloned().collect()
    }

    /// Number of visible entries (for `O(visible)` virtualized rendering).
    pub fn visible_len(&self) -> usize {
        self.listing.len()
    }

    /// The `i`-th visible entry without cloning.
    pub fn visible_entry(&self, i: usize) -> Option<&DirEntry> {
        self.listing.get(i)
    }

    /// Visible entries without cloning.
    pub fn visible(&self) -> impl Iterator<Item = &DirEntry> {
        self.listing.iter()
    }

    /// Every entry of the directory in sort order, ignoring the hidden and fuzzy filters.
    pub fn all_entries(&self) -> &[DirEntry] {
        self.listing.all()
    }

    /// A file was opened for preview/edit → [`FollowState::AutoPinnedFile`]. The location
    /// does not change; background `cd`s are ignored until [`follow`](Self::follow).
    pub fn open_file(&mut self, path: &str) {
        self.opened = Some(path.to_string());
        self.state = FollowState::AutoPinnedFile {
            file: path.to_string(),
        };
    }

    /// The preview was closed. An auto-pin degrades to [`FollowState::ManualPinned`]: the
    /// explorer stays where it is until [`follow`](Self::follow).
    pub fn close_file(&mut self) {
        self.opened = None;
        if matches!(self.state, FollowState::AutoPinnedFile { .. }) {
            self.state = FollowState::ManualPinned;
        }
    }

    /// Pin explicitly → [`FollowState::ManualPinned`].
    pub fn pin(&mut self) {
        self.state = FollowState::ManualPinned;
    }

    /// 1-click re-sync: back to [`FollowState::Following`] at `bus.resolve()` (undebounced),
    /// re-listing the directory even if the location is unchanged.
    pub fn follow(&mut self) {
        self.state = FollowState::Following;
        self.opened = None;
        let snap = self.bus.resolve();
        if snap.seq >= self.hot.seq {
            self.hot = snap;
        }
        match location_of(&self.hot) {
            Some(loc) if loc != self.location => self.go(loc, true),
            _ => {
                let _ = self.reload();
            }
        }
    }

    /// Navigate by hand to an absolute `path` on the current connection →
    /// [`FollowState::ManualPinned`]. Relative paths, NUL bytes and unreadable directories
    /// are rejected and leave the model unchanged.
    pub fn navigate(&mut self, path: &str) -> Result<(), FsError> {
        let conn = self.location.0.clone();
        self.navigate_on(&conn, path)
    }

    /// Like [`navigate`](Self::navigate) on an explicit connection.
    pub fn navigate_on(&mut self, conn: &ConnectionRef, path: &str) -> Result<(), FsError> {
        let path = normalize_location(path)?;
        let vfs = self.vfs_for(conn)?;
        let entries = vfs.read_dir(&path)?;
        let loc = (conn.clone(), path);
        if loc != self.location {
            self.history.visit(self.location.clone());
            self.location = loc;
        }
        self.state = FollowState::ManualPinned;
        self.loaded(entries);
        Ok(())
    }

    /// Navigate to the parent directory (`false` at `/`).
    pub fn go_up(&mut self) -> Result<bool, FsError> {
        match parent(&self.location.1) {
            Some(p) => self.navigate(&p).map(|()| true),
            None => Ok(false),
        }
    }

    /// History back (manual navigation → [`FollowState::ManualPinned`]).
    pub fn back(&mut self) -> bool {
        match self.history.back(self.location.clone()) {
            Some(to) => {
                self.jump(to);
                true
            }
            None => false,
        }
    }

    /// History forward (manual navigation → [`FollowState::ManualPinned`]).
    pub fn forward(&mut self) -> bool {
        match self.history.forward(self.location.clone()) {
            Some(to) => {
                self.jump(to);
                true
            }
            None => false,
        }
    }

    /// Whether [`back`](Self::back) would move.
    pub fn can_back(&self) -> bool {
        self.history.can_back()
    }

    /// Whether [`forward`](Self::forward) would move.
    pub fn can_forward(&self) -> bool {
        self.history.can_forward()
    }

    /// Incremental fuzzy (subsequence, smart-case) filter on entry names.
    pub fn set_filter(&mut self, q: &str) {
        self.listing.set_filter(q);
    }

    /// Current filter query.
    pub fn filter(&self) -> &str {
        self.listing.query()
    }

    /// Show/hide dot-files (and macOS hidden-flag files). Hidden by default.
    pub fn toggle_hidden(&mut self) {
        self.listing.toggle_hidden();
    }

    /// Whether hidden entries are shown.
    pub fn show_hidden(&self) -> bool {
        self.listing.show_hidden()
    }

    /// Sort by column; directories always stay first.
    pub fn sort_by(&mut self, k: SortKey, descending: bool) {
        self.listing.sort_by(k, descending);
    }

    /// Current `(key, descending)`.
    pub fn sort(&self) -> (SortKey, bool) {
        self.listing.sort()
    }

    /// Breadcrumb segments `(label, path)` of the current location.
    pub fn breadcrumbs(&self) -> Vec<(String, String)> {
        breadcrumbs(&self.location.1)
    }

    /// The `cd` to send to the hot terminal so it joins the explorer's directory.
    ///
    /// Allowed only when the last hot snapshot is terminal-backed (levels 1–2) on the same
    /// connection as the explorer ([`HostError::Unsupported`] otherwise) and its shell is at
    /// an idle prompt ([`HostError::TerminalBusy`] otherwise — never inject into a running
    /// program). The terminal quotes the path for its own shell.
    pub fn cd_hot_term_here(&self) -> Result<(BlockId, BlockCommand), HostError> {
        let block = match (&self.hot.block_id, self.hot.is_terminal_backed()) {
            (Some(b), true) => b.clone(),
            _ => return Err(HostError::Unsupported),
        };
        if self.hot.connection != self.location.0 {
            return Err(HostError::Unsupported);
        }
        if !self.hot.shell_state.accepts_injected_cd() {
            return Err(HostError::TerminalBusy);
        }
        Ok((
            block,
            BlockCommand::CdTo {
                path: self.location.1.clone(),
            },
        ))
    }

    /// Spec for "open split terminal here": a new terminal block on the explorer's
    /// connection, starting in its directory.
    pub fn split_term_here(&self, block_id: BlockId) -> BlockSpec {
        BlockSpec::new(block_id, view_kind::TERM)
            .with_connection(self.location.0.clone())
            .with_cwd(self.location.1.clone())
    }

    /// Git badges (`'M'`, `'A'`, `'?'`) keyed by entry name, from the background overlay.
    /// Empty until the overlay finishes, outside a work tree, or on remote connections.
    pub fn git_status(&self) -> BTreeMap<String, char> {
        if self.location.0.is_local() {
            self.git.badges(&self.location.1)
        } else {
            BTreeMap::new()
        }
    }

    // ---- internals -------------------------------------------------------------------

    /// Move to `loc` (recording history) and load it best-effort.
    fn go(&mut self, loc: Location, record: bool) {
        if record && loc != self.location {
            self.history.visit(self.location.clone());
        }
        self.location = loc;
        let _ = self.reload();
    }

    /// History jump: pins and loads best-effort.
    fn jump(&mut self, to: Location) {
        self.state = FollowState::ManualPinned;
        self.go(to, false);
    }

    pub(crate) fn vfs_for(&mut self, conn: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        if let Some((c, v)) = &self.vfs
            && c == conn
        {
            return Ok(Arc::clone(v));
        }
        let v = self.factory.vfs_for(conn)?;
        self.vfs = Some((conn.clone(), Arc::clone(&v)));
        Ok(v)
    }

    pub(crate) fn reload(&mut self) -> Result<(), FsError> {
        let conn = self.location.0.clone();
        let result = self.vfs_for(&conn).and_then(|v| v.read_dir(&self.location.1));
        match result {
            Ok(entries) => {
                self.loaded(entries);
                Ok(())
            }
            Err(e) => {
                tracing::debug!(location = %self.location.1, error = %e, "files: listing failed");
                self.listing.clear();
                self.git.clear();
                self.last_error = Some(e.clone());
                Err(e)
            }
        }
    }

    fn loaded(&mut self, entries: Vec<DirEntry>) {
        self.listing.set_entries(entries);
        self.last_error = None;
        if self.location.0.is_local() {
            self.git.request(&self.location.1);
        } else {
            self.git.clear();
        }
    }
}
