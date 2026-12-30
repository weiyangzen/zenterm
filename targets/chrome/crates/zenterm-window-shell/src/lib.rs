//! `zenterm-window-shell` — the zenterm desktop window.
//!
//! * **Window**: transparent titlebar with the traffic lights centred on the 34 px Layer-1
//!   rail, `WindowBackgroundAppearance::Blurred` vibrancy behind Layer 1 (opaque for golden
//!   renders), OS menus, Retina / fullscreen aware, Reduce Motion respected.
//! * **Chrome**: the [`TwoLayerTabBar`](zenterm_two_layer_tabbar::TwoLayerTabBar) driven by
//!   the [`WorkspaceModel`](zenterm_workspace_model::WorkspaceModel).
//! * **Canvas**: one [`zenterm_layout::LayoutState`] per Layer-2 tab, laid out with
//!   `compute_rects`, mounting arbitrary [`BlockView`](zenterm_view_api::BlockView)s from
//!   the [`BlockViewRegistry`] (unknown kinds become placeholder panes); 24 px pane headers
//!   (inactive at the tokens' 60 %), the 1.5 px focus ring, drag-to-split / swap with an
//!   eased drop overlay, `Cmd+M` zoom and the ephemeral overlay.
//! * **Widget rail**: slim, collapsible, term-first launcher (terminal, files, sysinfo,
//!   processes, settings) creating blocks by view kind.
//! * **Host**: [`ShellHostApi`](zenterm_view_api::ShellHostApi) wiring focus →
//!   `HotCwdBus::set_focus`, active workspace / tab → `set_context`, terminal state →
//!   `publish`; layouts and block specs persist per tab through `zenterm-store`.
//!
//! Keyboard: every chord goes through the tabbar's `route_keystroke` grammar; plain
//! `Ctrl+*` (and anything unbound) always reaches the focused block.
#![forbid(unsafe_code)]

pub mod env;
pub mod geometry;
mod host;
pub mod keys;
pub mod motion;
pub mod mount;
pub mod palette;
pub mod resize;
pub mod state;
pub mod ui_state;
mod view;
mod window;

pub use crate::env::resolve_block_env;
pub use crate::host::MountedBlocks;
pub use crate::palette::{AuthModalState, PaletteAction, PaletteItem, PaletteState};
pub use crate::state::{CallGridOutcome, CloseBlock, GridDirectoryEntry, ShellCore, TabPanes};
pub use view::{WindowShell, mode_of_appearance};
pub use window::{
    BalancePanes, CallForGrid, ClosePane, CommandPalette, EditCopy, EditFind, EditPaste, EditSelectAll,
    Hide, HideOthers, Minimize, NewTermTab, NewWorktreeTab, OpenFolder, OpenHosts, OpenSettings,
    OptimizeLayout, Quit, ShowAll, SplitDown, SplitRight, ThemeDark, ThemeLight, ThemeSystem,
    ToggleBroadcast, ToggleFullScreen, ToggleRail, ToggleTheme, ToggleZoom, ZoomWindow, launch_specs,
    open_main_window,
};

use std::path::PathBuf;
use std::sync::Arc;
use zenterm_config::Config;
use zenterm_cwd::HotCwdBus;
use zenterm_secrets::SecretStore;
use zenterm_store::Store;
use zenterm_view_api::DesignTokens;
use zenterm_view_api::host::BlockViewRegistry;

/// Window presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowStyle {
    /// Fixed window title; `None` follows the active workspace.
    pub title: Option<String>,
    /// Initial logical size (centred on the main display).
    pub size: (f32, f32),
    /// Opaque background instead of the frosted vibrancy (golden renders).
    pub opaque: bool,
    /// Ignore the pointer for presentation: no hover highlights, hover-revealed buttons or
    /// tooltips anywhere in the window, so a frame never depends on where the mouse happens
    /// to be (golden renders). Clicks and drags still work.
    pub ignore_hover: bool,
}

impl Default for WindowStyle {
    fn default() -> Self {
        Self {
            title: None,
            size: (1280.0, 800.0),
            opaque: false,
            ignore_hover: false,
        }
    }
}

/// Everything the shell needs from the app.
pub struct ShellDeps {
    /// The shared store (workspaces, tabs, layouts, blocks).
    pub store: Arc<Store>,
    /// The hot-CWD bus.
    pub cwd_bus: Arc<HotCwdBus>,
    /// Block view factories by kind.
    pub registry: BlockViewRegistry,
    /// Theme tokens (Reduce Motion is resolved on top from `config` and the OS).
    pub tokens: DesignTokens,
    /// User configuration (widgets, reduce-motion override, …).
    pub config: Config,
    /// Folder opened when the store has no workspace yet.
    pub launch_dir: Option<PathBuf>,
    /// `$HOME`, for `~` contraction in chips.
    pub home: Option<String>,
    /// Window presentation.
    pub style: WindowStyle,
    /// Follow the OS appearance (dark / light) unless
    /// [`WindowShell::set_theme_override`] pins a mode. Off: `tokens` stay as given.
    pub follow_appearance: bool,
    /// Secret store for `{ secret = true }` env entries. Together with [`Self::config_dir`]
    /// it enables layered env: every newly mounted local terminal gets `spec.env` from
    /// [`resolve_block_env`] against the real process environment.
    pub env_secrets: Option<Arc<dyn SecretStore>>,
    /// Folder holding `settings.toml` (the GLOBAL env layer, read fresh per mount).
    pub config_dir: Option<PathBuf>,
    /// Called (on a background thread) after a TAB (Layer-1 workspace) or PAGE (Layer-2 tab)
    /// was closed, so the app can garbage-collect that layer's env secrets through the
    /// daemon's env RPC. `None`: nothing to do.
    pub on_layer_closed: Option<Arc<dyn Fn() + Send + Sync>>,
    /// `ui-state.json` (rail collapsed, window bounds): read at open, written at every change
    /// so a crash keeps them ([`ui_state`]). `None`: nothing is remembered.
    pub state_file: Option<PathBuf>,
    /// Shared Termius-replacement Vault store for `⇧⌘K` Quick Connect, `ConnectHost`,
    /// and Workspace Templates (`V15` §2.4 & §3.3). `None` in minimal headless tests.
    pub vault: Option<Arc<zenterm_vault::VaultStore>>,
}

impl ShellDeps {
    /// Deps with tokens for `config.settings.theme` and the default window style.
    pub fn new(
        store: Arc<Store>,
        cwd_bus: Arc<HotCwdBus>,
        registry: BlockViewRegistry,
        config: Config,
    ) -> Self {
        Self {
            store,
            cwd_bus,
            registry,
            tokens: DesignTokens::for_mode(config.settings.theme),
            config,
            launch_dir: None,
            home: None,
            style: WindowStyle::default(),
            follow_appearance: false,
            env_secrets: None,
            config_dir: None,
            on_layer_closed: None,
            state_file: None,
            vault: None,
        }
    }
}

impl std::fmt::Debug for ShellDeps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShellDeps")
            .field("registry", &self.registry)
            .field("mode", &self.tokens.mode)
            .field("launch_dir", &self.launch_dir)
            .field("style", &self.style)
            .field("config_dir", &self.config_dir)
            .field("state_file", &self.state_file)
            .field("env_secrets", &self.env_secrets.is_some())
            .finish_non_exhaustive()
    }
}
