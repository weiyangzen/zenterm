//! Pure (lock- and thread-free) hot-CWD state machine and the deterministic 5-level resolver.
use crate::context::{ActiveContext, RootRef};
use crate::osc7::has_control_chars;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use zenterm_view_api::{
    BlockId, ConnectionRef, CwdSource, HotCwdSnapshot, ResolutionLevel, ShellState, TermStateUpdate,
};

/// Last known state of one terminal block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermBlockState {
    /// Where the terminal's shell runs.
    pub connection: ConnectionRef,
    /// Absolute cwd on `connection`, once known.
    pub cwd: Option<String>,
    /// Signal that produced `cwd`.
    pub source: CwdSource,
    /// Latest shell state (OSC 16162 / OSC 133).
    pub shell_state: ShellState,
    /// `true` once OSC 7 has been confirmed on the current connection.
    pub has_cur_cwd: bool,
    /// Foreground program badge, if any.
    pub agent_badge: Option<String>,
    /// Branch at `cwd`, if known (see [`HotCwdState::set_git_branch`]).
    pub git_branch: Option<String>,
}

impl TermBlockState {
    fn new(connection: ConnectionRef, source: CwdSource) -> Self {
        Self {
            connection,
            cwd: None,
            source,
            shell_state: ShellState::Unknown,
            has_cur_cwd: false,
            agent_badge: None,
            git_branch: None,
        }
    }

    /// Merge an update. `cwd`/`shell_state` of `None` keep the previous value.
    ///
    /// * A connection change (e.g. `ssh` from a local shell) invalidates the old cwd, branch
    ///   and OSC 7 confirmation, which belonged to the previous connection.
    /// * Once OSC 7 is confirmed, [`CwdSource::ProcFallback`] cwds are ignored so a stale
    ///   process cwd can never override shell integration.
    /// * Unacceptable cwds (see [`is_acceptable_cwd`]) are dropped.
    /// * A cwd change clears `git_branch` (it may no longer be accurate).
    fn apply(&mut self, u: TermStateUpdate) {
        if self.connection != u.connection {
            self.connection = u.connection;
            self.cwd = None;
            self.has_cur_cwd = false;
            self.git_branch = None;
        }
        let stale_fallback = u.source == CwdSource::ProcFallback && self.has_cur_cwd;
        if let Some(cwd) = u.cwd
            && !stale_fallback
            && is_acceptable_cwd(&cwd)
        {
            if self.cwd.as_deref() != Some(cwd.as_str()) {
                self.git_branch = None;
                self.cwd = Some(cwd);
            }
            self.source = u.source;
            if u.source == CwdSource::Osc7 {
                self.has_cur_cwd = true;
            }
        }
        if let Some(shell_state) = u.shell_state {
            self.shell_state = shell_state;
        }
        self.has_cur_cwd |= u.has_cur_cwd;
        self.agent_badge = u.agent_badge;
    }
}

/// Whether a published cwd is acceptable: non-empty, free of control characters, and absolute
/// (POSIX `/…`, or a Windows drive path `C:\…` / `C:/…`).
pub fn is_acceptable_cwd(cwd: &str) -> bool {
    if cwd.is_empty() || has_control_chars(cwd) {
        return false;
    }
    let b = cwd.as_bytes();
    b[0] == b'/'
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/'))
}

/// The fields whose change makes the bus emit a new snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChangeKey {
    /// Terminal backing the location, if any.
    pub block_id: Option<BlockId>,
    /// Connection of the location.
    pub connection: ConnectionRef,
    /// Resolved path.
    pub cwd: String,
    /// Resolution level.
    pub level: ResolutionLevel,
    /// Shell state of the backing terminal.
    pub shell_state: ShellState,
}

