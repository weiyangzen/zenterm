//! The app's handle on the shell window, bound once it is open: host requests go through
//! the shell's own host handle, and mounted blocks are reached by id through its
//! [`MountedBlocks`] (for `zt` routing, theme / label wiring and probes).

use gpui::{App, Entity, WeakEntity, Window, WindowHandle};
use std::{cell::RefCell, rc::Rc};
use zenterm_view_api::host::{HostRequest, ShellHostApi};
use zenterm_view_api::{BlockId, BlockSpec, HostError};
use zenterm_window_shell::{MountedBlocks, WindowShell};

/// The bound shell: host handle, mounted blocks and the shell entity.
#[derive(Clone)]
struct Bound {
    host: Rc<dyn ShellHostApi>,
    blocks: MountedBlocks,
    shell: WeakEntity<WindowShell>,
}

/// Late-bound access to the shell (factories are built before the window opens).
#[derive(Default)]
pub struct Hub(RefCell<Option<Bound>>);

impl Hub {
    /// Bind to the opened shell window.
    pub fn bind(&self, handle: WindowHandle<WindowShell>, cx: &mut App) -> anyhow::Result<()> {
        let shell = handle.entity(cx)?;
        let bound = shell.read_with(cx, |s, _| Bound {
            host: s.host(),
            blocks: s.blocks(),
            shell: shell.downgrade(),
        });
        self.0.replace(Some(bound));
        Ok(())
    }

    fn bound(&self) -> Option<Bound> {
        self.0.borrow().clone()
    }

    /// Perform a host request (fails until bound).
    pub fn request(&self, req: HostRequest, window: &mut Window, cx: &mut App) -> Result<(), HostError> {
        let b = self.bound().ok_or_else(|| HostError::Other("shell not ready".into()))?;
        b.host.request(req, window, cx)
    }

    /// The shell entity.
    pub fn shell(&self) -> Option<WeakEntity<WindowShell>> {
        Some(self.bound()?.shell)
    }

    /// The typed entity mounted for `block`, if it is a `T`.
    pub fn entity<T: 'static>(&self, block: &BlockId) -> Option<Entity<T>> {
        self.bound()?.blocks.view(block)?.view().downcast::<T>().ok()
    }

    /// Every mounted block whose view is a `T` (in no particular order).
    pub fn all<T: 'static>(&self) -> Vec<(BlockId, Entity<T>)> {
        let all = self.bound().map(|b| b.blocks.all()).unwrap_or_default();
        all.into_iter().filter_map(|(id, v)| Some((id, v.view().downcast::<T>().ok()?))).collect()
    }

    /// Whether `block` is mounted OR persisted (hibernated) in the store (`MST-018`).
    pub fn contains(&self, block: &BlockId) -> bool {
        self.bound().is_some_and(|b| b.blocks.exists(block))
    }

    /// The persisted spec of `block` (never reads the block's own entity; falls back to
    /// SQLite when the block's tab is hibernated, `MST-018`).
    pub fn spec(&self, block: &BlockId, cx: &App) -> Option<BlockSpec> {
        let shell = self.shell()?.upgrade()?;
        let core = shell.read(cx).core();
        if let Some(spec) = core.spec(block) {
            return Some(spec.clone());
        }
        let row = core.model().store().get_block(block).ok().flatten()?;
        Some(BlockSpec {
            block_id: row.id,
            view: row.view,
            connection: row.connection,
            cwd: row.cwd,
            meta: row.meta,
            env: Vec::new(),
        })
    }

    /// The header title the shell shows for `block` (shell / foreground process for a
    /// terminal) — labels "Following <terminal>" in files panes.
    pub fn title(&self, block: &BlockId, cx: &App) -> Option<String> {
        Some(self.bound()?.blocks.header(block, cx)?.title)
    }
}
