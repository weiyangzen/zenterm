//! Opening the main window: window options (transparent titlebar, canon traffic-light
//! position, vibrancy), OS menus and the app-level actions.

use crate::motion::{os_reduce_motion, resolve_reduce_motion, with_reduce_motion};
use crate::state::ShellCore;
use crate::ui_state::{SavedBounds, UiState, display_bounds};
use crate::view::WindowShell;
use crate::{ShellDeps, WindowStyle};
use anyhow::Context as _;
use gpui::{
    App, AppContext, Bounds, Global, KeyBinding, Point, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations, WindowHandle, WindowKind, WindowOptions, actions, point, px, size,
};
#[cfg(target_os = "macos")]
use gpui::{Menu, MenuItem, OsAction, SystemMenuType};
use std::path::Path;
use std::sync::Arc;
use zenterm_config::ScaleSettings;
use zenterm_cwd::HotCwdBus;
use zenterm_store::Store;
use zenterm_view_api::{BlockSpec, ConnectionRef, DesignTokens, view_kind};
use zenterm_workspace_model::{ModelLimits, WorkspaceModel};

actions!(
    zenterm_shell,
    [
        /// Quit the app.
        Quit,
        /// Hide the app.
        Hide,
        /// Hide other apps.
        HideOthers,
        /// Show all apps.
        ShowAll,
        /// Open a folder as a new Layer-1 workspace.
        OpenFolder,
        /// New terminal tab in the active workspace.
        NewTermTab,
        /// New `git worktree` tab in the active workspace.
        NewWorktreeTab,
        /// Split the focused pane to the right.
        SplitRight,
        /// Split the focused pane downwards.
        SplitDown,
        /// Close the focused pane (then the tab).
        ClosePane,
        /// Magnify / restore the focused pane.
        ToggleZoom,
        /// Collapse / expand the widget rail.
        ToggleRail,
        /// Enter / leave fullscreen.
        ToggleFullScreen,
        /// Minimize the window.
        Minimize,
        /// Zoom (maximize) the window.
        ZoomWindow,
        /// Edit ▸ Copy: forwarded to the focused block as `Cmd+C`.
        EditCopy,
        /// Edit ▸ Paste: forwarded to the focused block as `Cmd+V`.
        EditPaste,
        /// Edit ▸ Select All: forwarded to the focused block as `Cmd+A`.
        EditSelectAll,
        /// Edit ▸ Find: forwarded to the focused block as `Cmd+F`.
        EditFind,
        /// Open the Settings page (`Cmd+,`; `Ctrl+,` off macOS).
        OpenSettings,
        /// View ▸ Balance Panes: equal panes in every row / column (`Shift+Cmd+E`).
        BalancePanes,
        /// View ▸ Optimize Grid Layout (Pinned First) (`CHR-026`).
        OptimizeLayout,
        /// View ▸ Call for Grid (#N)… (`CHR-026`).
        CallForGrid,
        /// View ▸ Theme ▸ System: follow the OS appearance.
        ThemeSystem,
        /// View ▸ Theme ▸ Light.
        ThemeLight,
        /// View ▸ Theme ▸ Dark.
        ThemeDark,
        /// Rail theme button: pin the other theme.
        ToggleTheme,
        /// Shell ▸ Quick Connect / Command Palette… (`⇧⌘K`, V15 §2.4).
        CommandPalette,
        /// Shell ▸ Hosts Vault (`V15` §2.4).
        OpenHosts,
        /// Shell ▸ Broadcast Input to All Panes (`V15` §3.3).
        ToggleBroadcast,
    ]
);

/// Canon §2: traffic lights are 12 px discs whose first centre sits at x = 20 px, vertically
/// centred on the 34 px Layer-1 rail.
#[allow(dead_code)]
const TRAFFIC_LIGHT_FIRST_CENTER_X: f32 = 20.0;
/// AppKit standard window buttons: 14 × 14 pt frames (measured on macOS 26 golden captures).
#[allow(dead_code)]
const TRAFFIC_LIGHT_FRAME: (f32, f32) = (14.0, 14.0);

/// Where GPUI must place the close button's frame so the disc centres land on canon.
#[allow(dead_code)]
pub(crate) fn traffic_light_origin(tokens: &DesignTokens) -> Point<gpui::Pixels> {
    let cy = tokens.geometry.l1_height / 2.0;
    point(
        px(TRAFFIC_LIGHT_FIRST_CENTER_X - TRAFFIC_LIGHT_FRAME.0 / 2.0),
        px(cy - TRAFFIC_LIGHT_FRAME.1 / 2.0),
    )
}