impl ChangeKey {
    /// Extract the change key of a snapshot.
    pub fn of(s: &HotCwdSnapshot) -> Self {
        Self {
            block_id: s.block_id.clone(),
            connection: s.connection.clone(),
            cwd: s.cwd.clone(),
            level: s.level,
            shell_state: s.shell_state.clone(),
        }
    }
}

/// The complete hot-CWD state of one window: terminal blocks, MRU order, focus and context.
///
/// Every mutation bumps a monotonic sequence number carried by resolved snapshots.
#[derive(Clone, Debug)]
pub struct HotCwdState {
    home: String,
    blocks: HashMap<BlockId, TermBlockState>,
    /// Terminal blocks, most recently used first.
    mru: Vec<BlockId>,
    focused: Option<BlockId>,
    context: ActiveContext,
    seq: u64,
}

impl HotCwdState {
    /// Empty state resolving to `home`.
    pub fn new(home: impl Into<String>) -> Self {
        Self {
            home: home.into(),
            blocks: HashMap::new(),
            mru: Vec::new(),
            focused: None,
            context: ActiveContext::default(),
            seq: 0,
        }
    }

    /// Current sequence number.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Terminal blocks, most recently used first.
    pub fn mru(&self) -> &[BlockId] {
        &self.mru
    }

    /// The focused block (terminal or not).
    pub fn focused(&self) -> Option<&BlockId> {
        self.focused.as_ref()
    }

    /// The active context.
    pub fn context(&self) -> &ActiveContext {
        &self.context
    }

    /// Raw state of a terminal block.
    pub fn term(&self, block: &BlockId) -> Option<&TermBlockState> {
        self.blocks.get(block)
    }

    /// Apply a terminal's update. The first update turns a block into a terminal: it enters
    /// the MRU at the front if it is focused, otherwise at the back (a background terminal
    /// never becomes hotter than the one the user last used).
    pub fn publish(&mut self, u: TermStateUpdate) {
        self.bump();
        if let Some(state) = self.blocks.get_mut(&u.block_id) {
            state.apply(u);
            return;
        }
        let id = u.block_id.clone();
        let mut state = TermBlockState::new(u.connection.clone(), u.source);
        state.apply(u);
        self.blocks.insert(id.clone(), state);
        if self.focused.as_ref() == Some(&id) {
            self.mru.insert(0, id);
        } else {
            self.mru.push(id);
        }
    }

    /// Replace the active context (workspace/tab switch).
    pub fn set_context(&mut self, ctx: ActiveContext) {
        self.bump();
        self.context = ctx;
    }

    /// Record the focused block. Terminals move to the MRU front; non-terminal blocks are
    /// remembered as focused but never displace the hot terminal.
    pub fn set_focus(&mut self, block: Option<BlockId>) {
        self.bump();
        if let Some(id) = &block
            && let Some(pos) = self.mru.iter().position(|b| b == id)
        {
            let id = self.mru.remove(pos);
            self.mru.insert(0, id);
        }
        self.focused = block;
    }

    /// Forget a block (closed). Clears focus if it was focused.
    pub fn remove_block(&mut self, block: &BlockId) {
        self.bump();
        self.blocks.remove(block);
        self.mru.retain(|b| b != block);
        if self.focused.as_ref() == Some(block) {
            self.focused = None;
        }
    }

    /// Set the git branch of a terminal's current cwd. Returns `false` for unknown blocks.
    pub fn set_git_branch(&mut self, block: &BlockId, branch: Option<String>) -> bool {
        self.bump();
        match self.blocks.get_mut(block) {
            Some(state) => {
                state.git_branch = branch;
                true
            }
            None => false,
        }
    }

