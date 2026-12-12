//! Start-up overlap for the first terminals: the shells of the blocks the window will mount
//! first are spawned on a helper thread while GPUI and the window initialise, and the term
//! factory adopts them instead of forking on the UI thread (from a by-then much larger
//! process) in the middle of the first layout.

use parking_lot::Mutex;
use std::{path::PathBuf, sync::Arc, thread::JoinHandle};
use zenterm_srv::Server;
use zenterm_term_view::{BackendFactory, GridSize, PtyBackend};
use zenterm_view_api::{BlockSpec, view_kind};

/// Size the early shells start at (the pane resizes them on adoption).
const EARLY_SIZE: GridSize = GridSize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 };

type Spawned = Vec<(BlockSpec, Box<dyn PtyBackend>)>;

/// Shells spawned ahead of the window, until the factory adopts (or discards) them.
#[derive(Default)]
struct Early {
    pending: Option<JoinHandle<Spawned>>,
    ready: Spawned,
}

impl Early {
    /// The early shell for exactly `spec`, if one was spawned (waits for the spawner).
    fn take(&mut self, spec: &BlockSpec) -> Option<Box<dyn PtyBackend>> {
        if let Some(h) = self.pending.take() {
            self.ready = h.join().unwrap_or_default();
        }
        let i = self.ready.iter().position(|(s, _)| s.block_id == spec.block_id)?;
        let (early, backend) = self.ready.swap_remove(i);
        if early == *spec {
            return Some(backend);
        }
        let mut stale = backend;
        stale.kill();
        None
    }
}

/// `backend`, adopting the shells [`start`] spawned early for the blocks they were spawned
/// for; every other spec (and any mismatch) spawns through `backend` as usual.
pub fn adopting(backend: BackendFactory) -> (BackendFactory, impl FnOnce(&Server, Option<PathBuf>) + Send) {
    let early = Arc::new(Mutex::new(Early::default()));
    let slot = early.clone();
    let inner = backend.clone();
    let factory: BackendFactory = Arc::new(move |spec: &BlockSpec, size: GridSize| {
        let adopted = early.lock().take(spec);
        match adopted {
            Some(b) => {
                if let Err(e) = b.resize(size) {
                    tracing::debug!(error = %e, "early shell resize failed");
                }
                Ok(b)
            }
            None => inner(spec, size),
        }
    });
    let start = move |server: &Server, launch_dir: Option<PathBuf>| {
        slot.lock().pending = start(server, launch_dir, backend);
    };
    (factory, start)
}

/// Resolve the launch's first blocks (creating the first-run workspace, as the window
/// would) and spawn their local shells on a helper thread.
fn start(
    server: &Server, launch_dir: Option<PathBuf>, backend: BackendFactory,
) -> Option<JoinHandle<Spawned>> {
    let specs =
        zenterm_window_shell::launch_specs(server.store.clone(), server.cwd.clone(), launch_dir.as_deref())
            .inspect_err(|e| tracing::debug!(error = %e, "no early shells"))
            .ok()?;
    let cap = zenterm_config::ScaleSettings::default().max_visible_tiles.min(16);
    let specs: Vec<BlockSpec> = specs
        .into_iter()
        .filter(|s| s.view == view_kind::TERM && s.connection.is_local() && s.cwd.is_some())
        .take(cap)
        .collect();
    if specs.is_empty() {
        return None;
    }
    let spawner = std::thread::Builder::new().name("zt-early-shell".into()).spawn(move || {
        specs
            .into_iter()
            .filter_map(|spec| match backend(&spec, EARLY_SIZE) {
                Ok(b) => Some((spec, b)),
                Err(e) => {
                    tracing::debug!(error = %e, "early shell spawn failed; the pane spawns its own");
                    None
                }
            })
            .collect()
    });
    spawner.inspect_err(|e| tracing::debug!(error = %e, "early shell thread")).ok()
}