struct MenusInstalled;
impl Global for MenusInstalled {}

/// Install the app menus, app-level actions and their non-colliding key equivalents once.
fn install_menus(cx: &mut App) {
    if cx.has_global::<MenusInstalled>() {
        return;
    }
    cx.set_global(MenusInstalled);
    cx.on_action(|_: &Quit, cx: &mut App| cx.quit());
    cx.on_action(|_: &Hide, cx: &mut App| cx.hide());
    cx.on_action(|_: &HideOthers, cx: &mut App| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx: &mut App| cx.unhide_other_apps());
    // Only chords outside the chrome grammar get key equivalents; everything else is
    // routed by the shell through `route_platform_chrome` so the PTY keeps bare `Ctrl+*`.
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
        KeyBinding::new("cmd-\\", ToggleRail, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-q", Quit, None),
        KeyBinding::new("f11", ToggleFullScreen, None),
        KeyBinding::new("ctrl-shift-\\", ToggleRail, None),
    ]);
    cx.bind_keys(settings_bindings());
    #[cfg(target_os = "macos")]
    cx.set_menus(vec![
        Menu {
            name: "zenterm".into(),
            items: vec![
                MenuItem::action("Settings…", OpenSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide zenterm", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit zenterm", Quit),
            ],
        },
        // Edit commands carry no key equivalents of their own: the focused block's bindings
        // handle the real chords; the menu forwards the same chord to it.
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Copy", EditCopy, OsAction::Copy),
                MenuItem::os_action("Paste", EditPaste, OsAction::Paste),
                MenuItem::os_action("Select All", EditSelectAll, OsAction::SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find…", EditFind),
            ],
        },
        Menu {
            name: "Shell".into(),
            items: vec![
                MenuItem::action("Open Folder…", OpenFolder),
                MenuItem::action("Quick Connect / Command Palette…", CommandPalette),
                MenuItem::action("Hosts Vault", OpenHosts),
                MenuItem::separator(),
                MenuItem::action("New Terminal Tab", NewTermTab),
                MenuItem::action("New Worktree Tab", NewWorktreeTab),
                MenuItem::separator(),
                MenuItem::action("Split Right", SplitRight),
                MenuItem::action("Split Down", SplitDown),
                MenuItem::action("Toggle Broadcast Input", ToggleBroadcast),
                MenuItem::separator(),
                MenuItem::action("Close Pane", ClosePane),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Zoom Pane", ToggleZoom),
                MenuItem::action("Balance Panes", BalancePanes),
                MenuItem::action("Optimize Grid Layout (Pinned First)", OptimizeLayout),
                MenuItem::action("Call for Grid (#N)…", CallForGrid),
                MenuItem::action("Toggle Widget Rail", ToggleRail),
                MenuItem::submenu(Menu {
                    name: "Theme".into(),
                    items: vec![
                        MenuItem::action("System", ThemeSystem),
                        MenuItem::action("Light", ThemeLight),
                        MenuItem::action("Dark", ThemeDark),
                    ],
                }),
                MenuItem::separator(),
                MenuItem::action("Enter Full Screen", ToggleFullScreen),
            ],
        },
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", ZoomWindow),
            ],
        },
    ]);
}

/// The Settings chord: `Cmd+,` on macOS (the platform convention), `Ctrl+,` elsewhere.
/// Plain `Ctrl+,` stays with the terminal on macOS (terminal supremacy).
fn settings_bindings() -> Vec<KeyBinding> {
    if cfg!(target_os = "macos") {
        vec![KeyBinding::new("cmd-,", OpenSettings, None)]
    } else {
        vec![
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
        ]
    }
}

/// Window options for `style` (vibrancy unless opaque, canon traffic lights).
pub(crate) fn window_options(
    style: &WindowStyle,
    tokens: &DesignTokens,
    saved: Option<SavedBounds>,
    cx: &App,
) -> WindowOptions {
    let saved = saved.filter(|b| b.on_a_display(&display_bounds(cx)));
    let bounds = match saved {
        Some(b) => b.window_bounds(),
        None => WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(style.size.0), px(style.size.1)),
            cx,
        )),
    };
    let traffic_light_position = if cfg!(target_os = "macos") {
        Some(traffic_light_origin(tokens))
    } else {
        None
    };
    let window_decorations = if cfg!(target_os = "macos") {
        None
    } else {
        Some(WindowDecorations::Client)
    };
    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some(style.title.clone().unwrap_or_else(|| "zenterm".into()).into()),
            appears_transparent: true,
            traffic_light_position,
        }),
        window_decorations,
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        is_movable: true,
        window_background: if !cfg!(target_os = "macos") || style.opaque || !tokens.vibrancy.enabled {
            WindowBackgroundAppearance::Opaque
        } else {
            WindowBackgroundAppearance::Blurred
        },
        app_id: Some("dev.zenterm".into()),
        window_min_size: Some(size(px(640.0), px(400.0))),
        ..Default::default()
    }
}