    /// Resolve the hot location through the 5-level chain. Pure and immediate.
    pub fn resolve(&self) -> HotCwdSnapshot {
        if let Some(id) = &self.focused
            && let Some(snap) = self.term_snapshot(id, ResolutionLevel::FocusedTerm)
        {
            return snap;
        }
        let tab_terms = &self.context.tab_term_blocks;
        if let Some(snap) = self
            .mru
            .iter()
            .filter(|id| tab_terms.contains(id))
            .find_map(|id| self.term_snapshot(id, ResolutionLevel::MruTerm))
        {
            return snap;
        }
        if let Some(snap) = self.root_snapshot(self.context.tab.as_ref(), ResolutionLevel::TabRoot) {
            return snap;
        }
        if let Some(snap) =
            self.root_snapshot(self.context.workspace.as_ref(), ResolutionLevel::WorkspaceRoot)
        {
            return snap;
        }
        HotCwdSnapshot::home(self.home.clone(), self.seq)
    }

    /// Snapshot of one terminal block, or `None` if it is unknown or has no cwd yet.
    /// Level is [`ResolutionLevel::FocusedTerm`] if it is focused, else [`ResolutionLevel::MruTerm`].
    pub fn block_snapshot(&self, block: &BlockId) -> Option<HotCwdSnapshot> {
        let level = if self.focused.as_ref() == Some(block) {
            ResolutionLevel::FocusedTerm
        } else {
            ResolutionLevel::MruTerm
        };
        self.term_snapshot(block, level)
    }

    fn term_snapshot(&self, id: &BlockId, level: ResolutionLevel) -> Option<HotCwdSnapshot> {
        let state = self.blocks.get(id)?;
        let cwd = state.cwd.as_ref()?;
        Some(HotCwdSnapshot {
            block_id: Some(id.clone()),
            connection: state.connection.clone(),
            cwd: cwd.clone(),
            git_branch: state.git_branch.clone(),
            source: state.source,
            level,
            shell_state: state.shell_state.clone(),
            seq: self.seq,
        })
    }

    fn root_snapshot(&self, root: Option<&RootRef>, level: ResolutionLevel) -> Option<HotCwdSnapshot> {
        let root = root.filter(|r| !r.root.is_empty())?;
        let source = match level {
            ResolutionLevel::TabRoot => CwdSource::TabRoot,
            _ => CwdSource::WorkspaceRoot,
        };
        Some(HotCwdSnapshot {
            block_id: None,
            connection: root.connection.clone(),
            cwd: root.root.clone(),
            git_branch: root.git_branch.clone(),
            source,
            level,
            shell_state: ShellState::Unknown,
            seq: self.seq,
        })
    }

