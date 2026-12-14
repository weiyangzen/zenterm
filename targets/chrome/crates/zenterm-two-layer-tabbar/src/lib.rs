//! `zenterm-two-layer-tabbar` — zenterm's signature chrome: a Chrome-grade two-layer top
//! bar rendering zenpi's workspace / worktree model (canon `zenpi_two_layer_tabs.md`)
//! with the visual tokens of `zenterm_visual_craft_tokens.md`.
//!
//! * **Layer 1** (`geometry.l1_height` = 34 px): workspace cards behind the macOS traffic
//!   lights — OKLCH accent dot, `tabular-nums` `!N` badge, SSH tag, hover-revealed `[×]`,
//!   connected active-card silhouette (6 px top radius + 6 px flare), overflow scroll with
//!   24 px edge fades, `[+]` picker, double-click inline rename, 120 ms eased drag-reorder
//!   (instant under Reduce Motion).
//! * **Layer 2** (`geometry.l2_height` = 30 px): tabs of the active workspace under an
//!   accent-tinted `└` connector — kind icon, running / error dot, `⎇ branch` pill (dirty
//!   dot), live CWD chip, `[+]` terminal tab and `[▾ +wt]` worktree actions.
//! * **Headless core**: [`route_keystroke`] / [`bindings`] (non-colliding `Cmd+Opt+*` vs
//!   `Cmd+*` grammar; every plain `Ctrl+*` reaches the PTY), [`layout_tabs`] geometry,
//!   label rules, and [`route_to_events`] / [`apply_event`] glue to the
//!   [`WorkspaceModel`](zenterm_workspace_model::WorkspaceModel).
//!
//! The GPUI [`TwoLayerTabBar`] entity renders a [`TabBarSnapshot`] and emits
//! [`TabBarEvent`]s; it never mutates the model itself.
#![forbid(unsafe_code)]

pub mod events;
pub mod geometry;
pub mod keys;
pub mod labels;
pub mod metrics;
pub mod palette;
pub mod snapshot;
mod view;

pub use events::{Applied, TabBarEvent, TabHit, apply_event, route_to_events};
pub use geometry::{TabGeom, layout_tabs};
pub use keys::{
    ChromeRoute, KeyChord, L1Action, L2Action, PaneAction, bindings, chord_for, route_keystroke,
    route_non_macos_chord, route_platform_chrome,
};
pub use labels::{RenameError, label};
pub use metrics::ChromeMetrics;
pub use snapshot::{L1Card, L2Item, L2Kind, LiveState, TabBarSnapshot, TabStatus};
pub use view::{TwoLayerTabBar, WIN_TOP_RESIZE_INSET_PX, win_top_resize_inset};

/// Normalize a GPUI keystroke into a [`KeyChord`] for [`route_keystroke`].
pub fn chord_from_keystroke(k: &gpui::Keystroke) -> KeyChord {
    KeyChord::new(
        k.modifiers.platform,
        k.modifiers.alt,
        k.modifiers.control,
        k.modifiers.shift,
        &k.key,
    )
}