/// The shell state a launch starts from: the workspaces in `store` (or, on a first run, one
/// workspace at `launch_dir`) with ONLY the active tab's layout restored (`CHR-018`).
fn load_core(
    store: Arc<Store>,
    bus: Arc<HotCwdBus>,
    launch_dir: Option<&Path>,
    limits: ModelLimits,
) -> anyhow::Result<ShellCore> {
    let mut model = WorkspaceModel::load_with_limits(store, limits).context("loading workspaces")?;
    if model.workspaces().is_empty()
        && let Some(dir) = launch_dir
    {
        model
            .open_folder(dir, ConnectionRef::Local)
            .with_context(|| format!("opening launch folder {}", dir.display()))?;
    }
    model.drain_events();
    // Terminal first: a fresh tab always starts with one terminal pane.
    let mut core = ShellCore::new(model, bus, view_kind::TERM);
    core.refresh().context("restoring layouts")?;
    Ok(core)
}

/// The blocks the main window will mount first (bounded to visible startup tiles on the active
/// tab), resolving a first run exactly as [`open_main_window`] will — the workspace it creates
/// is persisted, so the window then restores it. Lets start-up work for those blocks (e.g.
/// spawning their processes) begin on another thread while the window is being created,
/// without ever pre-spawning 206+ shells on a dense page (`CHR-018`).
pub fn launch_specs(
    store: Arc<Store>,
    bus: Arc<HotCwdBus>,
    launch_dir: Option<&Path>,
) -> anyhow::Result<Vec<BlockSpec>> {
    let scale = ScaleSettings::default();
    let limits = ModelLimits {
        max_workspaces: scale.max_workspaces,
        max_tabs_per_workspace: scale.max_tabs_per_workspace,
    };
    let cap = scale.max_visible_tiles.min(16);
    let core = load_core(store, bus, launch_dir, limits)?;
    Ok(core
        .active_panes()
        .map(|(_, p)| {
            p.layout
                .blocks()
                .into_iter()
                .filter_map(|id| p.specs.get(&id).cloned())
                .take(cap)
                .collect()
        })
        .unwrap_or_default())
}

/// Open the main zenterm window.
///
/// Loads the workspace model from `deps.store` (opening `deps.launch_dir` when the store is
/// empty), restores the active tab's layout, wires the hot-CWD bus and mounts visible block
/// views from `deps.registry`. The app menus are installed once the first frame is up.
pub fn open_main_window(cx: &mut App, deps: ShellDeps) -> anyhow::Result<WindowHandle<WindowShell>> {
    let reduce = resolve_reduce_motion(deps.config.settings.reduce_motion, os_reduce_motion);
    let tokens = with_reduce_motion(deps.tokens.clone(), reduce);
    let scale = &deps.config.settings.scale;
    let limits = ModelLimits {
        max_workspaces: scale.max_workspaces,
        max_tabs_per_workspace: scale.max_tabs_per_workspace,
    };
    let core = load_core(
        deps.store.clone(),
        deps.cwd_bus.clone(),
        deps.launch_dir.as_deref(),
        limits,
    )?;

    let ui = deps.state_file.as_deref().map(UiState::load).unwrap_or_default();
    let options = window_options(&deps.style, &tokens, ui.bounds, cx);
    let handle = cx.open_window(options, move |window, cx| {
        // Menus are not needed to show the first frame: install them once it is presented.
        window.on_next_frame(|window, _| window.on_next_frame(|_, cx| install_menus(cx)));
        cx.new(|cx| WindowShell::new(core, deps, tokens, ui, window, cx))
    })?;
    cx.activate(true);
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traffic_lights_centre_on_the_l1_rail() {
        let t = DesignTokens::dark();
        let o = traffic_light_origin(&t);
        let cx = f32::from(o.x) + TRAFFIC_LIGHT_FRAME.0 / 2.0;
        let cy = f32::from(o.y) + TRAFFIC_LIGHT_FRAME.1 / 2.0;
        assert_eq!(cx, 20.0);
        assert_eq!(cy, 17.0, "centre y == l1_height / 2 (canon)");
    }
}