    fn bump(&mut self) {
        self.seq = self.seq.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(s: &str) -> BlockId {
        BlockId::from(s)
    }

    fn upd(b: &str, cwd: Option<&str>, conn: ConnectionRef, source: CwdSource) -> TermStateUpdate {
        TermStateUpdate {
            block_id: id(b),
            connection: conn,
            cwd: cwd.map(str::to_owned),
            source,
            shell_state: Some(ShellState::Ready),
            has_cur_cwd: source == CwdSource::Osc7,
            agent_badge: None,
        }
    }

    fn osc7(b: &str, cwd: &str) -> TermStateUpdate {
        upd(b, Some(cwd), ConnectionRef::Local, CwdSource::Osc7)
    }

    fn root(id: &str, r: &str) -> RootRef {
        RootRef {
            id: id.into(),
            connection: ConnectionRef::Local,
            root: r.into(),
            git_branch: None,
        }
    }

    fn ctx(ws: Option<&str>, tab: Option<&str>, terms: &[&str]) -> ActiveContext {
        ActiveContext {
            workspace: ws.map(|r| root("ws", r)),
            tab: tab.map(|r| root("tab", r)),
            tab_term_blocks: terms.iter().map(|t| id(t)).collect(),
        }
    }

    fn level_cwd(s: &HotCwdState) -> (ResolutionLevel, String) {
        let r = s.resolve();
        (r.level, r.cwd)
    }

    #[test]
    fn level5_home_only_when_nothing_exists() {
        let s = HotCwdState::new("/home/me");
        let r = s.resolve();
        assert_eq!(r, HotCwdSnapshot::home("/home/me", 0));
        assert!(!r.is_terminal_backed());
    }

    #[test]
    fn level4_workspace_root() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(Some("/w"), None, &[]));
        let r = s.resolve();
        assert_eq!(
            (r.level, r.cwd.as_str(), r.source),
            (ResolutionLevel::WorkspaceRoot, "/w", CwdSource::WorkspaceRoot)
        );
        assert_eq!(r.block_id, None);
    }

    #[test]
    fn level3_tab_root_beats_workspace() {
        let mut s = HotCwdState::new("/home/me");
        let mut c = ctx(Some("/w"), Some("/w/wt"), &[]);
        if let Some(t) = c.tab.as_mut() {
            t.git_branch = Some("feat".into());
        }
        s.set_context(c);
        let r = s.resolve();
        assert_eq!(
            (r.level, r.cwd.as_str(), r.source),
            (ResolutionLevel::TabRoot, "/w/wt", CwdSource::TabRoot)
        );
        assert_eq!(r.git_branch.as_deref(), Some("feat"));
    }

    #[test]
    fn empty_roots_are_skipped() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(Some(""), Some(""), &[]));
        assert_eq!(s.resolve().level, ResolutionLevel::Home);
    }

    #[test]
    fn root_connection_propagates() {
        let mut s = HotCwdState::new("/home/me");
        let ssh: ConnectionRef = "ssh://u@h".parse().unwrap();
        s.set_context(ActiveContext {
            workspace: Some(RootRef {
                id: "ws".into(),
                connection: ssh.clone(),
                root: "/srv".into(),
                git_branch: None,
            }),
            ..Default::default()
        });
        assert_eq!(s.resolve().connection, ssh);
    }

    #[test]
    fn level2_mru_term_in_tab() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(Some("/w"), Some("/w/t"), &["t1"]));
        s.publish(osc7("t1", "/w/a"));
        let r = s.resolve();
        assert_eq!((r.level, r.cwd.as_str()), (ResolutionLevel::MruTerm, "/w/a"));
        assert_eq!(r.block_id, Some(id("t1")));
        assert!(r.is_terminal_backed());
    }

    #[test]
    fn level2_ignores_terms_outside_active_tab() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(osc7("other", "/x"));
        s.set_context(ctx(None, Some("/w/t"), &["t1"]));
        assert_eq!(level_cwd(&s), (ResolutionLevel::TabRoot, "/w/t".into()));
    }

    #[test]
    fn level1_focused_term() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, None, &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.publish(osc7("t2", "/b"));
        s.set_focus(Some(id("t2")));
        assert_eq!(level_cwd(&s), (ResolutionLevel::FocusedTerm, "/b".into()));
        s.set_focus(Some(id("t1")));
        assert_eq!(level_cwd(&s), (ResolutionLevel::FocusedTerm, "/a".into()));
    }

    #[test]
    fn focused_term_without_cwd_falls_to_mru() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, None, &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.set_focus(Some(id("t1")));
        s.publish(upd("t2", None, ConnectionRef::Local, CwdSource::Osc16162));
        s.set_focus(Some(id("t2")));
        let r = s.resolve();
        assert_eq!((r.level, r.cwd.as_str()), (ResolutionLevel::MruTerm, "/a"));
        assert_eq!(r.block_id, Some(id("t1")));
    }

    #[test]
    fn zero_focus_steal_by_non_terminal() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, Some("/t"), &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.publish(osc7("t2", "/b"));
        s.set_focus(Some(id("t2")));
        s.set_focus(Some(id("t1")));
        s.set_focus(Some(id("files-1")));
        let r = s.resolve();
        assert_eq!((r.level, r.cwd.as_str()), (ResolutionLevel::MruTerm, "/a"));
        assert_eq!(s.mru(), &[id("t1"), id("t2")]);
        s.set_focus(None);
        assert_eq!(level_cwd(&s), (ResolutionLevel::MruTerm, "/a".into()));
    }

    #[test]
    fn background_terminal_does_not_jump_mru() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, None, &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.set_focus(Some(id("t1")));
        s.set_focus(Some(id("files")));
        s.publish(osc7("t2", "/b"));
        assert_eq!(level_cwd(&s), (ResolutionLevel::MruTerm, "/a".into()));
    }

    #[test]
    fn focus_before_first_publish_enters_mru_front() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, None, &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.set_focus(Some(id("t2")));
        s.publish(osc7("t2", "/b"));
        assert_eq!(s.mru(), &[id("t2"), id("t1")]);
        assert_eq!(level_cwd(&s), (ResolutionLevel::FocusedTerm, "/b".into()));
    }

    #[test]
    fn remove_block_falls_back_through_levels() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(Some("/w"), Some("/w/t"), &["t1", "t2"]));
        s.publish(osc7("t1", "/a"));
        s.publish(osc7("t2", "/b"));
        s.set_focus(Some(id("t1")));
        s.set_focus(Some(id("t2")));
        s.remove_block(&id("t2"));
        assert_eq!(s.focused(), None, "removed focused block clears focus");
        assert_eq!(level_cwd(&s), (ResolutionLevel::MruTerm, "/a".into()));
        s.remove_block(&id("t1"));
        assert_eq!(level_cwd(&s), (ResolutionLevel::TabRoot, "/w/t".into()));
        s.set_context(ctx(Some("/w"), None, &[]));
        assert_eq!(level_cwd(&s), (ResolutionLevel::WorkspaceRoot, "/w".into()));
        s.set_context(ActiveContext::default());
        assert_eq!(level_cwd(&s), (ResolutionLevel::Home, "/home/me".into()));
    }

    #[test]
    fn none_fields_keep_previous_values() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(osc7("t", "/a"));
        let mut u = upd("t", None, ConnectionRef::Local, CwdSource::Osc16162);
        u.shell_state = Some(ShellState::Running {
            command: Some("vim".into()),
        });
        s.publish(u);
        let mut u = upd("t", None, ConnectionRef::Local, CwdSource::Osc16162);
        u.shell_state = None;
        s.publish(u);
        let t = s.term(&id("t")).unwrap();
        assert_eq!(t.cwd.as_deref(), Some("/a"));
        assert_eq!(t.source, CwdSource::Osc7);
        assert_eq!(
            t.shell_state,
            ShellState::Running {
                command: Some("vim".into())
            }
        );
    }

    #[test]
    fn connection_change_invalidates_cwd() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(osc7("t", "/local"));
        s.set_git_branch(&id("t"), Some("main".into()));
        let ssh: ConnectionRef = "ssh://u@h".parse().unwrap();
        let mut u = upd("t", None, ssh.clone(), CwdSource::Osc16162);
        u.has_cur_cwd = false;
        s.publish(u);
        let t = s.term(&id("t")).unwrap();
        assert_eq!((t.connection.clone(), t.cwd.clone()), (ssh, None));
        assert!(!t.has_cur_cwd);
        assert_eq!(t.git_branch, None);
    }

    #[test]
    fn proc_fallback_ignored_once_osc7_confirmed() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(upd(
            "t",
            Some("/proc-a"),
            ConnectionRef::Local,
            CwdSource::ProcFallback,
        ));
        assert_eq!(s.term(&id("t")).unwrap().cwd.as_deref(), Some("/proc-a"));
        s.publish(osc7("t", "/osc"));
        s.publish(upd(
            "t",
            Some("/stale"),
            ConnectionRef::Local,
            CwdSource::ProcFallback,
        ));
        let t = s.term(&id("t")).unwrap();
        assert_eq!((t.cwd.as_deref(), t.source), (Some("/osc"), CwdSource::Osc7));
        s.publish(upd("t", Some("/pushed"), ConnectionRef::Local, CwdSource::ZtPush));
        assert_eq!(s.term(&id("t")).unwrap().cwd.as_deref(), Some("/pushed"));
    }

    #[test]
    fn unacceptable_cwds_are_dropped() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(osc7("t", "/ok"));
        for bad in ["", "relative/dir", "/a\u{1b}[2J", "~/x"] {
            s.publish(osc7("t", bad));
            assert_eq!(s.term(&id("t")).unwrap().cwd.as_deref(), Some("/ok"), "{bad:?}");
        }
        assert!(is_acceptable_cwd("C:\\Users\\me"));
        assert!(is_acceptable_cwd("d:/src"));
        assert!(!is_acceptable_cwd("C:"));
    }

    #[test]
    fn git_branch_and_cwd_change() {
        let mut s = HotCwdState::new("/home/me");
        s.set_context(ctx(None, None, &["t"]));
        s.publish(osc7("t", "/repo"));
        assert!(s.set_git_branch(&id("t"), Some("main".into())));
        assert!(!s.set_git_branch(&id("nope"), Some("x".into())));
        assert_eq!(s.resolve().git_branch.as_deref(), Some("main"));
        s.publish(osc7("t", "/repo"));
        assert_eq!(
            s.resolve().git_branch.as_deref(),
            Some("main"),
            "same cwd keeps branch"
        );
        s.publish(osc7("t", "/elsewhere"));
        assert_eq!(s.resolve().git_branch, None, "cwd change clears branch");
    }

    #[test]
    fn agent_badge_and_shell_state_carried() {
        let mut s = HotCwdState::new("/home/me");
        let mut u = osc7("t", "/a");
        u.agent_badge = Some("claude".into());
        u.shell_state = Some(ShellState::Exited { code: 1 });
        s.publish(u);
        s.set_focus(Some(id("t")));
        let t = s.term(&id("t")).unwrap();
        assert_eq!(t.agent_badge.as_deref(), Some("claude"));
        assert_eq!(s.resolve().shell_state, ShellState::Exited { code: 1 });
    }

    #[test]
    fn block_snapshot_levels() {
        let mut s = HotCwdState::new("/home/me");
        s.publish(osc7("t1", "/a"));
        s.publish(upd("t2", None, ConnectionRef::Local, CwdSource::Osc16162));
        assert_eq!(
            s.block_snapshot(&id("t1")).unwrap().level,
            ResolutionLevel::MruTerm
        );
        s.set_focus(Some(id("t1")));
        assert_eq!(
            s.block_snapshot(&id("t1")).unwrap().level,
            ResolutionLevel::FocusedTerm
        );
        assert_eq!(s.block_snapshot(&id("t2")), None, "no cwd yet");
        assert_eq!(s.block_snapshot(&id("missing")), None);
    }

    #[test]
    fn seq_is_monotonic() {
        let mut s = HotCwdState::new("/home/me");
        let mut last = s.resolve().seq;
        type Op = fn(&mut HotCwdState);
        let ops: [Op; 4] = [
            |s| s.publish(osc7("t", "/a")),
            |s| s.set_focus(Some(id("t"))),
            |s| s.set_context(ActiveContext::default()),
            |s| s.remove_block(&id("t")),
        ];
        for op in ops {
            op(&mut s);
            let now = s.resolve().seq;
            assert!(now > last);
            last = now;
        }
    }

    #[test]
    fn change_key_ignores_seq_and_branch() {
        let a = HotCwdSnapshot::home("/h", 1);
        let mut b = HotCwdSnapshot::home("/h", 2);
        b.git_branch = Some("x".into());
        assert_eq!(ChangeKey::of(&a), ChangeKey::of(&b));
        b.cwd = "/other".into();
        assert_ne!(ChangeKey::of(&a), ChangeKey::of(&b));
    }
}
