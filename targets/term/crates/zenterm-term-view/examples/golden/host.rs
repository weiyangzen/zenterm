//! A fake window shell: fixed tokens (Reduce Motion on), a fixed hot-CWD snapshot, and logs
//! of published terminal state and requests.
use std::cell::RefCell;

use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockId, ConnectionRef, CwdSource, DesignTokens, HostError, HotCwdSnapshot, ResolutionLevel, ShellState,
    TermStateUpdate, ThemeMode,
};

pub struct StubHost {
    tokens: DesignTokens,
    cwd: String,
    pub published: RefCell<Vec<TermStateUpdate>>,
    pub requests: RefCell<Vec<HostRequest>>,
}

impl StubHost {
    pub fn new(mode: ThemeMode, cwd: &str) -> Self {
        let mut tokens = DesignTokens::for_mode(mode);
        tokens.motion.reduce_motion = true;
        Self {
            tokens,
            cwd: cwd.into(),
            published: RefCell::default(),
            requests: RefCell::default(),
        }
    }
}

impl ShellHostApi for StubHost {
    fn tokens(&self, _: &gpui::App) -> DesignTokens {
        self.tokens.clone()
    }
    fn hot_cwd(&self, _: &gpui::App) -> HotCwdSnapshot {
        HotCwdSnapshot {
            block_id: Some(BlockId::new("blk-term-golden")),
            connection: ConnectionRef::Local,
            cwd: self.cwd.clone(),
            git_branch: Some("main".into()),
            source: CwdSource::Osc7,
            level: ResolutionLevel::FocusedTerm,
            shell_state: ShellState::Ready,
            seq: 1,
        }
    }
    fn publish_term_state(&self, update: TermStateUpdate, _: &mut gpui::App) {
        self.published.borrow_mut().push(update);
    }
    fn request(&self, req: HostRequest, _: &mut gpui::Window, _: &mut gpui::App) -> Result<(), HostError> {
        self.requests.borrow_mut().push(req);
        Ok(())
    }
}
