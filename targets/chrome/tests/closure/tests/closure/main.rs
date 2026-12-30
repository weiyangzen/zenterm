//! Chrome leaf closure suite (CHR-004).
//!
//! ```text
//! cargo test --manifest-path targets/chrome/tests/closure/Cargo.toml -- --test-threads=1
//! ```
//!
//! Everything runs against the public APIs of the three chrome crates: the headless
//! workspace model (real temp git repos, argv-only git), the shortcut grammar, the window
//! shell's headless state on top of `zenterm-layout`, and block mounting with mock
//! `BlockViewFactory` stubs (headless plan + a GPUI test window).
#![forbid(unsafe_code)]

mod agentic_layout;
mod bento;
mod layer1;
mod layer2;
mod layout;
mod mounting;
mod reorder;
mod security;
mod settings_env;
mod settings_paste;
mod shortcuts;
mod theme_state;
mod v141_security_switch;
mod v170_scale;
mod v171_rename_resize;
mod v180_agent_dashboard;
mod v180_click_drag;
mod v180_preset_bento;
mod v181_durability_regressions;
mod v182_rail_close_and_mode_hide;
mod v183_page_left_align;
mod v184_grid_pin_min_call;

use zenterm_core::{ConnectionRef, WorkspaceId};
use zenterm_workspace_model::{ModelError, OpenOutcome, WorkspaceModel};

/// Open `path` locally and expect a brand-new workspace.
pub(crate) fn open_new(m: &mut WorkspaceModel, path: &std::path::Path) -> WorkspaceId {
    match m.open_folder(path, ConnectionRef::Local).expect("open folder") {
        OpenOutcome::Opened(id) => id,
        other => panic!("expected a new workspace for {}, got {other:?}", path.display()),
    }
}

/// Workspace ids in strip order.
pub(crate) fn strip(m: &WorkspaceModel) -> Vec<WorkspaceId> {
    m.workspaces().into_iter().map(|w| w.id).collect()
}

/// The typed model error behind an `anyhow` error.
pub(crate) fn model_err(e: &anyhow::Error) -> &ModelError {
    e.downcast_ref::<ModelError>()
        .unwrap_or_else(|| panic!("not a ModelError: {e:#}"))
}
