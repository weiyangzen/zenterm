//! A fake window shell: fixed tokens (Reduce Motion on), a fixed hot-CWD snapshot, and a
//! request log instead of real terminals.
use std::cell::RefCell;
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot, ResolutionLevel, ShellState,
    TermStateUpdate, ThemeMode,
};

pub struct StubHost {
    tokens: DesignTokens,
    snapshot: RefCell<HotCwdSnapshot>,
    pub requests: RefCell<Vec<HostRequest>>,
}

impl StubHost {
    pub fn new(mode: ThemeMode, cwd: &str, shell_state: ShellState) -> Self {
        let mut tokens = DesignTokens::for_mode(mode);
        tokens.motion.reduce_motion = true;
        Self {
            tokens,
            snapshot: RefCell::new(HotCwdSnapshot {
                block_id: Some(BlockId::new("term-1")),
                connection: ConnectionRef::Local,
                cwd: cwd.into(),
                git_branch: Some("main".into()),
                source: CwdSource::Osc7,
                level: ResolutionLevel::FocusedTerm,
                shell_state,
                seq: 1,
            }),
            requests: RefCell::new(Vec::new()),
        }
    }
}

impl ShellHostApi for StubHost {
    fn tokens(&self, _: &gpui::App) -> DesignTokens {
        self.tokens.clone()
    }
    fn hot_cwd(&self, _: &gpui::App) -> HotCwdSnapshot {
        self.snapshot.borrow().clone()
    }
    fn publish_term_state(&self, update: TermStateUpdate, _: &mut gpui::App) {
        let mut s = self.snapshot.borrow_mut();
        if let Some(cwd) = update.cwd {
            s.cwd = cwd;
        }
        if let Some(st) = update.shell_state {
            s.shell_state = st;
        }
        s.seq += 1;
    }
    fn request(&self, req: HostRequest, _: &mut gpui::Window, _: &mut gpui::App) -> Result<(), HostError> {
        self.requests.borrow_mut().push(req);
        Ok(())
    }
}
