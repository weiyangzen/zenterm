//! The GPUI [`WindowShell`] entity: owns the [`ShellCore`], the tab bar, the mounted block
//! views and the transient UI state (drop overlay, toasts, rail collapse).

mod agent_dashboard;
mod colors;
mod dag_canvas;
mod divider;
mod icons;
mod menu;
mod overlays;
mod pane;
mod preset_bento;
mod rail;
mod render;

use crate::geometry::{chrome_height, drop_preview, pane_area, rail_width};
use crate::host::{MountedBlocks, Shared, ShellHost};
use crate::keys::{KeyPlan, cycle_target, neighbor, plan_route};
use crate::motion::{RectTween, SLOW_MS};
use crate::mount::mount;
use crate::state::{CloseBlock, ShellCore};
use crate::{ShellDeps, WindowStyle};
use colors::Colors;
use gpui::{
    AppContext, Context, DragMoveEvent, Entity, FocusHandle, KeyDownEvent, Keystroke, PromptLevel,
    SharedString, Subscription, Window, WindowAppearance,
};
use icons::Icon;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;
use zenterm_config::ScaleSettings;
use zenterm_core::new_id;
use zenterm_layout::{DropZone, GridOptions, Rect, optimize_grid_dims};
use zenterm_secrets::SecretStore;
use zenterm_settings_view::model::{LayerRef, ScopeKind, SettingsContext, indicator_tooltip};
use zenterm_two_layer_tabbar::{
    Applied, ChromeRoute, LiveState, TabBarEvent, TabBarSnapshot, TabHit, TabStatus, TwoLayerTabBar,
    apply_event, route_platform_chrome,
};
use zenterm_vault::{
    HostProtocol, TemplatePaneSpec, VaultSnapshot, VaultStore, WorkspaceTemplate, resolve_host,
};
use zenterm_view_api::host::{BlockView, BlockViewRegistry, HostRequest, ShellHostApi};
use zenterm_view_api::{
    BlockCommand, BlockId, BlockSpec, BlockStatus, ConnectionRef, DesignTokens, DualSftpTarget, HostError,
    InteractiveChallenge, InteractiveResponse, LayoutControl, PageViewMode, PaneOp, Placement, TabControl,
    TabId, ThemeMode, Toast, ToastKind, WorkspaceControl, view_kind,
};
use zenterm_workspace_model::{CloseOutcome, ModelLimits, TabCloseOutcome};

/// View kind opened by the rail's settings item (mounted through the registry like any
/// other kind; a placeholder until a settings view is registered).
pub(crate) const SETTINGS_KIND: &str = "settings";
/// How long a toast stays up.
const TOAST_TTL: Duration = Duration::from_secs(4);
/// At most this many toasts are stacked.
const MAX_TOASTS: usize = 3;

/// One launcher in the widget rail.
#[derive(Clone, Debug)]
pub(crate) struct RailItem {
    pub label: SharedString,
    pub icon: Icon,
    pub view: String,
    pub file: Option<String>,
}

/// A transient notification.
#[derive(Clone, Debug)]
pub(crate) struct ToastEntry {
    pub id: u64,
    pub toast: Toast,
}

/// What layered env needs at mount time (both [`ShellDeps`] env fields set).
pub(crate) struct EnvWiring {
    secrets: Arc<dyn SecretStore>,
    config_dir: PathBuf,
    home: PathBuf,
}

/// An open TAB / PAGE context menu.
#[derive(Clone, Debug)]
pub(crate) struct ContextMenu {
    pub target: TabHit,
    pub x: f32,
    pub y: f32,
}

/// An open right-click context menu on a Pane (Grid) header.
#[derive(Clone, Debug)]
pub(crate) struct PaneContextMenu {
    pub block_id: BlockId,
    pub grid_num: Option<u32>,
    pub x: f32,
    pub y: f32,
}

/// Target of the floating Import ID modal (`Import Grid ID…` into a PAGE or `Import PAGE ID…` into a TAB).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ImportTarget {
    GridIntoPage {
        tab_id: TabId,
        tab_title: String,
    },
    PageIntoTab {
        workspace_id: zenterm_view_api::WorkspaceId,
        workspace_name: String,
    },
}

/// Interactive state for the floating Import Grid ID / Import PAGE ID modal.
#[derive(Clone, Debug)]
pub(crate) struct ImportIdModalState {
    pub target: ImportTarget,
    pub query: String,
}

/// A pane focus move.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PaneNav {
    /// Next / previous pane in layout order.
    Cycle { forward: bool },
    /// The neighbour in a direction.
    Dir(zenterm_two_layer_tabbar::keys::PaneDir),
}

/// A pane being dragged by its header.
#[derive(Clone, Debug)]
pub(crate) struct DraggedPane {
    pub block: BlockId,
    pub title: SharedString,
    pub icon: Icon,
}

/// Live drop-overlay state while a pane is dragged over the canvas.
#[derive(Clone, Debug)]
pub(crate) struct DropState {
    pub target: Option<(BlockId, DropZone)>,
    pub tween: RectTween,
}

/// Interactive state for the right-rail `Call for Grid` (`#N`) summon drawer (`CHR-026`, `DEC-22`).
#[derive(Clone, Debug, Default)]
pub(crate) struct CallGridDrawerState {
    pub query: String,
    pub selected: usize,
    pub entries: Vec<crate::state::GridDirectoryEntry>,
}

impl CallGridDrawerState {
    pub fn filtered(&self) -> Vec<crate::state::GridDirectoryEntry> {
        let raw = self.query.trim();
        let stripped = raw.strip_prefix('#').unwrap_or(raw).trim();
        let q_low = stripped.to_ascii_lowercase();
        let exact_num = stripped.parse::<u32>().ok();
        let mut out: Vec<_> = self
            .entries
            .iter()
            .filter(|e| {
                if q_low.is_empty() {
                    return true;
                }
                let num_s = e.grid_num.to_string();
                num_s.contains(&q_low)
                    || e.workspace_name.to_ascii_lowercase().contains(&q_low)
                    || e.tab_title.to_ascii_lowercase().contains(&q_low)
                    || e.view.to_ascii_lowercase().contains(&q_low)
                    || e.cwd
                        .as_deref()
                        .is_some_and(|c| c.to_ascii_lowercase().contains(&q_low))
            })
            .cloned()
            .collect();
        if let Some(num) = exact_num {
            out.sort_by_key(|e| (e.grid_num != num, e.in_active_tab, e.grid_num));
        }
        out
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.filtered().len();
        if len == 0 {
            self.selected = 0;
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(len as isize) as usize;
    }

    pub fn resolve_grid_num(&self) -> Option<u32> {
        let raw = self.query.trim();
        let stripped = raw.strip_prefix('#').unwrap_or(raw).trim();
        if let Ok(num) = stripped.parse::<u32>()
            && num > 0
        {
            return Some(num);
        }
        let items = self.filtered();
        items
            .get(self.selected)
            .or_else(|| items.first())
            .map(|e| e.grid_num)
    }
}

/// The zenterm main window view.
pub struct WindowShell {
    core: ShellCore,
    shared: Rc<Shared>,
    host: Rc<dyn ShellHostApi>,
    registry: BlockViewRegistry,
    rail_items: Vec<RailItem>,
    tokens: DesignTokens,
    colors: Colors,
    tabbar: Entity<TwoLayerTabBar>,
    focus: FocusHandle,
    style: WindowStyle,
    home: Option<String>,
    rail_collapsed: bool,
    drop: Option<DropState>,
    /// Divider drag in progress (V13 §2.2).
    divider_drag: Option<divider::DividerDrag>,
    toasts: Vec<ToastEntry>,
    next_toast: u64,
    focused_view: Option<BlockId>,
    /// `None`: the theme follows the OS appearance; `Some`: pinned.
    theme_override: Option<ThemeMode>,
    follow_appearance: bool,
    /// `ui-state.json` and the generation of the pending bounds write (debounce).
    state_file: Option<PathBuf>,
    bounds_gen: u64,
    last_bounds: Option<crate::ui_state::SavedBounds>,
    /// Folder of `settings.toml` (theme pin & security switch); `None`: not persisted.
    config_dir: Option<PathBuf>,
    /// Cached opt-in `term.allow_pty_inject` switch (`false` by default / fail-closed).
    allow_pty_inject: bool,
    /// Optional configured monospace typography `(mono_family, mono_size, mono_fallbacks)`,
    /// preserved across Dark ↔ Light theme switches.
    typography_override: Option<(Option<String>, f32, Vec<String>)>,
    /// Set while an Edit-menu command is forwarded as a keystroke (no re-entry).
    forwarding_edit: bool,
    /// Layered env for new terminals (`None`: not configured).
    env: Option<EnvWiring>,
    /// App hook run after a TAB or PAGE closed (env secret GC).
    on_layer_closed: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The TAB / PAGE context menu, if open.
    pub(crate) context_menu: Option<ContextMenu>,
    /// The Pane (Grid) header right-click context menu, if open.
    pub(crate) pane_context_menu: Option<PaneContextMenu>,
    /// Open Import Grid ID / Import PAGE ID modal, if any.
    pub(crate) import_modal: Option<ImportIdModalState>,
    /// Highlighted Layer-2 PAGE drop target while dragging a Grid pane onto the PAGE strip.
    pub(crate) drop_tab: Option<TabId>,
    /// Compact non-macOS dropdown application menu anchored below the Row-1 `≡` button.
    pub(crate) app_menu_open: bool,
    /// Shared Vault store for `⇧⌘K` Quick Connect, Hosts connect, and Workspace Templates (`V15`).
    vault: Option<Arc<VaultStore>>,
    /// Open Quick Connect / Command Palette overlay (`⇧⌘K`).
    pub(crate) palette: Option<crate::palette::PaletteState>,
    /// Open right-rail `Call for Grid` (`#N`) drawer (`CHR-026`, `DEC-22`).
    pub(crate) call_grid: Option<CallGridDrawerState>,
    /// Strict Interactive Auth / TOFU / Red-Alert MITM modal (`DEC-12`).
    pub(crate) auth_modal: Option<crate::palette::AuthModalState>,
    /// Layer-1 `[+]` dual picker (Local Folder + Quick Connect SSH + Hosts Vault).
    pub(crate) open_picker: bool,
    /// Per-tab Broadcast Input membership (`V15` §3.3).
    broadcast_groups: HashMap<TabId, Vec<BlockId>>,
    /// Extreme-scale viewport & LRU hibernation bounds (`V170` `CHR-018`).
    scale: ScaleSettings,
    /// LRU order of mounted views (front = oldest, back = most recently visible/accessed).
    mount_lru: VecDeque<BlockId>,
    /// Blocks currently visible in the active viewport (for `BlockView::set_visible`).
    visible_blocks: HashSet<BlockId>,
    /// Per-tab vertical scroll offset when a dense page (> `max_visible_tiles`) virtualizes.
    canvas_scroll_y: HashMap<TabId, f32>,
    /// Last rendered canvas dimensions `(w, h)` to detect resizes in virtualized mode.
    last_canvas_size: (f32, f32),
    /// Headless Agent Dashboard & Relation DAG UI state (`CHR-023`).
    dashboard: agent_dashboard::DashboardUiState,
    _subscriptions: Vec<Subscription>,
}

/// The theme matching an OS appearance.
pub fn mode_of_appearance(a: WindowAppearance) -> ThemeMode {
    match a {
        WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
    }
}

/// The ENV indicator tooltip of a workspace / tab meta (names only).
fn env_tooltip(meta: &std::collections::BTreeMap<String, serde_json::Value>) -> Option<String> {
    if !meta.contains_key(crate::env::META_KEY) {
        return None;
    }
    crate::env::layer_from_meta(meta)
        .ok()
        .and_then(|l| indicator_tooltip(&l))
}

/// Rail launchers: configured widgets (sorted by `order`), plus registered Termius Vault
/// views (`hosts`, `tunnels`, `snippets`), then settings.
fn rail_items(config: &zenterm_config::Config, registry: &BlockViewRegistry) -> Vec<RailItem> {
    let mut items: Vec<RailItem> = config
        .widgets
        .iter()
        .map(|w| RailItem {
            label: if w.label.is_empty() {
                w.id.clone()
            } else {
                w.label.clone()
            }
            .into(),
            icon: Icon::for_widget(&w.icon, &w.view),
            view: w.view.clone(),
            file: w.file.clone(),
        })
        .collect();
    for (kind, label, glyph) in [
        (view_kind::HOSTS, "Hosts", Icon::Server),
        (view_kind::TUNNELS, "Tunnels", Icon::Arrows),
        (view_kind::SNIPPETS, "Snippets", Icon::Code),
    ] {
        if registry.get(kind).is_some() && !items.iter().any(|it| it.view == kind) {
            items.push(RailItem {
                label: label.into(),
                icon: glyph,
                view: kind.into(),
                file: None,
            });
        }
    }
    items.push(RailItem {
        label: "Settings".into(),
        icon: Icon::Gear,
        view: SETTINGS_KIND.into(),
        file: None,
    });
    items
}

/// Applies configured monospace font settings (`font_family`, `font_size`, `font_fallbacks`)
/// onto `tokens.typography`.
fn apply_typography(tokens: &mut DesignTokens, override_cfg: Option<&(Option<String>, f32, Vec<String>)>) {
    let Some((family, size, fallbacks)) = override_cfg else {
        return;
    };
    if let Some(fam) = family.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        tokens.typography.mono_family = fam.to_owned();
    }
    if size.is_finite() && (8.0..=32.0).contains(size) {
        tokens.typography.mono_size = *size;
    }
    tokens.typography.mono_fallbacks = fallbacks.clone();
}

impl WindowShell {
    pub(crate) fn new(
        core: ShellCore,
        deps: ShellDeps,
        tokens: DesignTokens,
        ui: crate::ui_state::UiState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shared = Shared::new(tokens.clone(), core.model().store().clone());
        let scale = deps.config.settings.scale.clone();
        let host: Rc<dyn ShellHostApi> = Rc::new(ShellHost {
            shell: cx.entity().downgrade(),
            shared: shared.clone(),
            bus: core.bus().clone(),
        });
        let vibrancy = cfg!(target_os = "macos") && !deps.style.opaque;
        let hover = !deps.style.ignore_hover;
        let tabbar = {
            #[cfg(not(target_os = "macos"))]
            let shell_weak = cx.entity().downgrade();
            cx.new(|cx| {
                let mut bar = TwoLayerTabBar::new(tokens.clone(), TabBarSnapshot::default(), window, cx);
                #[cfg(not(target_os = "macos"))]
                {
                    bar = bar.on_app_menu(move |_window, cx| {
                        let _ = shell_weak.update(cx, |this, cx| {
                            this.app_menu_open = !this.app_menu_open;
                            this.context_menu = None;
                            cx.notify();
                        });
                    });
                }
                bar.set_vibrancy(vibrancy, cx);
                bar.set_hover_enabled(hover, cx);
                bar
            })
        };
        let sub = cx.subscribe_in(&tabbar, window, |this, _bar, ev: &TabBarEvent, window, cx| {
            this.on_bar_event(ev, window, cx);
        });
        let appearance = cx.observe_window_appearance(window, |this, window, cx| this.sync_theme(window, cx));
        let bounds = cx.observe_window_bounds(window, |this, window, cx| this.bounds_changed(window, cx));
        let config_dir = deps.config_dir.clone();
        let allow_pty_inject = config_dir
            .as_deref()
            .map(zenterm_config::read_pty_inject)
            .unwrap_or(deps.config.settings.term.allow_pty_inject);
        let typography_override = Some((
            deps.config.settings.font_family.clone(),
            deps.config.settings.font_size,
            deps.config.settings.font_fallbacks.clone(),
        ));
        let mut tokens = tokens;
        apply_typography(&mut tokens, typography_override.as_ref());
        *shared.tokens.borrow_mut() = tokens.clone();
        let env = match (deps.env_secrets, deps.config_dir) {
            (Some(secrets), Some(config_dir)) => Some(EnvWiring {
                secrets,
                config_dir,
                home: deps
                    .home
                    .clone()
                    .or_else(|| dirs::home_dir().map(|p| p.to_string_lossy().into_owned()))
                    .map(PathBuf::from)
                    .unwrap_or_default(),
            }),
            _ => None,
        };
        let rail = rail_items(&deps.config, &deps.registry);
        let focus = cx.focus_handle();
        let blur_sub = cx.on_blur(&focus, window, |this, _window, cx| {
            if this.divider_drag.is_some() {
                this.divider_release(cx);
            }
        });
        let mut this = Self {
            core,
            shared,
            host,
            registry: deps.registry,
            rail_items: rail,
            colors: Colors::new(&tokens),
            tokens,
            tabbar,
            focus,
            style: deps.style,
            home: deps.home,
            rail_collapsed: ui.rail_collapsed,
            drop: None,
            divider_drag: None,
            toasts: Vec::new(),
            next_toast: 0,
            focused_view: None,
            theme_override: None,
            follow_appearance: deps.follow_appearance,
            state_file: deps.state_file,
            bounds_gen: 0,
            last_bounds: Some(crate::ui_state::SavedBounds::of(window.window_bounds())),
            config_dir,
            allow_pty_inject,
            typography_override,
            forwarding_edit: false,
            env,
            on_layer_closed: deps.on_layer_closed,
            context_menu: None,
            pane_context_menu: None,
            import_modal: None,
            drop_tab: None,
            app_menu_open: false,
            vault: deps.vault,
            palette: None,
            call_grid: None,
            auth_modal: None,
            open_picker: false,
            broadcast_groups: HashMap::new(),
            scale,
            mount_lru: VecDeque::new(),
            visible_blocks: HashSet::new(),
            canvas_scroll_y: HashMap::new(),
            last_canvas_size: (0.0, 0.0),
            dashboard: agent_dashboard::DashboardUiState::default(),
            _subscriptions: vec![sub, appearance, bounds, blur_sub],
        };
        this.after_change(window, cx);
        this.sync_theme(window, cx);
        this
    }

    /// The host handle block views receive (requests, tokens, hot CWD), for app code that
    /// drives the shell (e.g. routing `zt` requests).
    pub fn host(&self) -> Rc<dyn ShellHostApi> {
        self.host.clone()
    }

    /// A read handle on the mounted blocks (views, headers) that never leases the shell.
    pub fn blocks(&self) -> MountedBlocks {
        MountedBlocks(self.shared.clone())
    }

    /// Set (`Some`) or clear the host badge shown in `block`'s header. Returns `false` if
    /// `block` does not exist (works for both mounted and hibernated blocks, `CHR-018`).
    pub fn set_badge(&mut self, block: &BlockId, badge: Option<String>, cx: &mut Context<Self>) -> bool {
        if !self.shared.exists(block) {
            return false;
        }
        match badge {
            Some(b) => self.shared.badges.borrow_mut().insert(block.clone(), b),
            None => self.shared.badges.borrow_mut().remove(block),
        };
        self.sync_bar(cx);
        cx.notify();
        true
    }

    /// Merge `updates` into `block`'s persisted spec meta (`null` removes a key). Returns
    /// `false` for unknown blocks.
    pub fn merge_block_meta(
        &mut self,
        block: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
    ) -> anyhow::Result<bool> {
        self.core.merge_meta(block, updates)
    }

    /// Sync already-persisted block meta updates into the in-memory `ShellCore` cache.
    pub(crate) fn sync_cached_block_meta(
        &mut self,
        block: &BlockId,
        updates: &serde_json::Map<String, serde_json::Value>,
    ) {
        self.core.merge_meta_cached(block, updates);
    }

    /// Synchronously persist any restore metadata (`term:job`) populated by `mount` directly
    /// into `ShellCore` + SQLite, eliminating the startup window before `Hub::bind` and any
    /// race with immediate tab switches or LRU hibernation.
    fn sync_mounted_restore_meta(&mut self, block: &BlockId, view: &Rc<dyn BlockView>, cx: &gpui::App) {
        let mounted = view.spec(cx);
        let Some(stored) = self.core.spec(block) else {
            return;
        };
        let mut diff = serde_json::Map::new();
        let key = "term:job";
        match (mounted.meta.get(key), stored.meta.get(key)) {
            (Some(v), prev) if prev != Some(v) => {
                diff.insert(key.to_owned(), v.clone());
            }
            (None, Some(_)) => {
                diff.insert(key.to_owned(), serde_json::Value::Null);
            }
            _ => {}
        }
        if !diff.is_empty()
            && let Err(e) = self.core.merge_meta(block, &diff)
        {
            tracing::warn!(block = %block, error = %e, "could not persist mounted restore meta");
        }
    }

    /// Pin the theme (`Some`) or follow the OS appearance again (`None`, only when the
    /// shell was opened with [`ShellDeps::follow_appearance`]).
    pub fn set_theme_override(
        &mut self,
        mode: Option<ThemeMode>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme_override = mode;
        self.sync_theme(window, cx);
    }

    /// The user switched the theme (rail button, View ▸ Theme, Settings ▸ Appearance): apply it
    /// to every view and persist it at once in `settings.toml` (`None` = follow the OS), so a
    /// crash right after still restarts in the chosen theme (V131 §2.3).
    pub fn set_theme(&mut self, mode: Option<ThemeMode>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_theme_override(mode, window, cx);
        if let Some(dir) = &self.config_dir
            && let Err(e) = zenterm_config::write_theme(dir, mode)
        {
            self.toast(ToastKind::Error, format!("Could not save the theme: {e}"), cx);
        }
    }

    /// Rail button / `ToggleTheme`: pin the theme opposite to the one shown.
    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match self.tokens.mode {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        self.set_theme(Some(next), window, cx);
    }

    /// The theme the user pinned (`None`: following the OS appearance).
    pub fn theme_pin(&self) -> Option<ThemeMode> {
        self.theme_override
    }

    /// Apply the pinned theme, or the OS appearance's when following it.
    fn sync_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = match self.theme_override {
            Some(m) => m,
            None if self.follow_appearance => mode_of_appearance(window.appearance()),
            None => return,
        };
        if self.tokens.mode != mode {
            self.set_tokens(DesignTokens::for_mode(mode), cx);
        }
    }

    /// Forward an Edit-menu command to the focused block as its standard keystroke, so
    /// every block kind handles Copy / Paste / Select All / Find with its own bindings.
    pub(crate) fn forward_edit(&mut self, keys: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.forwarding_edit {
            return;
        }
        let Ok(keystroke) = Keystroke::parse(keys) else {
            return;
        };
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let _ = this.update(cx, |s, _| s.forwarding_edit = true);
            window.dispatch_keystroke(keystroke, cx);
            let _ = this.update(cx, |s, _| s.forwarding_edit = false);
        });
    }

    /// The two-layer tab bar entity owned by this shell.
    pub fn tabbar(&self) -> Entity<TwoLayerTabBar> {
        self.tabbar.clone()
    }

    /// The headless state (model, layouts, bus).
    pub fn core(&self) -> &ShellCore {
        &self.core
    }

    /// [`BlockView::kind`](zenterm_view_api::host::BlockView::kind) of the view mounted for
    /// `block` ([`PLACEHOLDER_KIND`](crate::mount::PLACEHOLDER_KIND) for unknown kinds or
    /// failed factories); `None` if nothing is mounted for it.
    pub fn mounted_kind(&self, block: &BlockId) -> Option<&'static str> {
        self.shared.view(block).map(|v| v.kind())
    }

    /// Current tokens.
    pub fn tokens(&self) -> &DesignTokens {
        &self.tokens
    }

    /// Switch theme tokens live (Reduce Motion and configured typography are preserved).
    pub fn set_tokens(&mut self, tokens: DesignTokens, cx: &mut Context<Self>) {
        let reduce = self.tokens.motion.reduce_motion;
        let mut tokens = crate::motion::with_reduce_motion(tokens, reduce);
        apply_typography(&mut tokens, self.typography_override.as_ref());
        self.colors = Colors::new(&tokens);
        *self.shared.tokens.borrow_mut() = tokens.clone();
        self.tabbar.update(cx, |b, cx| b.set_tokens(tokens.clone(), cx));
        self.tokens = tokens;
        // Every mounted block re-reads `ShellHostApi::tokens` when it renders next; notify
        // them so visible ones repaint now (hidden ones pick the theme up when shown).
        let views: Vec<_> = self
            .shared
            .views
            .borrow()
            .values()
            .map(|v| v.view().entity_id())
            .collect();
        for id in views {
            gpui::App::notify(cx, id);
        }
        cx.notify();
    }

    /// Update terminal typography (`font_family`, `font_size`, `font_fallbacks`) live and
    /// propagate updated tokens to every mounted block view (`V141` §2.3).
    pub fn set_typography(
        &mut self,
        mono_family: Option<String>,
        mono_size: f32,
        mono_fallbacks: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.typography_override = Some((mono_family, mono_size, mono_fallbacks));
        let base = DesignTokens::for_mode(self.tokens.mode);
        self.set_tokens(base, cx);
    }

    /// Persist and apply the opt-in `term.allow_pty_inject` security switch (`V141` §2.3).
    pub fn set_pty_inject(&mut self, allow: bool, cx: &mut Context<Self>) {
        self.allow_pty_inject = allow;
        if let Some(dir) = &self.config_dir
            && let Err(e) = zenterm_config::write_pty_inject(dir, allow)
        {
            self.toast(
                ToastKind::Error,
                format!("Could not save PTY input setting: {e}"),
                cx,
            );
        }
        let views: Vec<_> = self
            .shared
            .views
            .borrow()
            .values()
            .map(|v| v.view().entity_id())
            .collect();
        for id in views {
            gpui::App::notify(cx, id);
        }
        cx.notify();
    }

    /// Current live value of `term.allow_pty_inject` (fail-closed default `false`).
    pub fn pty_inject_enabled(&self) -> bool {
        self.config_dir
            .as_deref()
            .map(zenterm_config::read_pty_inject)
            .unwrap_or(self.allow_pty_inject)
    }

    /// Collapse / expand the widget rail.
    pub fn toggle_rail(&mut self, cx: &mut Context<Self>) {
        self.rail_collapsed = !self.rail_collapsed;
        self.save_ui_state();
        cx.notify();
    }

    /// Whether the widget rail is collapsed.
    pub fn rail_collapsed(&self) -> bool {
        self.rail_collapsed
    }

    /// Write `ui-state.json` now (rail + current window bounds).
    fn save_ui_state(&self) {
        let Some(path) = &self.state_file else { return };
        let st = crate::ui_state::UiState {
            rail_collapsed: self.rail_collapsed,
            bounds: self.last_bounds,
        };
        if let Err(e) = st.save(path) {
            tracing::warn!(path = %path.display(), error = %e, "cannot save ui state");
        }
    }

    /// The window moved or resized: write the bounds once they have been still for
    /// [`crate::ui_state::BOUNDS_DEBOUNCE_MS`], and re-sync virtualized mounts if active.
    fn bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_bounds = Some(crate::ui_state::SavedBounds::of(window.window_bounds()));
        if self.is_active_tab_virtualized() {
            self.sync_mounts(window, cx);
            cx.notify();
        }
        if self.state_file.is_none() {
            return;
        }
        self.bounds_gen += 1;
        let gen_now = self.bounds_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(crate::ui_state::BOUNDS_DEBOUNCE_MS))
                .await;
            let _ = this.update(cx, |s, _| {
                if s.bounds_gen == gen_now {
                    s.save_ui_state();
                }
            });
        })
        .detach();
    }

    // ----- synchronisation ------------------------------------------------------------

    /// Re-derive everything after the model or a layout changed.
    fn after_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.core.model_mut().drain_events();
        if let Some(ws) = self.core.model().active()
            && ws.attention > 0
        {
            self.core.model_mut().clear_attention(&ws.id);
            self.core.model_mut().drain_events();
        }
        for gone in self.core.forget_closed() {
            self.unmount(&gone, window, cx);
        }
        if let Err(e) = self.core.refresh() {
            self.toast(ToastKind::Error, format!("Could not restore panes: {e:#}"), cx);
        }
        self.sync_mounts(window, cx);
        self.sync_focus(window, cx);
        self.sync_bar(cx);
        self.sync_title(window);
        cx.notify();
    }

    /// Number of block views currently mounted in the bounded LRU pool (`CHR-018`).
    pub fn mounted_count(&self) -> usize {
        self.shared.views.borrow().len()
    }

    /// Number of block views currently visible in the active viewport (`CHR-018`).
    pub fn visible_count(&self) -> usize {
        self.visible_blocks.len()
    }

    /// Active [`ScaleSettings`] governing viewport virtualization and LRU hibernation.
    pub fn scale_settings(&self) -> &ScaleSettings {
        &self.scale
    }

    /// `true` when the active tab is rendered in flat virtualized grid mode (`> max_visible_tiles`
    /// blocks and unmagnified, `CHR-018`).
    pub fn is_active_tab_virtualized(&self) -> bool {
        self.core.active_panes().is_some_and(|(_, p)| {
            p.layout.magnified.is_none() && p.layout.blocks().len() > self.scale.max_visible_tiles
        })
    }

    /// Alias taking `&Window` for probes / external callers.
    pub fn is_canvas_virtualized(&self, _window: &Window) -> bool {
        self.is_active_tab_virtualized()
    }

    /// Current vertical scroll offset (px) of the active tab's virtualized grid (`0.0` otherwise).
    pub fn canvas_scroll_y(&self) -> f32 {
        self.core
            .active_tab_id()
            .and_then(|t| self.canvas_scroll_y.get(&t).copied())
            .unwrap_or(0.0)
    }

    /// Scroll the active virtualized canvas grid by `delta_y` px (positive reveals lower rows).
    pub fn scroll_canvas_by(&mut self, delta_y: f32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let cur = self.canvas_scroll_y();
        self.scroll_canvas_to(cur + delta_y, window, cx)
    }

    /// Scroll the active virtualized canvas grid to `target_scroll_y` px (clamped), mounting
    /// newly visible panes and updating visibility/LRU state.
    pub fn scroll_canvas_to(
        &mut self,
        target_scroll_y: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((tab, p)) = self.core.active_panes() else {
            return false;
        };
        let blocks = p.layout.blocks();
        if p.layout.magnified.is_some() || blocks.len() <= self.scale.max_visible_tiles {
            return false;
        }
        let (w, h) = self.effective_canvas_size(window);
        let area = pane_area(w, h, &self.tokens);
        let gap = self.tokens.geometry.pane_gap;
        let plan = render::compute_virtual_grid(&blocks, area, gap, &self.scale, target_scroll_y);
        let prev = self.canvas_scroll_y.get(&tab).copied().unwrap_or(0.0);
        if (plan.scroll_y - prev).abs() < 0.5 {
            return false;
        }
        self.canvas_scroll_y.insert(tab, plan.scroll_y);
        self.sync_mounts(window, cx);
        cx.notify();
        true
    }

    /// Model scale limits matching `self.scale`.
    fn model_limits(&self) -> ModelLimits {
        ModelLimits {
            max_workspaces: self.scale.max_workspaces,
            max_tabs_per_workspace: self.scale.max_tabs_per_workspace,
        }
    }

    /// Canvas size falling back to initial `WindowStyle::size` before first layout pass.
    fn effective_canvas_size(&self, window: &Window) -> (f32, f32) {
        let (w, h) = self.canvas_size(window);
        if w > 1.0 && h > 1.0 {
            (w, h)
        } else {
            (
                (self.style.size.0 - rail_width(&self.tokens, self.rail_collapsed)).max(320.0),
                (self.style.size.1 - chrome_height(&self.tokens)).max(200.0),
            )
        }
    }

    /// Record `block` as most recently used in the mount LRU pool.
    fn touch_mount_lru(&mut self, block: &BlockId) {
        if self.mount_lru.back() == Some(block) {
            return;
        }
        if let Some(pos) = self.mount_lru.iter().position(|b| b == block) {
            self.mount_lru.remove(pos);
        }
        self.mount_lru.push_back(block.clone());
    }

    /// Mount `block` on demand (waking a hibernated block/tab from SQLite if needed),
    /// returning its mounted [`BlockView`]. Used by `SendToBlock` (`CHR-018`).
    pub(crate) fn ensure_mounted(
        &mut self,
        block: &BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Rc<dyn BlockView>> {
        if let Some(v) = self.shared.view(block) {
            self.touch_mount_lru(block);
            return Some(v);
        }
        self.core.ensure_block_loaded(block)?;
        let mut spec = self.core.spec(block)?.clone();
        self.fill_env(&mut spec);
        let view: Rc<dyn BlockView> = Rc::from(mount(
            &self.registry,
            spec,
            self.host.clone(),
            &self.tokens,
            window,
            cx,
        ));
        self.sync_mounted_restore_meta(block, &view, cx);
        let vis = self.visible_blocks.contains(block);
        view.set_visible(vis, cx);
        self.shared.views.borrow_mut().insert(block.clone(), view.clone());
        self.touch_mount_lru(block);
        self.evict_lru_views(cx);
        Some(view)
    }

    /// Compute the block ids currently visible in the active tab's viewport (+ focused + overlay).
    fn compute_visible_blocks(&self, window: &Window) -> Vec<BlockId> {
        let Some((tab, p)) = self.core.active_panes() else {
            return Vec::new();
        };
        let (w, h) = self.effective_canvas_size(window);
        let area = pane_area(w, h, &self.tokens);
        let gap = self.tokens.geometry.pane_gap;
        let tiled = p.layout.blocks();
        let mut out: Vec<BlockId> =
            if p.layout.magnified.is_none() && tiled.len() > self.scale.max_visible_tiles {
                let scroll = self.canvas_scroll_y.get(&tab).copied().unwrap_or(0.0);
                let plan = render::compute_virtual_grid(&tiled, area, gap, &self.scale, scroll);
                plan.visible.into_iter().map(|(id, _)| id).collect()
            } else {
                p.layout
                    .compute_rects(area, gap)
                    .into_iter()
                    .map(|(id, _)| id)
                    .collect()
            };
        if let Some(ep) = &p.layout.ephemeral
            && !out.contains(ep)
        {
            out.push(ep.clone());
        }
        if let Some(foc) = p.layout.focused()
            && !out.contains(foc)
        {
            out.push(foc.clone());
        }
        out
    }

    /// Mount ONLY blocks currently visible in the active viewport, update visibility gates
    /// (`BlockView::set_visible`), and hibernate least-recently-used hidden panes beyond
    /// `self.scale.max_mounted_panes` (`CHR-018`).
    fn sync_mounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let syn = self.core.active_synergy();
        let visible_now = if syn.mode == PageViewMode::Dashboard && syn.suspend_vt {
            Vec::new()
        } else if syn.mode == PageViewMode::Preset {
            self.core
                .active_tab_id()
                .and_then(|tab| self.core.preset_assignment(&tab))
                .map(|a| a.bindings.into_values().collect())
                .unwrap_or_default()
        } else {
            self.compute_visible_blocks(window)
        };
        let mut newly_mounted = HashSet::new();

        for id in &visible_now {
            if self.shared.views.borrow().contains_key(id) {
                continue;
            }
            let Some(mut spec) = self.core.spec(id).cloned() else {
                continue;
            };
            self.fill_env(&mut spec);
            let view: Rc<dyn BlockView> = Rc::from(mount(
                &self.registry,
                spec,
                self.host.clone(),
                &self.tokens,
                window,
                cx,
            ));
            self.sync_mounted_restore_meta(id, &view, cx);
            self.shared.views.borrow_mut().insert(id.clone(), view);
            newly_mounted.insert(id.clone());
        }

        let visible_set: HashSet<BlockId> = visible_now.iter().cloned().collect();
        // Gate hidden panes off so timers/blinks/polls stop immediately.
        let hidden: Vec<BlockId> = self
            .visible_blocks
            .iter()
            .filter(|id| !visible_set.contains(*id))
            .cloned()
            .collect();
        for id in hidden {
            if let Some(v) = self.shared.view(&id) {
                v.set_visible(false, cx);
            }
        }
        // Mark visible panes active and refresh their LRU recency.
        for id in &visible_now {
            if (!self.visible_blocks.contains(id) || newly_mounted.contains(id))
                && let Some(v) = self.shared.view(id)
            {
                v.set_visible(true, cx);
            }
            self.touch_mount_lru(id);
        }
        self.visible_blocks = visible_set;

        // Evict cold/deleted hidden views beyond the bounded LRU pool.
        self.evict_lru_views(cx);
    }

    /// Hibernate least-recently-used hidden views when mounted count exceeds
    /// `scale.max_mounted_panes`, preserving visible, overlay, and active-broadcast blocks.
    fn evict_lru_views(&mut self, cx: &mut Context<Self>) {
        let mut pinned = self.visible_blocks.clone();
        if let Some((_, p)) = self.core.active_panes() {
            if let Some(ep) = &p.layout.ephemeral {
                pinned.insert(ep.clone());
            }
            // Keep active-PAGE minimized panes mounted (paused via `set_visible(false)`) so
            // restoring them is instant with zero PTY restart (`CHR-026`).
            for m in p.layout.minimized() {
                pinned.insert(m.clone());
            }
        }
        for group in self.broadcast_groups.values() {
            for b in group {
                pinned.insert(b.clone());
            }
        }

        // First hibernate/drop any non-pinned view whose block was closed or whose tab was
        // evicted from `ShellCore`'s bounded tab cache.
        let stale: Vec<BlockId> = self
            .shared
            .views
            .borrow()
            .keys()
            .filter(|id| !pinned.contains(*id) && self.core.spec(id).is_none())
            .cloned()
            .collect();
        for id in stale {
            if self.shared.store.get_block(&id).ok().flatten().is_none() {
                self.drop_closed_view(&id, cx);
            } else {
                self.hibernate_view(&id, cx);
            }
        }

        let effective_cap = self.scale.max_mounted_panes.max(pinned.len());
        let mut attempts = self.mount_lru.len();
        while self.shared.views.borrow().len() > effective_cap && attempts > 0 {
            attempts -= 1;
            let Some(cand) = self.mount_lru.pop_front() else {
                break;
            };
            if !self.shared.views.borrow().contains_key(&cand) {
                continue;
            }
            if pinned.contains(&cand) {
                self.mount_lru.push_back(cand);
                continue;
            }
            self.hibernate_view(&cand, cx);
        }
    }

    /// Hibernate a hidden block view (frees VT threads + ring + GPUI entity while preserving
    /// SQLite rows, durable `zenterm-jobd` session, and host badges).
    fn hibernate_view(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        if let Some(v) = self.shared.views.borrow_mut().remove(block) {
            v.set_visible(false, cx);
        }
        self.visible_blocks.remove(block);
        if self.focused_view.as_ref() == Some(block) {
            self.focused_view = None;
        }
        self.mount_lru.retain(|b| b != block);
    }

    /// Drop a permanently closed block's view + badge.
    fn drop_closed_view(&mut self, block: &BlockId, cx: &mut Context<Self>) {
        self.hibernate_view(block, cx);
        self.shared.badges.borrow_mut().remove(block);
    }

    /// Layered env for a newly mounted local terminal (§3, §4: remote terminals get none).
    /// Only the mounted copy carries it; persisted specs never do.
    fn fill_env(&self, spec: &mut BlockSpec) {
        let Some(env) = &self.env else { return };
        if spec.view != view_kind::TERM || !spec.connection.is_local() {
            return;
        }
        let Some(tab) = self.core.tab_of(&spec.block_id) else {
            return;
        };
        let r = crate::env::resolve_block_env(
            self.core.model().store(),
            &env.config_dir,
            env.secrets.as_ref(),
            &tab,
            &|k| std::env::var(k).ok(),
            &env.home,
        );
        for w in &r.warnings {
            tracing::warn!(block = %spec.block_id, warning = %w, "layered env");
        }
        spec.env = crate::env::overrides(&r);
    }

    fn unmount(&mut self, block: &BlockId, _window: &mut Window, cx: &mut Context<Self>) {
        self.drop_closed_view(block, cx);
    }

    /// The block that should hold keyboard focus: the overlay if shown, else the focused pane.
    fn focus_target(&self) -> Option<BlockId> {
        let (_, p) = self.core.active_panes()?;
        p.layout.ephemeral.clone().or_else(|| p.layout.focused().cloned())
    }

    /// Move GPUI focus (and `set_focused`) to the focus target.
    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.focus_target();
        if target == self.focused_view {
            return;
        }
        if let Some(old) = self.focused_view.take().and_then(|b| self.shared.view(&b)) {
            old.set_focused(false, window, cx);
        }
        match target.as_ref().and_then(|b| self.shared.view(b)) {
            Some(v) => {
                v.set_focused(true, window, cx);
                let handle = v.focus_handle(cx);
                window.focus(&handle);
            }
            None => window.focus(&self.focus),
        }
        self.focused_view = target;
    }

    /// Unconditionally restore GPUI keyboard focus to the active block (or shell root),
    /// even when `self.focused_view == self.focus_target()` (e.g. after inline tab rename).
    fn refocus_active_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.focus_target();
        match target.as_ref().and_then(|b| self.shared.view(b)) {
            Some(v) => {
                v.set_focused(true, window, cx);
                let handle = v.focus_handle(cx);
                window.focus(&handle);
                self.focused_view = target;
            }
            None => {
                window.focus(&self.focus);
                self.focused_view = None;
            }
        }
    }

    /// Push a fresh snapshot (model + live block state) to the tab bar.
    fn sync_bar(&mut self, cx: &mut Context<Self>) {
        let live = self.live_state(cx);
        let snap = TabBarSnapshot::from_model(self.core.model(), &live);
        self.tabbar.update(cx, |b, cx| b.set_snapshot(snap, cx));
    }

    /// Per-tab running / error state (from block headers) and hot CWD for the tab bar.
    fn live_state(&self, cx: &Context<Self>) -> LiveState {
        let mut live = LiveState {
            home: self.home.clone(),
            ..Default::default()
        };
        for w in self.core.model().workspaces() {
            if let Some(tip) = env_tooltip(&w.meta) {
                live.env_ws.insert(w.id.clone(), tip);
            }
        }
        let Some(ws) = self.core.model().active_id().cloned() else {
            return live;
        };
        for tab in self.core.model().tabs(&ws) {
            if let Some(tip) = env_tooltip(&tab.meta) {
                live.env_tab.insert(tab.id.clone(), tip);
            }
            let Some(p) = self.core.panes(&tab.id) else {
                continue;
            };
            let mut status = TabStatus::Idle;
            for b in p
                .layout
                .all_blocks()
                .into_iter()
                .chain(p.layout.ephemeral.iter().cloned())
            {
                match self.shared.view(&b).map(|v| v.header(cx).status) {
                    Some(BlockStatus::Error) => status = TabStatus::Error,
                    Some(BlockStatus::Running) if status == TabStatus::Idle => status = TabStatus::Running,
                    _ => {}
                }
            }
            live.status.insert(tab.id.clone(), status);
            let hot_term = p
                .layout
                .focus_stack
                .iter()
                .chain(p.specs.keys())
                .find(|b| p.specs.get(*b).is_some_and(|s| s.view == view_kind::TERM));
            if let Some(b) = hot_term {
                let cwd = self
                    .core
                    .bus()
                    .block_state(b)
                    .map(|s| s.cwd)
                    .or_else(|| p.specs.get(b).and_then(|s| s.cwd.clone()));
                if let Some(cwd) = cwd {
                    live.cwd.insert(tab.id.clone(), cwd);
                }
            }
        }
        live
    }

    fn sync_title(&self, window: &mut Window) {
        if self.style.title.is_some() {
            return;
        }
        let title = match self.core.model().active() {
            Some(ws) => format!("{} — zenterm", ws.display_name()),
            None => "zenterm".to_owned(),
        };
        window.set_window_title(&title);
    }

    // ----- notifications ---------------------------------------------------------------

    fn toast(&mut self, kind: ToastKind, message: String, cx: &mut Context<Self>) {
        match kind {
            ToastKind::Error | ToastKind::Warning => tracing::warn!(%message, "shell toast"),
            _ => tracing::debug!(%message, "shell toast"),
        }
        self.next_toast += 1;
        let id = self.next_toast;
        self.toasts.push(ToastEntry {
            id,
            toast: Toast { kind, message },
        });
        if self.toasts.len() > MAX_TOASTS {
            self.toasts.remove(0);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOAST_TTL).await;
            let _ = this.update(cx, |s, cx| {
                s.toasts.retain(|t| t.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ----- tab bar ---------------------------------------------------------------------

    fn on_bar_event(&mut self, ev: &TabBarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            TabBarEvent::OpenFolder => {
                if self.vault.is_some() || self.registry.get(view_kind::HOSTS).is_some() {
                    self.open_picker = !self.open_picker;
                    self.palette = None;
                    cx.notify();
                    return;
                }
                return self.pick_folder(window, cx);
            }
            TabBarEvent::Pane(p) => {
                let plan = plan_route(
                    ChromeRoute::Pane(p.clone()),
                    self.pane_count(),
                    self.has_overlay(),
                );
                return self.run_plan(plan, window, cx);
            }
            TabBarEvent::ContextMenu { target, x, y } => {
                self.pane_context_menu = None;
                self.context_menu = Some(ContextMenu {
                    target: target.clone(),
                    x: *x,
                    y: *y,
                });
                cx.notify();
                return;
            }
            TabBarEvent::MoveTabToWorkspace { tab, workspace } => {
                self.move_page_to_workspace_str(tab.as_str(), workspace, window, cx);
                return;
            }
            TabBarEvent::RenameEnded => {
                self.refocus_active_block(window, cx);
                return;
            }
            _ => {}
        }
        match apply_event(self.core.model_mut(), ev) {
            Ok(Applied::Workspace(CloseOutcome::NeedsQuitConfirmation)) => {
                if let TabBarEvent::CloseWorkspace(id) = ev {
                    self.confirm_quit(id.clone(), window, cx);
                }
            }
            Ok(Applied::Workspace(CloseOutcome::QuitRequested)) => cx.quit(),
            Ok(Applied::Workspace(CloseOutcome::Closed { .. }) | Applied::Tab(TabCloseOutcome::Closed)) => {
                self.layer_closed(cx)
            }
            Ok(Applied::Tab(TabCloseOutcome::RefusedDirty { changed_files })) => {
                if let TabBarEvent::CloseTab(id) = ev {
                    self.confirm_dirty_close(id.clone(), changed_files, window, cx);
                }
            }
            Ok(Applied::Tab(TabCloseOutcome::RefusedMain)) => self.toast(
                ToastKind::Info,
                "Cannot close the last PAGE of a TAB.".into(),
                cx,
            ),
            Ok(_) => {}
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
        }
        self.after_change(window, cx);
    }

    /// Apply a bar event coming from a menu action.
    fn bar_event(&mut self, ev: TabBarEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.on_bar_event(&ev, window, cx);
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Workspace".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |s, window, cx| {
                if let Err(e) = s
                    .core
                    .model_mut()
                    .open_folder(&dir, zenterm_view_api::ConnectionRef::Local)
                {
                    s.toast(ToastKind::Error, format!("{e:#}"), cx);
                }
                s.after_change(window, cx);
            });
        })
        .detach();
    }

    fn confirm_quit(
        &mut self,
        ws: zenterm_view_api::WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = window.prompt(
            PromptLevel::Warning,
            "Close the last workspace?",
            Some("zenterm will quit. The workspace and its layout are restored on next launch."),
            &["Quit", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if rx.await != Ok(0) {
                return;
            }
            let _ = this.update_in(cx, |s, _window, cx| {
                match s.core.model_mut().close_workspace(&ws, true) {
                    Ok(CloseOutcome::QuitRequested) => cx.quit(),
                    Ok(_) => {}
                    Err(e) => s.toast(ToastKind::Error, format!("{e:#}"), cx),
                }
            });
        })
        .detach();
    }

    fn confirm_dirty_close(
        &mut self,
        tab: zenterm_view_api::TabId,
        changed: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let detail = format!(
            "{changed} uncommitted or untracked file{} would be removed with the worktree.",
            if changed == 1 { "" } else { "s" }
        );
        let rx = window.prompt(
            PromptLevel::Warning,
            "This worktree has changes",
            Some(&detail),
            &["Keep Worktree", "Remove Anyway"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if rx.await != Ok(1) {
                return;
            }
            let _ = this.update_in(cx, |s, window, cx| {
                match s.core.model_mut().close_tab(&tab, true) {
                    Ok(TabCloseOutcome::Closed) => s.layer_closed(cx),
                    Ok(_) => {}
                    Err(e) => s.toast(ToastKind::Error, format!("{e:#}"), cx),
                }
                s.after_change(window, cx);
            });
        })
        .detach();
    }

    // ----- keyboard ----------------------------------------------------------------------

    fn pane_count(&self) -> usize {
        self.core
            .active_panes()
            .map_or(0, |(_, p)| p.layout.blocks().len())
    }

    fn has_overlay(&self) -> bool {
        self.core
            .active_panes()
            .is_some_and(|(_, p)| p.layout.ephemeral.is_some())
    }

    /// Capture-phase key routing: chrome chords are handled here, everything else (all plain
    /// `Ctrl+*`) continues to the focused block.
    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.auth_modal.is_some() {
            cx.stop_propagation();
            let mods = &ev.keystroke.modifiers;
            let primary =
                zenterm_view_api::platform::is_primary_edit_modifier(mods.control, mods.alt, mods.platform);
            match ev.keystroke.key.as_str() {
                "escape" => {
                    self.resolve_auth_modal(false, cx);
                }
                "enter" | "return" => {
                    self.resolve_auth_modal(true, cx);
                }
                "tab" => {
                    if let Some(m) = &mut self.auth_modal {
                        m.next_field();
                    }
                }
                "backspace" => {
                    if let Some(m) = &mut self.auth_modal {
                        if primary {
                            m.clear_active();
                        } else {
                            m.pop_char();
                        }
                    }
                }
                key if zenterm_view_api::platform::is_input_paste(
                    key,
                    mods.control,
                    mods.alt,
                    mods.shift,
                    mods.platform,
                ) =>
                {
                    if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                        && let Some(m) = &mut self.auth_modal
                    {
                        let clean: String = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if !clean.is_empty() {
                            m.push_str(&clean);
                        }
                    }
                }
                _ => {
                    if zenterm_view_api::platform::is_text_input_char_modifier(
                        mods.control,
                        mods.alt,
                        mods.platform,
                    ) && let Some(ch) = &ev.keystroke.key_char
                        && let Some(m) = &mut self.auth_modal
                    {
                        m.push_str(ch);
                    }
                }
            }
            cx.notify();
            return;
        }
        if self.palette.is_some() {
            let route = route_platform_chrome(&ev.keystroke).unwrap_or(ChromeRoute::Terminal);
            if plan_route(route, self.pane_count(), self.has_overlay()) == KeyPlan::CommandPalette {
                self.palette = None;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            cx.stop_propagation();
            let mods = &ev.keystroke.modifiers;
            let primary =
                zenterm_view_api::platform::is_primary_edit_modifier(mods.control, mods.alt, mods.platform);
            match ev.keystroke.key.as_str() {
                "escape" => self.palette = None,
                "up" | "arrowup" => {
                    if let Some(p) = &mut self.palette {
                        p.move_selection(-1);
                    }
                }
                "down" | "arrowdown" => {
                    if let Some(p) = &mut self.palette {
                        p.move_selection(1);
                    }
                }
                "enter" | "return" => {
                    if let Some(act) = self.palette.as_ref().and_then(|p| p.selected_action()) {
                        self.execute_palette_action(act, window, cx);
                    }
                }
                "backspace" => {
                    if let Some(p) = &mut self.palette {
                        if primary {
                            p.clear_query();
                        } else {
                            p.pop_char();
                        }
                    }
                }
                key if zenterm_view_api::platform::is_input_paste(
                    key,
                    mods.control,
                    mods.alt,
                    mods.shift,
                    mods.platform,
                ) =>
                {
                    if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                        && let Some(p) = &mut self.palette
                    {
                        let clean: String = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if !clean.is_empty() {
                            p.push_str(&clean);
                        }
                    }
                }
                key if primary && key.eq_ignore_ascii_case("c") => {
                    if let Some(p) = &self.palette
                        && !p.query.is_empty()
                    {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(p.query.clone()));
                    }
                }
                key if primary && key.eq_ignore_ascii_case("a") => {
                    // Single-line palette query has no partial selection range; swallow primary+A.
                }
                key if primary && key.eq_ignore_ascii_case("k") => {
                    if let Some(p) = &mut self.palette {
                        p.clear_query();
                    }
                }
                _ => {
                    if zenterm_view_api::platform::is_text_input_char_modifier(
                        mods.control,
                        mods.alt,
                        mods.platform,
                    ) && let Some(ch) = &ev.keystroke.key_char
                        && let Some(p) = &mut self.palette
                    {
                        p.push_str(ch);
                    }
                }
            }
            cx.notify();
            return;
        }
        if self.call_grid.is_some() {
            cx.stop_propagation();
            let mods = &ev.keystroke.modifiers;
            let primary =
                zenterm_view_api::platform::is_primary_edit_modifier(mods.control, mods.alt, mods.platform);
            match ev.keystroke.key.as_str() {
                "escape" => {
                    self.call_grid = None;
                }
                "up" | "arrowup" => {
                    if let Some(cg) = &mut self.call_grid {
                        cg.move_selection(-1);
                    }
                }
                "down" | "arrowdown" => {
                    if let Some(cg) = &mut self.call_grid {
                        cg.move_selection(1);
                    }
                }
                "enter" | "return" => {
                    if let Some(num) = self.call_grid.as_ref().and_then(CallGridDrawerState::resolve_grid_num)
                    {
                        self.call_grid = None;
                        self.call_grid_by_num(num, window, cx);
                    }
                }
                "backspace" => {
                    if let Some(cg) = &mut self.call_grid {
                        if primary {
                            cg.query.clear();
                        } else {
                            cg.query.pop();
                        }
                        cg.selected = 0;
                    }
                }
                key if zenterm_view_api::platform::is_input_paste(
                    key,
                    mods.control,
                    mods.alt,
                    mods.shift,
                    mods.platform,
                ) =>
                {
                    if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                        && let Some(cg) = &mut self.call_grid
                    {
                        let clean: String = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if !clean.is_empty() {
                            cg.query.push_str(&clean);
                            cg.selected = 0;
                        }
                    }
                }
                _ => {
                    if zenterm_view_api::platform::is_text_input_char_modifier(
                        mods.control,
                        mods.alt,
                        mods.platform,
                    ) && let Some(ch) = &ev.keystroke.key_char
                        && let Some(cg) = &mut self.call_grid
                    {
                        cg.query.push_str(ch);
                        cg.selected = 0;
                    }
                }
            }
            cx.notify();
            return;
        }
        if self.import_modal.is_some() {
            cx.stop_propagation();
            let key = ev.keystroke.key.as_str();
            let mods = ev.keystroke.modifiers;
            match key {
                "escape" => {
                    self.import_modal = None;
                    cx.notify();
                    return;
                }
                "enter" | "return" => {
                    self.submit_import_modal(window, cx);
                    return;
                }
                "backspace" => {
                    if let Some(m) = &mut self.import_modal {
                        m.query.pop();
                    }
                }
                k if zenterm_view_api::platform::is_input_paste(
                    k,
                    mods.control,
                    mods.alt,
                    mods.shift,
                    mods.platform,
                ) =>
                {
                    if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
                        && let Some(m) = &mut self.import_modal
                    {
                        let clean: String = text
                            .lines()
                            .next()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if !clean.is_empty() {
                            m.query.push_str(clean.trim());
                        }
                    }
                }
                _ => {
                    if zenterm_view_api::platform::is_text_input_char_modifier(
                        mods.control,
                        mods.alt,
                        mods.platform,
                    ) && let Some(ch) = &ev.keystroke.key_char
                        && let Some(m) = &mut self.import_modal
                    {
                        m.query.push_str(ch);
                    }
                }
            }
            cx.notify();
            return;
        }
        if self.open_picker {
            if ev.keystroke.key == "escape" {
                self.open_picker = false;
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if matches!(ev.keystroke.key.as_str(), "enter" | "return") {
                self.open_picker = false;
                cx.stop_propagation();
                self.pick_folder(window, cx);
                return;
            }
        }
        if self.app_menu_open && ev.keystroke.key == "escape" {
            self.app_menu_open = false;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if (self.context_menu.is_some() || self.pane_context_menu.is_some())
            && ev.keystroke.key == "escape"
        {
            self.context_menu = None;
            self.pane_context_menu = None;
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // `Esc` during a TAB / PAGE drag puts the tab back (V13 §2.1).
        if ev.keystroke.key == "escape" && self.tabbar.update(cx, |bar, cx| bar.cancel_drag(cx)) {
            cx.stop_propagation();
            return;
        }
        // While an inline TAB / PAGE rename is active, let editing / navigation / selection
        // chords reach `TwoLayerTabBar` instead of being hijacked by chrome shortcuts
        // (e.g. `Cmd+Shift+Left/Right` line-selection vs tab reorder, `Cmd+W`, `Cmd+1..9`,
        // `CHR-019`).
        if self.tabbar.read(cx).is_renaming() {
            return;
        }
        let route = route_platform_chrome(&ev.keystroke).unwrap_or(ChromeRoute::Terminal);
        let plan = plan_route(route, self.pane_count(), self.has_overlay());
        if plan == KeyPlan::PassThrough {
            return;
        }
        cx.stop_propagation();
        self.run_plan(plan, window, cx);
    }

    fn run_plan(&mut self, plan: KeyPlan, window: &mut Window, cx: &mut Context<Self>) {
        match plan {
            KeyPlan::PassThrough => {}
            KeyPlan::Bar(route) => {
                let snap = self.tabbar.read(cx).snapshot().clone();
                for ev in zenterm_two_layer_tabbar::route_to_events(&snap, &route) {
                    self.on_bar_event(&ev, window, cx);
                }
            }
            KeyPlan::ClosePane => self.close_focused_pane(window, cx),
            KeyPlan::ClosePage => {
                // Through the model, so the main tab answers with its "stays open" toast and
                // a dirty worktree with its confirmation sheet.
                if let Some(tab) = self.core.active_tab_id() {
                    self.bar_event(TabBarEvent::CloseTab(tab), window, cx);
                }
            }
            KeyPlan::Split { down } => self.split(down, window, cx),
            KeyPlan::Magnify => self.toggle_zoom(window, cx),
            KeyPlan::OpenFiles => self.open_kind(view_kind::FILES, None, window, cx),
            KeyPlan::FocusCycle { forward } => self.focus_pane(PaneNav::Cycle { forward }, window, cx),
            KeyPlan::FocusDir(d) => self.focus_pane(PaneNav::Dir(d), window, cx),
            KeyPlan::Balance => self.balance_panes(None, window, cx),
            KeyPlan::CommandPalette => self.toggle_command_palette(window, cx),
        }
    }

    /// `Cmd+]` / `Cmd+[` / `Cmd+Opt+Arrows`: move focus between the tree panes of the active
    /// tab. Directions use the `zenterm-layout` pane rects of the unmagnified tree; a
    /// magnified pane is restored first so the newly focused pane is visible. While an
    /// overlay is open it keeps the keyboard (a no-op).
    pub(crate) fn focus_pane(&mut self, nav: PaneNav, window: &mut Window, cx: &mut Context<Self>) {
        let Some((tab, p)) = self.core.active_panes() else {
            return;
        };
        if p.layout.ephemeral.is_some() {
            return;
        }
        let from = p.layout.focused().cloned();
        let tiled = p.layout.blocks();
        let virtualized = p.layout.magnified.is_none() && tiled.len() > self.scale.max_visible_tiles;
        let target = match nav {
            PaneNav::Cycle { forward } => cycle_target(&tiled, from.as_ref(), forward),
            PaneNav::Dir(d) if virtualized => {
                let (w, h) = self.effective_canvas_size(window);
                let area = pane_area(w, h, &self.tokens);
                let (cols, _, _) =
                    render::virtual_grid_metrics(area, self.tokens.geometry.pane_gap, &self.scale);
                from.as_ref()
                    .and_then(|f| render::virtual_grid_neighbor(&tiled, f, d, cols))
            }
            PaneNav::Dir(d) => {
                let mut tree = p.layout.clone();
                tree.magnified = None;
                let (w, h) = self.canvas_size(window);
                let area = pane_area(w, h, &self.tokens);
                let rects: Vec<_> = tree
                    .compute_rects(area, self.tokens.geometry.pane_gap)
                    .into_iter()
                    .filter(|(b, _)| tree.ephemeral.as_ref() != Some(b))
                    .collect();
                from.as_ref().and_then(|f| neighbor(&rects, f, d))
            }
        };
        let Some(target) = target else { return };
        if let Some(m) = p.layout.magnified.clone()
            && let Err(e) = self
                .core
                .apply(&tab, &zenterm_layout::LayoutAction::ToggleMagnify { block: m })
        {
            tracing::debug!(error = %e, "restoring the magnified pane");
        }
        self.focus_block(&target, window, cx);
    }

    // ----- pane commands -----------------------------------------------------------------

    /// `Cmd+D` / `Cmd+Shift+D`: a new terminal inheriting the hot CWD.
    pub(crate) fn split(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let placement = if down {
            Placement::SplitDown
        } else {
            Placement::SplitRight
        };
        let spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
        self.open_spec(spec, placement, window, cx);
    }

    /// `Cmd+M`.
    pub(crate) fn toggle_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.toggle_magnify() {
            tracing::debug!(error = %e, "nothing to magnify");
        }
        self.after_change(window, cx);
    }

    /// Close the overlay if shown, else the focused pane; the last pane closes the tab.
    pub(crate) fn close_focused_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(b) = self.focus_target() {
            self.close_block(&b, window, cx);
        }
    }

    fn close_block(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        match self.core.close_block(block) {
            Ok(CloseBlock::Closed { .. }) => self.after_change(window, cx),
            Ok(CloseBlock::LastBlock { tab }) => {
                // The last pane closes its PAGE; if it is the sole remaining PAGE of the
                // workspace, close the TAB through the normal flow.
                let ev = match self.core.workspace_of(&tab) {
                    Some(ws) if self.core.model().tabs(&ws).len() <= 1 => TabBarEvent::CloseWorkspace(ws),
                    _ => TabBarEvent::CloseTab(tab),
                };
                self.bar_event(ev, window, cx)
            }
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
        }
    }

    /// Focus `block`, activating its tab (and scrolling it into view if virtualized) first.
    pub(crate) fn focus_block(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.core.ensure_block_loaded(block)
            && self.core.active_tab_id().as_ref() != Some(&tab)
        {
            if let Some(ws) = self.core.workspace_of(&tab)
                && self.core.model().active_id() != Some(&ws)
                && let Err(e) = self.core.model_mut().activate(&ws)
            {
                tracing::warn!(error = %e, "activate workspace for focus");
            }
            if let Err(e) = self.core.model_mut().activate_tab(&tab) {
                tracing::warn!(error = %e, "activate tab for focus");
            }
        }
        // If the active tab is virtualized, scroll `block` into the visible window before mounting.
        if let Some((tab, p)) = self.core.active_panes() {
            let tiled = p.layout.blocks();
            if p.layout.magnified.is_none() && tiled.len() > self.scale.max_visible_tiles {
                let (w, h) = self.effective_canvas_size(window);
                let area = pane_area(w, h, &self.tokens);
                let cur = self.canvas_scroll_y.get(&tab).copied().unwrap_or(0.0);
                if let Some(next_scroll) = render::virtual_scroll_into_view(
                    &tiled,
                    block,
                    area,
                    self.tokens.geometry.pane_gap,
                    &self.scale,
                    cur,
                ) {
                    self.canvas_scroll_y.insert(tab, next_scroll);
                }
            }
        }
        if self.core.focused().as_ref() == Some(block) && self.focused_view.as_ref() == Some(block) {
            // Already the hot block; just take keyboard focus back (e.g. from a rename).
            if let Some(v) = self.shared.view(block) {
                let handle = v.focus_handle(cx);
                if !handle.is_focused(window) {
                    window.focus(&handle);
                }
            }
            return;
        }
        if let Err(e) = self.core.focus(block) {
            tracing::debug!(error = %e, "focus request for unknown block");
        }
        self.after_change(window, cx);
    }

    /// Open a block of `kind` (rail items, `Cmd+E`). Single-instance kinds focus an
    /// existing pane in the active tab instead of opening a second one.
    pub(crate) fn open_kind(
        &mut self,
        kind: &str,
        file: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind != view_kind::TERM
            && let Some((_, p)) = self.core.active_panes()
            && let Some(existing) = p
                .mounted_blocks()
                .into_iter()
                .find(|b| p.specs.get(b).is_some_and(|s| s.view == kind))
        {
            return self.focus_block(&existing, window, cx);
        }
        let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), kind);
        if let Some(f) = file.filter(|f| f != zenterm_config::HOT_CWD) {
            spec.cwd = Some(f);
        }
        self.place_spec(spec, window, cx);
    }

    /// Open `spec` with no explicit target (WaveTerm grid fill, V13 §2.2): a new column while
    /// the row has fewer than five, then rows. The new pane takes focus.
    fn place_spec(&mut self, mut spec: BlockSpec, window: &mut Window, cx: &mut Context<Self>) {
        self.resolve_spec_cwd(&mut spec);
        let Some(tab) = self.core.active_tab_id() else {
            return;
        };
        if let Err(e) = self.core.place_block(&tab, spec) {
            self.toast(ToastKind::Error, format!("{e:#}"), cx);
        }
        self.after_change(window, cx);
    }

    /// A missing cwd resolves through the hot-CWD chain (DEC-05).
    fn resolve_spec_cwd(&self, spec: &mut BlockSpec) {
        if spec.cwd.is_none() {
            let hot = self.core.bus().resolve();
            if spec.connection.is_local() {
                spec.connection = hot.connection;
                spec.cwd = Some(hot.cwd);
            } else if spec.connection == hot.connection {
                spec.cwd = Some(hot.cwd);
            }
        }
    }

    /// `Shift+Cmd+E`, View ▸ Balance Panes, double-click on a divider: equal panes in the chain
    /// of split `node` (`None`: every row and column of the active PAGE).
    pub(crate) fn balance_panes(
        &mut self,
        node: Option<zenterm_layout::NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = self.core.balance(node) {
            tracing::debug!(error = %e, "nothing to balance");
        }
        self.after_change(window, cx);
    }

    /// Open `spec` at `placement`. A missing cwd resolves through the hot-CWD chain (DEC-05):
    /// a local spec opens at the hot location (connection included); a spec bound to a
    /// remote connection keeps it, taking the hot cwd only when it is on that connection.
    pub(crate) fn open_spec(
        &mut self,
        mut spec: BlockSpec,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if spec.view == SETTINGS_KIND && !spec.meta.contains_key(SettingsContext::META_KEY) {
            let ctx = self.settings_context(None);
            spec.meta.insert(SettingsContext::META_KEY.into(), ctx.to_json());
        }
        self.resolve_spec_cwd(&mut spec);
        let tab = if placement == Placement::NewTab {
            let Some(ws) = self.core.model().active_id().cloned() else {
                return;
            };
            match self.core.model_mut().new_term_tab(&ws) {
                Ok(t) => {
                    if let Err(e) = self.core.refresh() {
                        return self.toast(ToastKind::Error, format!("{e:#}"), cx);
                    }
                    Some(t)
                }
                Err(e) => return self.toast(ToastKind::Error, format!("{e:#}"), cx),
            }
        } else {
            self.core.active_tab_id()
        };
        let Some(tab) = tab else { return };
        let placement = if placement == Placement::NewTab {
            Placement::ReplaceFocused
        } else {
            placement
        };
        if let Err(e) = self.core.add_block(&tab, spec, placement) {
            self.toast(ToastKind::Error, format!("{e:#}"), cx);
        }
        self.after_change(window, cx);
    }

    /// A rail launcher was clicked.
    pub(crate) fn activate_rail_item(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.rail_items.get(ix).cloned() else {
            return;
        };
        if item.view == SETTINGS_KIND {
            return self.open_settings(None, window, cx);
        }
        self.open_kind(&item.view, item.file, window, cx);
    }

    /// Promote the overlay into the tree.
    pub(crate) fn pin_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.promote_ephemeral() {
            tracing::debug!(error = %e, "no overlay to pin");
        }
        self.after_change(window, cx);
    }

    // ----- v1.8.4 pane pin, minimize/restore, pinned-first optimize & Call for Grid ------

    /// Toggle AGY-style pin on a tiled pane (`CHR-026`, `DEC-20`).
    pub fn toggle_pane_pin(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.toggle_block_pin(block) {
            self.toast(ToastKind::Error, format!("{e:#}"), cx);
            return;
        }
        self.after_change(window, cx);
    }

    /// Minimize a visible pane into the active PAGE's bottom dock with zero PTY restart (`CHR-026`).
    pub fn minimize_pane(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.core.minimize_block(block) {
            self.toast(ToastKind::Error, format!("{e:#}"), cx);
            return;
        }
        self.after_change(window, cx);
    }

    /// Archive a pane into the dedicated `Archived` TAB's minimized space (matching its origin
    /// category PAGE) so clicking Restore later sends it straight back to its origin TAB/PAGE.
    pub fn archive_pane(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        match self.core.archive_block(block) {
            Ok(outcome) => {
                self.toast(
                    ToastKind::Info,
                    format!(
                        "Archived '{}' → Archived / {}",
                        outcome.block_title, outcome.origin_workspace_alias
                    ),
                    cx,
                );
                self.after_change(window, cx);
            }
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
        }
    }

    /// Restore a minimized pane from the PAGE dock back into the split tree (`CHR-026`),
    /// or — when it carries `archive:origin_*` metadata inside the `Archived` TAB — restore
    /// the archived session (and its `/btw` siblings) directly back to its original TAB/PAGE.
    pub fn restore_pane(&mut self, block: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        match self.core.restore_archived_block(block) {
            Ok(Some(outcome)) => {
                self.toast(
                    ToastKind::Info,
                    format!(
                        "Restored '{}' ({} grid{}) → {}",
                        outcome.dest_tab_title,
                        outcome.restored_count,
                        if outcome.restored_count == 1 { "" } else { "s" },
                        outcome.dest_workspace_alias,
                    ),
                    cx,
                );
                self.after_change(window, cx);
                return;
            }
            Ok(None) => {}
            Err(e) => {
                self.toast(ToastKind::Error, format!("{e:#}"), cx);
                return;
            }
        }
        if let Err(e) = self.core.restore_block(block) {
            self.toast(ToastKind::Error, format!("{e:#}"), cx);
            return;
        }
        self.after_change(window, cx);
    }

    /// Restore every minimized pane in the active PAGE (`CHR-026`).
    pub fn restore_all_minimized(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.core.active_tab_id() else {
            return;
        };
        let mins = self.core.minimized_blocks(&tab);
        for b in mins {
            if let Err(e) = self.core.restore_block(&b) {
                self.toast(ToastKind::Error, format!("{e:#}"), cx);
                break;
            }
        }
        self.after_change(window, cx);
    }

    /// One-click pinned-first Bento grid optimization of all visible (non-minimized) panes
    /// on the active PAGE (`CHR-026`, `DEC-21`).
    pub fn optimize_active_page_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let op = LayoutControl::Optimize {
            min_cols: 40,
            min_rows: 12,
            target_aspect: 1.6,
            rows: None,
            cols: None,
        };
        match self.exec_layout_op(None, op, window, cx) {
            Ok(resp) => {
                if let (Some(r), Some(c)) = (
                    resp.get("rows").and_then(serde_json::Value::as_u64),
                    resp.get("cols").and_then(serde_json::Value::as_u64),
                ) {
                    self.toast(
                        ToastKind::Info,
                        format!("Optimized layout to {r}×{c} (pinned first)"),
                        cx,
                    );
                }
            }
            Err(e) => self.toast(ToastKind::Info, e.to_string(), cx),
        }
    }

    /// Open or close the right-sidebar `Call for Grid` (`#N`) drawer (`CHR-026`, `DEC-22`).
    pub fn toggle_call_grid_drawer(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.call_grid.is_some() {
            self.call_grid = None;
        } else {
            let entries = self.core.list_all_grids();
            self.palette = None;
            self.open_picker = false;
            self.context_menu = None;
            self.call_grid = Some(CallGridDrawerState {
                query: String::new(),
                selected: 0,
                entries,
            });
        }
        cx.notify();
    }

    /// Open the right-sidebar `Call for Grid` drawer (`CHR-026`).
    pub fn open_call_grid_drawer(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.core.list_all_grids();
        self.palette = None;
        self.open_picker = false;
        self.context_menu = None;
        self.call_grid = Some(CallGridDrawerState {
            query: String::new(),
            selected: 0,
            entries,
        });
        cx.notify();
    }

    /// Current query text of the `Call for Grid` drawer, if open.
    pub fn call_grid_query(&self) -> Option<&str> {
        self.call_grid.as_ref().map(|c| c.query.as_str())
    }

    /// Summon grid `#grid_num` into the active PAGE without restarting its PTY (`CHR-026`).
    pub fn call_grid_by_num(&mut self, grid_num: u32, window: &mut Window, cx: &mut Context<Self>) {
        match self.exec_call_grid(grid_num, window, cx) {
            Ok(resp) => {
                let moved = resp
                    .get("moved")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let restored = resp
                    .get("restored_from_minimized")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let msg = if moved {
                    format!("Moved grid #{grid_num} to current PAGE")
                } else if restored {
                    format!("Restored grid #{grid_num} in current PAGE")
                } else {
                    format!("Focused grid #{grid_num}")
                };
                self.toast(ToastKind::Success, msg, cx);
            }
            Err(e) => self.toast(ToastKind::Error, e.to_string(), cx),
        }
    }

    /// Open right-click context menu on a Pane (Grid) header.
    pub(crate) fn open_pane_context_menu(
        &mut self,
        block_id: BlockId,
        grid_num: Option<u32>,
        x: f32,
        y: f32,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        self.pane_context_menu = Some(PaneContextMenu {
            block_id,
            grid_num,
            x,
            y,
        });
        cx.notify();
    }

    /// Export (copy) a Grid's ID (`#N` or full `blk-...`) to the system clipboard.
    pub(crate) fn copy_grid_id(
        &mut self,
        block_id: &BlockId,
        grid_num: Option<u32>,
        copy_block_id: bool,
        cx: &mut Context<Self>,
    ) {
        let text = if copy_block_id {
            block_id.as_str().to_owned()
        } else if let Some(n) = grid_num {
            format!("#{n}")
        } else {
            block_id.as_str().to_owned()
        };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        self.toast(ToastKind::Success, format!("Copied Grid ID: {text}"), cx);
    }

    /// Export (copy) a Layer-2 PAGE's ID (`tab-...`) to the system clipboard.
    pub(crate) fn copy_page_id(&mut self, tab_id: &TabId, cx: &mut Context<Self>) {
        let text = tab_id.as_str().to_owned();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
        self.toast(ToastKind::Success, format!("Copied PAGE ID: {text}"), cx);
    }

    /// Open the floating Import Grid ID / Import PAGE ID modal, auto-prefilling from clipboard
    /// when the clipboard already contains a matching ID format.
    pub(crate) fn open_import_modal(&mut self, target: ImportTarget, cx: &mut Context<Self>) {
        self.context_menu = None;
        self.pane_context_menu = None;
        self.call_grid = None;
        self.palette = None;
        let prefill = zenterm_view_api::clipboard::read_clipboard_text(cx)
            .and_then(|raw| {
                let s = raw.lines().next().unwrap_or("").trim().to_owned();
                if s.is_empty() || s.len() > 128 {
                    return None;
                }
                let ok = match &target {
                    ImportTarget::GridIntoPage { .. } => {
                        s.starts_with("blk-")
                            || s.strip_prefix('#').unwrap_or(&s).parse::<u32>().is_ok()
                    }
                    ImportTarget::PageIntoTab { .. } => s.starts_with("tab-"),
                };
                ok.then_some(s)
            })
            .unwrap_or_default();
        self.import_modal = Some(ImportIdModalState {
            target,
            query: prefill,
        });
        cx.notify();
    }

    /// Paste from system clipboard into the open Import ID modal.
    pub(crate) fn paste_into_import_modal(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = zenterm_view_api::clipboard::read_clipboard_text(cx)
            && let Some(m) = &mut self.import_modal
        {
            let clean: String = text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .filter(|c| !c.is_control())
                .collect();
            if !clean.trim().is_empty() {
                m.query = clean.trim().to_owned();
                cx.notify();
            }
        }
    }

    /// Submit the Import Grid ID / Import PAGE ID modal.
    pub(crate) fn submit_import_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.import_modal.take() else {
            return;
        };
        let query = modal.query.trim().to_owned();
        if query.is_empty() {
            self.toast(ToastKind::Error, "Please enter or paste an ID first.".into(), cx);
            cx.notify();
            return;
        }
        match modal.target {
            ImportTarget::GridIntoPage { tab_id, tab_title } => {
                match self.core.move_grid_to_tab(&query, &tab_id) {
                    Ok(out) => {
                        if let Some(ws) = self.core.workspace_of(&tab_id) {
                            let _ = self.core.model_mut().activate(&ws);
                        }
                        let _ = self.core.model_mut().activate_tab(&tab_id);
                        self.after_change(window, cx);
                        let label = if out.grid_num > 0 {
                            format!("#{}", out.grid_num)
                        } else {
                            out.block_id.as_str().to_owned()
                        };
                        let msg = if out.moved {
                            format!("Imported Grid {label} → {tab_title}")
                        } else {
                            format!("Grid {label} is already in {tab_title}")
                        };
                        self.toast(ToastKind::Success, msg, cx);
                    }
                    Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
                }
            }
            ImportTarget::PageIntoTab { workspace_id, .. } => {
                self.move_page_to_workspace_str(&query, &workspace_id, window, cx);
            }
        }
    }

    /// Move a Layer-2 PAGE (`tab_ref`) into another Layer-1 TAB (`dest_ws`) with zero PTY restart.
    pub(crate) fn move_page_to_workspace_str(
        &mut self,
        tab_ref: &str,
        dest_ws: &zenterm_view_api::WorkspaceId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dest_name = self
            .core
            .model()
            .workspaces()
            .into_iter()
            .find(|w| &w.id == dest_ws)
            .map(|w| w.display_name().to_owned())
            .unwrap_or_else(|| dest_ws.as_str().to_owned());
        match self.core.move_page_to_workspace(tab_ref, dest_ws) {
            Ok(out) => {
                self.after_change(window, cx);
                let msg = if out.moved {
                    format!("Moved PAGE \"{}\" → {dest_name}", out.title)
                } else {
                    format!("PAGE \"{}\" is already in {dest_name}", out.title)
                };
                self.toast(ToastKind::Success, msg, cx);
            }
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
        }
    }

    /// Synchronously apply a [`PaneOp`] (pin / unpin / minimize / restore) (`CHR-026`).
    pub fn exec_pane_op(
        &mut self,
        op: PaneOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        match op {
            PaneOp::TogglePin { block_id } => {
                let pinned = self
                    .core
                    .toggle_block_pin(&block_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let grid_num = self.core.block_grid_num(&block_id);
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": block_id.as_str(),
                    "grid_num": grid_num,
                    "pinned": pinned,
                }))
            }
            PaneOp::SetPinned { block_id, pinned } => {
                let pinned = self
                    .core
                    .set_block_pinned(&block_id, pinned)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let grid_num = self.core.block_grid_num(&block_id);
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": block_id.as_str(),
                    "grid_num": grid_num,
                    "pinned": pinned,
                }))
            }
            PaneOp::Minimize { block_id } => {
                let tab = self
                    .core
                    .minimize_block(&block_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let grid_num = self.core.block_grid_num(&block_id);
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": block_id.as_str(),
                    "tab_id": tab.as_str(),
                    "grid_num": grid_num,
                    "minimized": true,
                }))
            }
            PaneOp::Restore { block_id } => {
                if let Some(outcome) = self
                    .core
                    .restore_archived_block(&block_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?
                {
                    let grid_num = self.core.block_grid_num(&outcome.primary_block);
                    self.after_change(window, cx);
                    return Ok(serde_json::json!({
                        "ok": true,
                        "block_id": outcome.primary_block.as_str(),
                        "workspace_id": outcome.dest_workspace_id.as_str(),
                        "workspace": outcome.dest_workspace_alias,
                        "tab_id": outcome.dest_tab_id.as_str(),
                        "tab_title": outcome.dest_tab_title,
                        "restored_count": outcome.restored_count,
                        "grid_num": grid_num,
                        "minimized": false,
                        "restored_from_archive": true,
                    }));
                }
                let tab = self
                    .core
                    .restore_block(&block_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let grid_num = self.core.block_grid_num(&block_id);
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": block_id.as_str(),
                    "tab_id": tab.as_str(),
                    "grid_num": grid_num,
                    "minimized": false,
                }))
            }
            PaneOp::Archive { block_id } => {
                let outcome = self
                    .core
                    .archive_block(&block_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let grid_num = self.core.block_grid_num(&block_id);
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": outcome.block_id.as_str(),
                    "archive_workspace_id": outcome.archive_workspace_id.as_str(),
                    "archive_tab_id": outcome.archive_tab_id.as_str(),
                    "archive_tab_title": outcome.archive_tab_title,
                    "origin_workspace": outcome.origin_workspace_alias,
                    "origin_tab_title": outcome.origin_tab_title,
                    "closed_empty_source_tab": outcome.closed_empty_source_tab,
                    "grid_num": grid_num,
                    "archived": true,
                }))
            }
            PaneOp::OpenBtw {
                parent_conv_id,
                btw_conv_id,
                title,
                argv,
                cwd,
                source_block,
            } => {
                let outcome = self
                    .core
                    .open_agy_btw_pane(
                        &parent_conv_id,
                        &btw_conv_id,
                        title,
                        argv,
                        cwd,
                        source_block,
                    )
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "created": outcome.created,
                    "block_id": outcome.block_id.as_str(),
                    "workspace_id": outcome.workspace_id.as_str(),
                    "tab_id": outcome.tab_id.as_str(),
                    "tab_title": outcome.tab_title,
                    "grid_num": outcome.grid_num,
                    "btw_count": outcome.btw_count,
                }))
            }
        }
    }

    /// Synchronously apply a [`WorkspaceControl`] operation (pin / unpin / push to back) (`CHR-026`).
    pub fn exec_workspace_op(
        &mut self,
        op: WorkspaceControl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        let resolve_ws = |this: &Self, needle: &str| -> Result<zenterm_view_api::WorkspaceId, HostError> {
            this.core
                .model()
                .workspaces()
                .into_iter()
                .find(|w| w.id.as_str() == needle || w.display_name().eq_ignore_ascii_case(needle))
                .map(|w| w.id)
                .ok_or_else(|| HostError::Other(format!("no such workspace: {needle}")))
        };
        match op {
            WorkspaceControl::Pin {
                workspace_id,
                pinned,
            } => {
                let ws_id = resolve_ws(self, workspace_id.as_str())?;
                self.core
                    .model_mut()
                    .pin_workspace(&ws_id, pinned)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "workspace_id": ws_id.as_str(),
                    "pinned": pinned,
                }))
            }
            WorkspaceControl::SendToBack { workspace_id } => {
                let ws_id = resolve_ws(self, workspace_id.as_str())?;
                self.core
                    .model_mut()
                    .send_workspace_to_back(&ws_id)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "workspace_id": ws_id.as_str(),
                    "pinned": false,
                }))
            }
        }
    }

    /// Synchronously summon grid `#grid_num` into the active PAGE with zero PTY restart (`CHR-026`).
    pub fn exec_call_grid(
        &mut self,
        grid_num: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        let outcome = self
            .core
            .call_grid_to_active_page(grid_num)
            .map_err(|e| HostError::Other(format!("{e:#}")))?;
        self.after_change(window, cx);
        Ok(serde_json::json!({
            "ok": true,
            "grid_num": outcome.grid_num,
            "block_id": outcome.block_id.as_str(),
            "from_tab": outcome.from_tab.as_str(),
            "to_tab": outcome.to_tab.as_str(),
            "moved": outcome.moved,
            "restored_from_minimized": outcome.restored_from_minimized,
        }))
    }

    // ----- agentic layout CRUD & live geometry queries (`V14` §2.3) ----------------------

    /// Effective pane canvas rect and estimated cell size for layout optimization/queries.
    fn active_canvas_area(&self, window: &Window) -> (Rect, (f32, f32)) {
        let (w, h) = self.canvas_size(window);
        let area = pane_area(w.max(320.0), h.max(200.0), &self.tokens);
        let mono_size = self.tokens.typography.mono_size;
        let line_h = (mono_size * self.tokens.typography.mono_line_height)
            .round()
            .max(8.0);
        let cell_w = (mono_size * 0.6).max(4.0);
        (area, (cell_w, line_h))
    }

    /// Synchronously open one block with optional `target_block`, `tab_id`, and `tab_title`.
    #[allow(clippy::too_many_arguments)]
    pub fn exec_open_block(
        &mut self,
        mut spec: BlockSpec,
        placement: Placement,
        target_block: Option<BlockId>,
        tab_id: Option<TabId>,
        tab_title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(BlockId, TabId), HostError> {
        if spec.view == SETTINGS_KIND && !spec.meta.contains_key(SettingsContext::META_KEY) {
            let ctx = self.settings_context(None);
            spec.meta.insert(SettingsContext::META_KEY.into(), ctx.to_json());
        }
        self.resolve_spec_cwd(&mut spec);
        let block_id = spec.block_id.clone();

        let (tab, eff_placement, eff_target) = if placement == Placement::NewTab {
            let ws = self
                .core
                .model()
                .active_id()
                .cloned()
                .ok_or_else(|| HostError::Other("no active workspace".into()))?;
            let tab = self
                .core
                .model_mut()
                .new_term_tab(&ws)
                .map_err(|e| HostError::Other(format!("{e:#}")))?;
            if let Some(title) = tab_title.as_deref() {
                let _ = self.core.model_mut().rename_tab(&tab, title);
            }
            self.core
                .refresh()
                .map_err(|e| HostError::Other(format!("{e:#}")))?;
            (tab, Placement::ReplaceFocused, None)
        } else {
            let tab = if let Some(tid) = tab_id {
                if self
                    .core
                    .ensure_tab_by_id(&tid)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?
                    .is_none()
                {
                    return Err(HostError::Other(format!("unknown tab {tid}")));
                }
                tid
            } else if let Some(ref tb) = target_block {
                self.core
                    .ensure_block_loaded(tb)
                    .ok_or_else(|| HostError::NoSuchBlock(tb.clone()))?
            } else {
                self.core
                    .active_tab_id()
                    .ok_or_else(|| HostError::Other("no active tab".into()))?
            };
            (tab, placement, target_block)
        };

        self.core
            .add_block_targeted(&tab, spec, eff_placement, eff_target.as_ref())
            .map_err(|e| HostError::Other(format!("{e:#}")))?;
        self.after_change(window, cx);
        Ok((block_id, tab))
    }

    /// Synchronously open up to `rows × cols` blocks atomically in a balanced bento grid.
    /// When `rows` or `cols` is `None`, selects optimal dimensions via `optimize_grid_dims`.
    #[allow(clippy::too_many_arguments)]
    pub fn exec_open_grid(
        &mut self,
        rows: Option<u8>,
        cols: Option<u8>,
        mut specs: Vec<BlockSpec>,
        new_tab: bool,
        tab_title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        if specs.is_empty() {
            return Err(HostError::Refused("grid requires at least one block spec".into()));
        }
        for spec in &mut specs {
            self.resolve_spec_cwd(spec);
        }
        let (area, cell_px) = self.active_canvas_area(window);
        let (r, c) = match (rows, cols) {
            (Some(r), Some(c)) => (r, c),
            _ => {
                let plan = optimize_grid_dims(
                    specs.len(),
                    (area.w, area.h),
                    cell_px,
                    GridOptions {
                        gap_px: self.tokens.geometry.pane_gap,
                        header_px: self.tokens.geometry.pane_header_height,
                        rows,
                        cols,
                        ..GridOptions::default()
                    },
                );
                (plan.rows, plan.cols)
            }
        };

        let tab = if new_tab {
            let ws = self
                .core
                .model()
                .active_id()
                .cloned()
                .ok_or_else(|| HostError::Other("no active workspace".into()))?;
            let tab = self
                .core
                .model_mut()
                .new_term_tab(&ws)
                .map_err(|e| HostError::Other(format!("{e:#}")))?;
            if let Some(title) = tab_title.as_deref() {
                let _ = self.core.model_mut().rename_tab(&tab, title);
            }
            self.core
                .refresh()
                .map_err(|e| HostError::Other(format!("{e:#}")))?;
            tab
        } else {
            self.core
                .active_tab_id()
                .ok_or_else(|| HostError::Other("no active tab".into()))?
        };

        let block_ids = self
            .core
            .open_grid(&tab, r, c, specs, new_tab)
            .map_err(|e| HostError::Other(format!("{e:#}")))?;
        self.after_change(window, cx);
        let layout = self.query_layout_tree(Some(&tab), window, cx)?;
        Ok(serde_json::json!({
            "ok": true,
            "tab_id": tab.as_str(),
            "rows": r,
            "cols": c,
            "block_ids": block_ids.iter().map(BlockId::as_str).collect::<Vec<_>>(),
            "layout": layout.get("layout").cloned().unwrap_or(serde_json::Value::Null),
        }))
    }

    /// Synchronously apply a [`LayoutControl`] operation without restarting any live blocks.
    pub fn exec_layout_op(
        &mut self,
        tab_id: Option<TabId>,
        op: LayoutControl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        let tab = match tab_id {
            Some(t) => {
                let _ = self.core.ensure_tab_by_id(&t);
                t
            }
            None => match &op {
                LayoutControl::Move { block, .. } => self
                    .core
                    .ensure_block_loaded(block)
                    .ok_or_else(|| HostError::NoSuchBlock(block.clone()))?,
                LayoutControl::Swap { a, .. } => self
                    .core
                    .ensure_block_loaded(a)
                    .ok_or_else(|| HostError::NoSuchBlock(a.clone()))?,
                LayoutControl::Resize {
                    target: zenterm_view_api::ResizeTarget::Block(b),
                    ..
                } => self
                    .core
                    .ensure_block_loaded(b)
                    .ok_or_else(|| HostError::NoSuchBlock(b.clone()))?,
                _ => self
                    .core
                    .active_tab_id()
                    .ok_or_else(|| HostError::Other("no active tab".into()))?,
            },
        };
        let (area, cell_px) = self.active_canvas_area(window);
        let gap = self.tokens.geometry.pane_gap;
        let header_px = self.tokens.geometry.pane_header_height;
        let dims = self
            .core
            .apply_layout_op(&tab, &op, area, gap, header_px, cell_px)
            .map_err(|e| HostError::Other(format!("{e:#}")))?;
        self.after_change(window, cx);
        let tree = self.query_layout_tree(Some(&tab), window, cx)?;
        let mut resp = serde_json::json!({
            "ok": true,
            "tab_id": tab.as_str(),
            "layout": tree.get("layout").cloned().unwrap_or(serde_json::Value::Null),
        });
        if let Some((r, c)) = dims
            && let Some(obj) = resp.as_object_mut()
        {
            obj.insert("rows".into(), serde_json::json!(r));
            obj.insert("cols".into(), serde_json::json!(c));
        }
        Ok(resp)
    }

    /// Synchronously create, switch, or close a Layer-2 tab.
    pub fn exec_tab_op(
        &mut self,
        op: TabControl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        match op {
            TabControl::New { title, cwd } => {
                let ws = self
                    .core
                    .model()
                    .active_id()
                    .cloned()
                    .ok_or_else(|| HostError::Other("no active workspace".into()))?;
                let tab = self
                    .core
                    .model_mut()
                    .new_term_tab(&ws)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                if let Some(t) = title.as_deref() {
                    let _ = self.core.model_mut().rename_tab(&tab, t);
                }
                self.core
                    .refresh()
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                let block_id = self.core.panes(&tab).and_then(|p| p.layout.focused().cloned());
                if let (Some(b), Some(dir)) = (block_id.as_ref(), cwd.as_deref()) {
                    let _ = self.core.note_cwd(b, dir);
                }
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "tab_id": tab.as_str(),
                    "block_id": block_id.as_ref().map(BlockId::as_str),
                }))
            }
            TabControl::Focus { tab_id } => {
                let needle = tab_id.as_str();
                let found = self
                    .core
                    .model()
                    .workspaces()
                    .into_iter()
                    .find_map(|w| {
                        self.core
                            .model()
                            .tabs(&w.id)
                            .into_iter()
                            .find(|t| t.id.as_str() == needle || t.title.eq_ignore_ascii_case(needle))
                            .map(|t| (w.id, t.id))
                    })
                    .ok_or_else(|| HostError::Other(format!("no such tab: {needle}")))?;
                if self.core.model().active_id() != Some(&found.0) {
                    self.core
                        .model_mut()
                        .activate(&found.0)
                        .map_err(|e| HostError::Other(format!("{e:#}")))?;
                }
                self.core
                    .model_mut()
                    .activate_tab(&found.1)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({ "ok": true, "tab_id": found.1.as_str() }))
            }
            TabControl::Close { tab_id } => {
                match self
                    .core
                    .model_mut()
                    .close_tab(&tab_id, false)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?
                {
                    TabCloseOutcome::Closed => {
                        self.layer_closed(cx);
                        self.after_change(window, cx);
                        Ok(serde_json::json!({ "ok": true, "tab_id": tab_id.as_str(), "closed": true }))
                    }
                    TabCloseOutcome::RefusedMain => Err(HostError::Refused(
                        "cannot close the last page of a workspace".into(),
                    )),
                    TabCloseOutcome::RefusedDirty { changed_files } => Err(HostError::Refused(format!(
                        "refusing to close dirty worktree ({changed_files} changed files)"
                    ))),
                }
            }
            TabControl::Pin { tab_id, pinned } => {
                let needle = tab_id.as_str();
                let found = self
                    .core
                    .model()
                    .workspaces()
                    .into_iter()
                    .find_map(|w| {
                        self.core
                            .model()
                            .tabs(&w.id)
                            .into_iter()
                            .find(|t| t.id.as_str() == needle || t.title.eq_ignore_ascii_case(needle))
                            .map(|t| t.id)
                    })
                    .ok_or_else(|| HostError::Other(format!("no such tab: {needle}")))?;
                self.core
                    .model_mut()
                    .pin_tab(&found, pinned)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "tab_id": found.as_str(),
                    "pinned": pinned,
                }))
            }
            TabControl::SendToBack { tab_id } => {
                let needle = tab_id.as_str();
                let found = self
                    .core
                    .model()
                    .workspaces()
                    .into_iter()
                    .find_map(|w| {
                        self.core
                            .model()
                            .tabs(&w.id)
                            .into_iter()
                            .find(|t| t.id.as_str() == needle || t.title.eq_ignore_ascii_case(needle))
                            .map(|t| t.id)
                    })
                    .ok_or_else(|| HostError::Other(format!("no such tab: {needle}")))?;
                self.core
                    .model_mut()
                    .send_tab_to_back(&found)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?;
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "tab_id": found.as_str(),
                    "pinned": false,
                }))
            }
        }
    }

    /// Synchronously close one block (same layout + store + durable-job reaping path as `⌘W`).
    pub fn exec_close_block(
        &mut self,
        block_id: &BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<serde_json::Value, HostError> {
        if self.core.ensure_block_loaded(block_id).is_none() {
            return Err(HostError::NoSuchBlock(block_id.clone()));
        }
        match self
            .core
            .close_block(block_id)
            .map_err(|e| HostError::Other(format!("{e:#}")))?
        {
            CloseBlock::Closed { tab } => {
                self.after_change(window, cx);
                Ok(serde_json::json!({
                    "ok": true,
                    "block_id": block_id.as_str(),
                    "tab_id": tab.as_str(),
                    "status": "closed",
                }))
            }
            CloseBlock::LastBlock { tab } => {
                let is_sole_page = self
                    .core
                    .workspace_of(&tab)
                    .is_some_and(|ws| self.core.model().tabs(&ws).len() <= 1);
                if is_sole_page {
                    return Err(HostError::Refused(format!(
                        "cannot close the last block {block_id} of the sole remaining page"
                    )));
                }
                match self
                    .core
                    .model_mut()
                    .close_tab(&tab, false)
                    .map_err(|e| HostError::Other(format!("{e:#}")))?
                {
                    TabCloseOutcome::Closed => {
                        self.layer_closed(cx);
                        self.after_change(window, cx);
                        Ok(serde_json::json!({
                            "ok": true,
                            "block_id": block_id.as_str(),
                            "tab_id": tab.as_str(),
                            "status": "tab_closed",
                        }))
                    }
                    TabCloseOutcome::RefusedMain => Err(HostError::Refused(
                        "cannot close the last page of a workspace".into(),
                    )),
                    TabCloseOutcome::RefusedDirty { changed_files } => Err(HostError::Refused(format!(
                        "refusing to close dirty worktree ({changed_files} changed files)"
                    ))),
                }
            }
        }
    }

    /// Live list of blocks across workspaces/tabs with computed pixel rects, terminal `cols×rows`,
    /// focus state, header title, durable `job_id`, and `alive` status (`V14` §2.2/§2.3).
    pub fn query_blocks(
        &self,
        workspace: Option<&str>,
        tab_filter: Option<&str>,
        view_filter: Option<&str>,
        window: &Window,
        cx: &gpui::App,
    ) -> Vec<serde_json::Value> {
        let (area, _) = self.active_canvas_area(window);
        let gap = self.tokens.geometry.pane_gap;
        let active_tab = self.core.active_tab_id();
        let mut out = Vec::new();
        for ws in self.core.model().workspaces() {
            if workspace.is_some_and(|w| ws.id.as_str() != w) {
                continue;
            }
            for tab in self.core.model().tabs(&ws.id) {
                if tab_filter.is_some_and(|t| tab.id.as_str() != t) {
                    continue;
                }
                let Some(panes) = self.core.panes(&tab.id) else {
                    continue;
                };
                let rects: std::collections::HashMap<BlockId, Rect> =
                    panes.layout.compute_rects(area, gap).into_iter().collect();
                let focused_id = panes.layout.focused().cloned();
                let all_ids = panes
                    .layout
                    .all_blocks()
                    .into_iter()
                    .chain(panes.layout.ephemeral.iter().cloned());
                for block_id in all_ids {
                    let Some(spec) = panes.specs.get(&block_id) else {
                        continue;
                    };
                    if view_filter.is_some_and(|v| spec.view != v) {
                        continue;
                    }
                    let minimized = panes.layout.is_minimized(&block_id);
                    let view = self.shared.view(&block_id);
                    let header = self.shared.header(&block_id, cx);
                    let grid = view
                        .as_ref()
                        .and_then(|v| v.grid_size(cx))
                        .map(|(cols, rows)| serde_json::json!({ "cols": cols, "rows": rows }));
                    let rect = rects
                        .get(&block_id)
                        .map(|r| serde_json::json!({ "x": r.x, "y": r.y, "w": r.w, "h": r.h }));
                    let job_id = view.as_ref().and_then(|v| v.job_id(cx));
                    let alive = view.as_ref().is_none_or(|v| v.is_alive(cx));
                    let focused = !minimized
                        && active_tab.as_ref() == Some(&tab.id)
                        && focused_id.as_ref() == Some(&block_id);
                    let cwd = self
                        .core
                        .bus()
                        .block_state(&block_id)
                        .map(|s| s.cwd)
                        .or_else(|| spec.cwd.clone());
                    out.push(serde_json::json!({
                        "id": block_id.as_str(),
                        "grid_num": spec.grid_num(),
                        "pinned": spec.is_pinned(),
                        "minimized": minimized,
                        "workspace": ws.id.as_str(),
                        "tab": tab.id.as_str(),
                        "view": spec.view,
                        "cwd": cwd,
                        "connection": spec.connection.short_label(),
                        "title": header.as_ref().map(|h| h.title.as_str()),
                        "rect": rect,
                        "grid_size": grid,
                        "focused": focused,
                        "job_id": job_id,
                        "alive": alive,
                    }));
                }
            }
        }
        out
    }

    /// Live split-tree snapshot of `tab_id` (default: active tab) with pixel rects and terminal
    /// `cols×rows` attached to every leaf node (`V14` §2.2/§2.3).
    pub fn query_layout_tree(
        &self,
        tab_id: Option<&TabId>,
        window: &Window,
        cx: &gpui::App,
    ) -> Result<serde_json::Value, HostError> {
        let tab = match tab_id {
            Some(t) => t.clone(),
            None => self
                .core
                .active_tab_id()
                .ok_or_else(|| HostError::Other("no active tab".into()))?,
        };
        let (area, _) = self.active_canvas_area(window);
        let gap = self.tokens.geometry.pane_gap;
        let snap = self
            .core
            .layout_snapshot(&tab, area, gap)
            .map_err(|e| HostError::Other(format!("{e:#}")))?;
        let mut layout_json = serde_json::to_value(&snap)
            .map_err(|e| HostError::Other(format!("serialize layout snapshot: {e}")))?;
        if let Some(root) = layout_json.get_mut("root") {
            enrich_snapshot_node(root, &self.shared, cx);
        }
        Ok(serde_json::json!({
            "ok": true,
            "tab_id": tab.as_str(),
            "viewport": { "x": area.x, "y": area.y, "w": area.w, "h": area.h },
            "layout": layout_json,
        }))
    }

    /// List all Layer-2 tabs in the active workspace (or across all workspaces).
    pub fn query_tabs(&self) -> Vec<serde_json::Value> {
        let active_ws = self.core.model().active_id().cloned();
        let active_tab = self.core.active_tab_id();
        let mut out = Vec::new();
        for ws in self.core.model().workspaces() {
            for tab in self.core.model().tabs(&ws.id) {
                let blocks = self.core.panes(&tab.id).map_or(0, |p| p.layout.blocks().len());
                let minimized = self.core.panes(&tab.id).map_or(0, |p| p.layout.minimized().len());
                out.push(serde_json::json!({
                    "id": tab.id.as_str(),
                    "workspace": ws.id.as_str(),
                    "title": tab.title,
                    "is_main": tab.is_main(),
                    "pinned": tab.is_pinned(),
                    "active": active_ws.as_ref() == Some(&ws.id) && active_tab.as_ref() == Some(&tab.id),
                    "blocks": blocks,
                    "minimized": minimized,
                }));
            }
        }
        out
    }

    // ----- host requests (deferred from ShellHost) ---------------------------------------

    pub(crate) fn handle_request(&mut self, req: HostRequest, window: &mut Window, cx: &mut Context<Self>) {
        match req {
            HostRequest::OpenBlock { spec, placement } => self.open_spec(spec, placement, window, cx),
            HostRequest::OpenBlockTargeted {
                spec,
                placement,
                target_block,
                tab_id,
                tab_title,
            } => {
                if let Err(e) =
                    self.exec_open_block(spec, placement, target_block, tab_id, tab_title, window, cx)
                {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::OpenGrid {
                rows,
                cols,
                specs,
                new_tab,
                tab_title,
            } => {
                if let Err(e) =
                    self.exec_open_grid(Some(rows), Some(cols), specs, new_tab, tab_title, window, cx)
                {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::LayoutOp { tab_id, op } => {
                if let Err(e) = self.exec_layout_op(tab_id, op, window, cx) {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::TabOp { op } => {
                if let Err(e) = self.exec_tab_op(op, window, cx) {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::CloseBlock { block_id } => self.close_block(&block_id, window, cx),
            HostRequest::FocusBlock { block_id } => self.focus_block(&block_id, window, cx),
            HostRequest::SendToBlock { block_id, cmd } => {
                if let Some(v) = self
                    .shared
                    .view(&block_id)
                    .or_else(|| self.ensure_mounted(&block_id, window, cx))
                    && let Err(e) = v.handle_command(cmd, window, cx)
                {
                    self.toast(ToastKind::Warning, e.to_string(), cx);
                }
            }
            HostRequest::HeaderChanged { block_id } => {
                // The settings page saved a layer: the daemon wrote workspace / tab meta, so
                // re-read the model (ENV indicators, and no stale versions on later writes).
                if self.mounted_kind(&block_id) == Some(SETTINGS_KIND) {
                    self.reload_model(window, cx);
                }
                self.sync_bar(cx);
                cx.notify();
            }
            HostRequest::Attention { block_id } => {
                let ws = self
                    .core
                    .tab_of(&block_id)
                    .and_then(|t| self.core.workspace_of(&t));
                if let Some(ws) = ws
                    && (self.core.model().active_id() != Some(&ws) || !window.is_window_active())
                {
                    self.core.model_mut().bump_attention(&ws);
                    self.core.model_mut().drain_events();
                    self.sync_bar(cx);
                }
            }
            HostRequest::Notify(t) => self.toast(t.kind, t.message, cx),
            HostRequest::SetTheme(mode) => self.set_theme(mode, window, cx),
            HostRequest::SetPtyInject(allow) => self.set_pty_inject(allow, cx),
            HostRequest::ConnectHost { host_id, placement } => {
                self.connect_vault_host(&host_id, placement, window, cx)
            }
            HostRequest::QuickConnect { uri, placement } => self.quick_connect(&uri, placement, window, cx),
            HostRequest::OpenDualSftp { left, right } => self.open_dual_sftp(left, right, window, cx),
            HostRequest::SetBroadcast { tab_id, blocks } => self.set_broadcast(tab_id, blocks, window, cx),
            HostRequest::SetBroadcastActiveTab { enabled } => {
                self.set_broadcast_active_tab(enabled, window, cx);
            }
            HostRequest::ToggleBroadcastPane { block_id } => {
                self.toggle_broadcast_pane(&block_id, window, cx);
            }
            HostRequest::BroadcastBytes { source_block, bytes } => {
                self.broadcast_bytes(&source_block, &bytes, window, cx)
            }
            HostRequest::SaveWorkspaceTemplate { name } => self.save_workspace_template(&name, cx),
            HostRequest::OpenWorkspaceTemplate { template_id } => {
                self.open_workspace_template(&template_id, window, cx)
            }
            HostRequest::PaneOp { op } => {
                if let Err(e) = self.exec_pane_op(op, window, cx) {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::WorkspaceOp { op } => {
                if let Err(e) = self.exec_workspace_op(op, window, cx) {
                    self.toast(ToastKind::Error, e.to_string(), cx);
                }
            }
            HostRequest::CallGrid { grid_num } => self.call_grid_by_num(grid_num, window, cx),
        }
    }

    // ----- Termius-replacement palette, auth modal, broadcast & templates (`V15`) --------

    /// Open the Quick Connect / Command Palette (`⇧⌘K`).
    pub fn open_command_palette(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let snap = self
            .vault
            .as_ref()
            .and_then(|v| v.snapshot().ok())
            .unwrap_or_default();
        self.open_picker = false;
        self.palette = Some(crate::palette::PaletteState::new(
            snap,
            self.active_broadcast_count() > 0,
        ));
        cx.notify();
    }

    /// Toggle the Quick Connect / Command Palette (`⇧⌘K`).
    pub fn toggle_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.palette = None;
            cx.notify();
        } else {
            self.open_command_palette(window, cx);
        }
    }

    /// Execute one selected [`crate::palette::PaletteAction`].
    pub(crate) fn execute_palette_action(
        &mut self,
        action: crate::palette::PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        match action {
            crate::palette::PaletteAction::ConnectHost(id) => {
                self.connect_vault_host(&id.to_string(), Placement::SplitRight, window, cx);
            }
            crate::palette::PaletteAction::QuickConnect(uri) => {
                self.quick_connect(&uri, Placement::SplitRight, window, cx);
            }
            crate::palette::PaletteAction::OpenView(kind) => {
                self.open_kind(kind, None, window, cx);
            }
            crate::palette::PaletteAction::OpenFolder => self.pick_folder(window, cx),
            crate::palette::PaletteAction::OpenDualSftp => {
                let hot = self.core.bus().resolve();
                let left = DualSftpTarget::Local {
                    path: self.home.clone(),
                };
                let right = if hot.connection.is_local() {
                    DualSftpTarget::Local { path: Some(hot.cwd) }
                } else {
                    DualSftpTarget::Remote {
                        connection: hot.connection,
                        host_id: None,
                        path: Some(hot.cwd),
                    }
                };
                self.open_dual_sftp(left, right, window, cx);
            }
            crate::palette::PaletteAction::FillSnippet { body, execute } => {
                if let Some(target) = self.core.bus().resolve().block_id
                    && let Some(v) = self.shared.view(&target)
                    && let Err(e) =
                        v.handle_command(BlockCommand::FillSnippet { text: body, execute }, window, cx)
                {
                    self.toast(ToastKind::Warning, e.to_string(), cx);
                }
            }
            crate::palette::PaletteAction::OpenTemplate(id) => {
                self.open_workspace_template(&id.to_string(), window, cx);
            }
            crate::palette::PaletteAction::SaveTemplate(name) => {
                self.save_workspace_template(&name, cx);
            }
            crate::palette::PaletteAction::ToggleBroadcast => {
                self.toggle_broadcast_active_tab(window, cx);
            }
            crate::palette::PaletteAction::OptimizeLayout => {
                self.optimize_active_page_layout(window, cx);
            }
            crate::palette::PaletteAction::CallGridDrawer => {
                self.open_call_grid_drawer(window, cx);
            }
        }
        cx.notify();
    }

    /// Present a strict Interactive Auth / TOFU / Red-Alert MITM Modal (`DEC-12`).
    pub fn present_auth_challenge(
        &mut self,
        challenge: InteractiveChallenge,
        responder: impl FnOnce(InteractiveResponse) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.auth_modal = Some(crate::palette::AuthModalState::new(challenge, responder));
        cx.notify();
    }

    /// Mutable reference to the active interactive auth/TOFU modal (if open).
    pub fn auth_modal_mut(&mut self) -> Option<&mut crate::palette::AuthModalState> {
        self.auth_modal.as_mut()
    }

    /// Current query text of the `⇧⌘K` Quick Connect / Command Palette (if open).
    pub fn palette_query(&self) -> Option<&str> {
        self.palette.as_ref().map(|p| p.query.as_str())
    }

    /// Snapshot of all [`BlockSpec`]s mounted in the currently active tab.
    pub fn active_block_specs(&self) -> Vec<BlockSpec> {
        self.core
            .active_panes()
            .map_or_else(Vec::new, |(_, p)| p.specs.values().cloned().collect())
    }

    /// Resolve an active [`AuthModalState`] via cancel (`submit == false`) or submit (`submit == true`),
    /// honoring strict fail-closed MITM (`can_accept()`) and optional `[x] Save in OS Keychain` (`R2-3`).
    pub(crate) fn resolve_auth_modal(&mut self, submit: bool, cx: &mut Context<Self>) {
        let Some(m) = self.auth_modal.take() else {
            return;
        };
        if !submit || !m.can_accept() {
            m.cancel();
            return;
        }
        if m.save_to_keychain
            && let InteractiveChallenge::Password { host, .. } = &m.challenge
            && let Some(raw_pw) = m.inputs.first().filter(|s| !s.is_empty())
            && let (Some(vault), Some(env)) = (&self.vault, &self.env)
        {
            let secret = zenterm_secrets::SecretString::from(raw_pw.clone());
            if let Ok(vid) = vault.ensure_default_vault().map(|v| v.id)
                && let Ok(snap) = vault.snapshot()
            {
                let mut matched_host = snap
                    .active_hosts()
                    .find(|h| h.protocol == HostProtocol::Ssh && (h.hostname == *host || h.label == *host))
                    .cloned();
                let mut ident = matched_host
                    .as_ref()
                    .and_then(|h| h.identity_id)
                    .and_then(|iid| {
                        snap.identities
                            .iter()
                            .find(|i| i.id == iid && i.auth_kind == zenterm_vault::AuthKind::Password)
                    })
                    .cloned()
                    .unwrap_or_else(|| {
                        let mut id =
                            zenterm_vault::Identity::new(vid, host, zenterm_vault::AuthKind::Password);
                        id.username = matched_host.as_ref().and_then(|h| h.username.clone());
                        id
                    });
                match vault.put_identity_secret(&mut ident, &secret, env.secrets.as_ref()) {
                    Ok(()) => {
                        if let Some(mut h) = matched_host.take() {
                            h.identity_id = Some(ident.id);
                            h.meta.touch();
                            let _ = vault.upsert_host(&h);
                        }
                        self.toast(
                            ToastKind::Info,
                            format!("Saved credentials for {host} in OS Keychain"),
                            cx,
                        );
                    }
                    Err(e) => {
                        self.toast(ToastKind::Error, format!("Keychain save failed: {e}"), cx);
                    }
                }
            }
        }
        m.submit();
    }

    /// Active Broadcast Input pane count for the currently active tab (`0` when OFF).
    pub fn active_broadcast_count(&self) -> usize {
        self.core
            .active_tab_id()
            .and_then(|t| self.broadcast_groups.get(&t))
            .map_or(0, Vec::len)
    }

    /// Toggle Broadcast Input across all terminal panes of the active tab (`V15` §3.3).
    pub fn toggle_broadcast_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_broadcast_count() > 0 {
            self.set_broadcast(None, Vec::new(), window, cx);
            return;
        }
        let Some((tab, panes)) = self.core.active_panes() else {
            return;
        };
        let terms: Vec<BlockId> = panes
            .mounted_blocks()
            .into_iter()
            .filter(|b| panes.specs.get(b).is_some_and(|s| s.view == view_kind::TERM))
            .collect();
        if terms.len() < 2 {
            self.toast(
                ToastKind::Info,
                "Broadcast Input needs at least 2 terminal panes in the active tab.".into(),
                cx,
            );
            return;
        }
        self.set_broadcast(Some(tab), terms, window, cx);
    }

    /// Explicitly enable (all terminal panes) or disable Broadcast Input in the active tab (`R4`).
    pub fn set_broadcast_active_tab(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !enabled {
            self.set_broadcast(None, Vec::new(), window, cx);
            return;
        }
        let Some((tab, panes)) = self.core.active_panes() else {
            return;
        };
        let terms: Vec<BlockId> = panes
            .mounted_blocks()
            .into_iter()
            .filter(|b| panes.specs.get(b).is_some_and(|s| s.view == view_kind::TERM))
            .collect();
        self.set_broadcast(Some(tab), terms, window, cx);
    }

    /// Include or exclude a single terminal pane from its tab's Broadcast Input group (`Y5`).
    pub fn toggle_broadcast_pane(&mut self, block_id: &BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.core.tab_of(block_id) else {
            return;
        };
        let mut group = self.broadcast_groups.get(&tab).cloned().unwrap_or_default();
        if let Some(pos) = group.iter().position(|id| id == block_id) {
            group.remove(pos);
        } else {
            group.push(block_id.clone());
        }
        self.set_broadcast(Some(tab), group, window, cx);
    }

    /// Set or clear the Broadcast Input group for `tab_id` (default: active tab).
    pub fn set_broadcast(
        &mut self,
        tab_id: Option<TabId>,
        blocks: Vec<BlockId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = tab_id.or_else(|| self.core.active_tab_id()) else {
            return;
        };
        let previous = self.broadcast_groups.remove(&tab).unwrap_or_default();
        for old in &previous {
            if !blocks.contains(old)
                && let Some(v) = self.shared.view(old)
            {
                let _ = v.handle_command(
                    BlockCommand::SetBroadcast {
                        active: false,
                        peer_count: 0,
                    },
                    window,
                    cx,
                );
            }
        }
        if blocks.len() >= 2 {
            let peer_count = blocks.len();
            for b in &blocks {
                if let Some(v) = self.shared.view(b) {
                    let _ = v.handle_command(
                        BlockCommand::SetBroadcast {
                            active: true,
                            peer_count,
                        },
                        window,
                        cx,
                    );
                }
            }
            self.broadcast_groups.insert(tab, blocks);
        } else {
            for b in &blocks {
                if let Some(v) = self.shared.view(b) {
                    let _ = v.handle_command(
                        BlockCommand::SetBroadcast {
                            active: false,
                            peer_count: 0,
                        },
                        window,
                        cx,
                    );
                }
            }
        }
        cx.notify();
    }

    /// Forward user-typed bytes from `source_block` to every OTHER pane in its active broadcast group.
    pub fn broadcast_bytes(
        &mut self,
        source_block: &BlockId,
        bytes: &[u8],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.core.tab_of(source_block) else {
            return;
        };
        let Some(peers) = self.broadcast_groups.get(&tab).cloned() else {
            return;
        };
        if !peers.contains(source_block) {
            return;
        }
        for peer in peers {
            if &peer == source_block {
                continue;
            }
            if let Some(v) = self.shared.view(&peer) {
                let _ = v.handle_command(
                    BlockCommand::ReceiveBroadcastBytes {
                        bytes: bytes.to_vec(),
                    },
                    window,
                    cx,
                );
            }
        }
    }

    /// Open a terminal pane connected to a saved Vault host by UUID (`V15` §2.4).
    pub fn connect_vault_host(
        &mut self,
        host_id: &str,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(uuid) = Uuid::parse_str(host_id) else {
            self.toast(ToastKind::Error, format!("Invalid host id: {host_id}"), cx);
            return;
        };
        let Some(vault) = self.vault.clone() else {
            self.toast(ToastKind::Error, "Vault is not initialized.".into(), cx);
            return;
        };
        let snap = match vault.snapshot() {
            Ok(s) => s,
            Err(e) => return self.toast(ToastKind::Error, format!("Vault load failed: {e}"), cx),
        };
        let eff = match resolve_host(&snap, uuid) {
            Ok(e) => e,
            Err(e) => return self.toast(ToastKind::Error, format!("Host resolve failed: {e}"), cx),
        };
        let spec = block_spec_from_effective(&eff, &snap);
        let mut updated = eff.host.clone();
        updated.last_connected_ms = Some(zenterm_vault::now_ms());
        let _ = vault.upsert_host(&updated);
        let title = Some(eff.host.label.clone());
        if let Err(e) = self.exec_open_block(spec, placement, None, None, title, window, cx) {
            self.toast(ToastKind::Error, e.to_string(), cx);
        }
    }

    /// Quick-connect to a URI (`ssh://`, `telnet://`, `serial://`, `mosh://`, `user@host`, or Vault label).
    pub fn quick_connect(
        &mut self,
        uri: &str,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trimmed = uri.trim();
        if let Some(vault) = &self.vault
            && let Ok(snap) = vault.snapshot()
            && let Some(h) = snap
                .active_hosts()
                .find(|h| h.label.eq_ignore_ascii_case(trimmed))
        {
            return self.connect_vault_host(&h.id.to_string(), placement, window, cx);
        }
        let conn = match crate::palette::parse_quick_connect_uri(trimmed) {
            Ok(c) => c,
            Err(e) => {
                self.toast(ToastKind::Error, format!("Invalid connection URI: {e}"), cx);
                return;
            }
        };
        let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
        let title = conn.short_label();
        spec.connection = conn;
        spec.meta
            .insert("term:auto_reconnect".into(), serde_json::json!(true));
        if let Err(e) = self.exec_open_block(spec, placement, None, None, Some(title), window, cx) {
            self.toast(ToastKind::Error, e.to_string(), cx);
        }
    }

    /// Open Dual-Pane SFTP mode in a `files` block (`V15` §2.5, `DEC-10`, `R2-6`).
    pub fn open_dual_sftp(
        &mut self,
        left: DualSftpTarget,
        right: DualSftpTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (left_conn, left_host_id, left_path) = match left {
            DualSftpTarget::Local { path } => (ConnectionRef::Local, None, path),
            DualSftpTarget::Remote {
                connection,
                host_id,
                path,
            } => (connection, host_id, path),
        };
        let (right_conn, right_host_id, right_path) = match right {
            DualSftpTarget::Local { path } => (ConnectionRef::Local, None, path),
            DualSftpTarget::Remote {
                connection,
                host_id,
                path,
            } => (connection, host_id, path),
        };
        let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::FILES);
        spec.connection = right_conn.clone();
        spec.cwd = right_path.clone();
        spec.meta.insert("files:dual".into(), serde_json::json!(true));
        spec.meta
            .insert("files:left_conn".into(), serde_json::json!(left_conn.to_string()));
        spec.meta.insert(
            "files:right_conn".into(),
            serde_json::json!(right_conn.to_string()),
        );
        if let Some(lhid) = left_host_id {
            spec.meta
                .insert("files:left_host_id".into(), serde_json::json!(lhid));
        }
        if let Some(rhid) = right_host_id {
            spec.meta
                .insert("files:right_host_id".into(), serde_json::json!(rhid));
        }
        if let Some(lp) = left_path {
            spec.meta.insert("files:left_path".into(), serde_json::json!(lp));
        }
        if let Some(rp) = right_path {
            spec.meta.insert("files:right_path".into(), serde_json::json!(rp));
        }
        self.place_spec(spec, window, cx);
    }

    /// Snapshot the active tab's layout & pane specs into the Vault as a Workspace Template (`V15` §3.3).
    pub fn save_workspace_template(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(vault) = &self.vault else {
            self.toast(ToastKind::Error, "Vault is not initialized.".into(), cx);
            return;
        };
        let Some((_, panes)) = self.core.active_panes() else {
            return;
        };
        let vault_id = match vault.ensure_default_vault() {
            Ok(v) => v.id,
            Err(e) => return self.toast(ToastKind::Error, format!("Vault error: {e}"), cx),
        };
        let mut pane_specs = Vec::new();
        for bid in panes.mounted_blocks() {
            if let Some(s) = panes.specs.get(&bid) {
                let host_id = s
                    .meta
                    .get("vault:host_id")
                    .and_then(|v| v.as_str())
                    .and_then(|u| Uuid::parse_str(u).ok());
                pane_specs.push(TemplatePaneSpec {
                    view: s.view.clone(),
                    host_id,
                    connection: s.connection.clone(),
                    cwd: s.cwd.clone(),
                    startup_snippet_id: None,
                });
            }
        }
        let layout_json = serde_json::json!({ "pane_count": pane_specs.len() });
        let tpl = WorkspaceTemplate::new(vault_id, name, layout_json, pane_specs);
        match vault.upsert_workspace_template(&tpl) {
            Ok(()) => self.toast(
                ToastKind::Success,
                format!("Saved Workspace Template \"{name}\""),
                cx,
            ),
            Err(e) => self.toast(ToastKind::Error, format!("Save template failed: {e}"), cx),
        }
    }

    /// Re-open a saved Workspace Template in a new tab atomically (`V15` §3.3).
    /// Matches by UUID or case-insensitive template label.
    pub fn open_workspace_template(
        &mut self,
        template_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(vault) = self.vault.clone() else {
            self.toast(ToastKind::Error, "Vault is not initialized.".into(), cx);
            return;
        };
        let snap = match vault.snapshot() {
            Ok(s) => s,
            Err(e) => return self.toast(ToastKind::Error, format!("Vault load failed: {e}"), cx),
        };
        let parsed = Uuid::parse_str(template_id).ok();
        let Some(tpl) = snap
            .active_templates()
            .find(|t| parsed == Some(t.id) || t.label.eq_ignore_ascii_case(template_id))
            .cloned()
        else {
            self.toast(ToastKind::Error, "Workspace template not found.".into(), cx);
            return;
        };
        let mut specs = Vec::new();
        for p in &tpl.panes {
            if let Some(hid) = p.host_id
                && let Ok(eff) = resolve_host(&snap, hid)
            {
                specs.push(block_spec_from_effective(&eff, &snap));
                continue;
            }
            let mut s = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), &p.view);
            s.connection = p.connection.clone();
            s.cwd = p.cwd.clone();
            specs.push(s);
        }
        if specs.is_empty() {
            specs.push(BlockSpec::new(
                BlockId::new(new_id(BlockId::PREFIX)),
                view_kind::TERM,
            ));
        }
        if let Err(e) = self.exec_open_grid(None, None, specs, true, Some(tpl.label), window, cx) {
            self.toast(ToastKind::Error, e.to_string(), cx);
        }
    }

    /// A terminal published new state through the host (already applied to the bus).
    pub(crate) fn on_term_state(&mut self, block: &BlockId, cwd: Option<&str>, cx: &mut Context<Self>) {
        if let Some(cwd) = cwd
            && let Err(e) = self.core.note_cwd(block, cwd)
        {
            tracing::warn!(error = %e, "persisting terminal cwd");
        }
        self.sync_bar(cx);
        cx.notify();
    }

    // ----- settings / layered env -------------------------------------------------------

    /// The TAB / PAGE a settings page edits: the context-menu `target`, else the focused
    /// workspace and tab. A TAB target starts on TAB (with its active tab as PAGE), a PAGE
    /// target on PAGE; without a target the page starts on the focused PAGE.
    fn settings_context(&self, target: Option<&TabHit>) -> SettingsContext {
        let model = self.core.model();
        let (ws, tab, initial) = match target {
            Some(TabHit::Workspace(id)) => {
                let ws = model.workspaces().into_iter().find(|w| &w.id == id);
                let tab = ws.as_ref().and_then(|w| model.active_tab(&w.id));
                (ws, tab, ScopeKind::Tab)
            }
            Some(TabHit::Tab(id)) => {
                let ws = self
                    .core
                    .workspace_of(id)
                    .and_then(|w| model.workspaces().into_iter().find(|x| x.id == w));
                let tab = ws
                    .as_ref()
                    .and_then(|w| model.tabs(&w.id).into_iter().find(|t| &t.id == id));
                (ws, tab, ScopeKind::Page)
            }
            None => {
                let ws = model.active();
                let tab = ws.as_ref().and_then(|w| model.active_tab(&w.id));
                (ws, tab, ScopeKind::Page)
            }
        };
        let initial = match (initial, &ws, &tab) {
            (ScopeKind::Page, _, Some(_)) | (ScopeKind::Tab, Some(_), _) => initial,
            _ => ScopeKind::Global,
        };
        SettingsContext {
            tab: ws.as_ref().map(|w| LayerRef {
                id: w.id.to_string(),
                name: w.display_name().to_string(),
            }),
            page: tab.as_ref().map(|t| LayerRef {
                id: t.id.to_string(),
                name: t.title.clone(),
            }),
            initial,
        }
    }

    /// Open Settings (rail gear, `Cmd+,`, "Environment…") scoped to `target`. An open
    /// settings pane in the active tab is re-scoped and focused instead of duplicated.
    pub(crate) fn open_settings(
        &mut self,
        target: Option<TabHit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        let ctx = self.settings_context(target.as_ref()).to_json();
        let existing = self.core.active_panes().and_then(|(_, p)| {
            p.mounted_blocks()
                .into_iter()
                .find(|b| p.specs.get(b).is_some_and(|s| s.view == SETTINGS_KIND))
        });
        if let Some(block) = existing {
            let mut updates = serde_json::Map::new();
            updates.insert(SettingsContext::META_KEY.into(), ctx);
            if let Err(e) = self.core.merge_meta(&block, &updates) {
                tracing::warn!(error = %e, "re-scoping settings");
            }
            // Remount so the page reads its new scope.
            self.unmount(&block, window, cx);
            self.sync_mounts(window, cx);
            self.focused_view = None;
            return self.focus_block(&block, window, cx);
        }
        let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), SETTINGS_KIND);
        spec.meta.insert(SettingsContext::META_KEY.into(), ctx);
        self.open_spec(spec, Placement::Ephemeral, window, cx);
    }

    /// Re-read workspaces and tabs from the store (another writer, e.g. the daemon's
    /// `env.set`, changed their meta).
    fn reload_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.core.model().store().clone();
        match zenterm_workspace_model::WorkspaceModel::load_with_limits(store, self.model_limits()) {
            Ok(m) => {
                *self.core.model_mut() = m;
                self.after_change(window, cx);
            }
            Err(e) => tracing::warn!(error = %e, "reloading workspaces after an env change"),
        }
    }

    /// A TAB or PAGE closed: run the app's env-secret GC hook off the UI thread.
    fn layer_closed(&self, cx: &mut Context<Self>) {
        if let Some(hook) = self.on_layer_closed.clone() {
            cx.background_executor().spawn(async move { hook() }).detach();
        }
    }

    // ----- drag to split / swap ----------------------------------------------------------

    fn canvas_size(&self, window: &Window) -> (f32, f32) {
        let vp = window.viewport_size();
        (
            (f32::from(vp.width) - rail_width(&self.tokens, self.rail_collapsed)).max(0.0),
            (f32::from(vp.height) - chrome_height(&self.tokens)).max(0.0),
        )
    }

    fn on_root_drag_move(
        &mut self,
        ev: &DragMoveEvent<DraggedPane>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pos = ev.event.position;
        let active_tab = self.core.active_tab_id();
        let target_tab = self
            .tabbar
            .read(cx)
            .l2_tab_at(pos)
            .filter(|t| active_tab.as_ref() != Some(t));
        if target_tab != self.drop_tab {
            self.drop_tab = target_tab.clone();
            if target_tab.is_some() && self.drop.is_some() {
                self.drop = None;
            }
            self.tabbar
                .update(cx, |bar, cx| bar.set_external_l2_drop_target(target_tab, cx));
            cx.notify();
        }
    }

    fn on_root_drop(&mut self, dragged: &DraggedPane, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target_tab) = self.drop_tab.take() else {
            return;
        };
        self.drop = None;
        self.tabbar
            .update(cx, |bar, cx| bar.set_external_l2_drop_target(None, cx));
        let tab_title = self
            .core
            .workspace_of(&target_tab)
            .and_then(|ws| {
                self.core
                    .model()
                    .tabs(&ws)
                    .into_iter()
                    .find(|t| t.id == target_tab)
                    .map(|t| t.title)
            })
            .unwrap_or_else(|| target_tab.as_str().to_owned());
        match self.core.move_grid_to_tab(dragged.block.as_str(), &target_tab) {
            Ok(out) => {
                let _ = self.core.model_mut().activate_tab(&target_tab);
                self.after_change(window, cx);
                let label = if out.grid_num > 0 {
                    format!("#{}", out.grid_num)
                } else {
                    out.block_id.as_str().to_owned()
                };
                self.toast(
                    ToastKind::Success,
                    format!("Moved Grid {label} → {tab_title}"),
                    cx,
                );
            }
            Err(e) => self.toast(ToastKind::Error, format!("{e:#}"), cx),
        }
    }

    fn on_drag_move(&mut self, ev: &DragMoveEvent<DraggedPane>, window: &mut Window, cx: &mut Context<Self>) {
        let dragged = ev.drag(cx).block.clone();
        let pos = ev.event.position;
        let b = ev.bounds;
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let area = pane_area(w, h, &self.tokens);
        let gap = self.tokens.geometry.pane_gap;
        let dragged_pinned = self.core.is_block_pinned(&dragged);
        let hit = if b.contains(&pos) {
            let (lx, ly) = (f32::from(pos.x - b.origin.x), f32::from(pos.y - b.origin.y));
            self.core
                .active_panes()
                .and_then(|(_, p)| p.layout.drop_target(area, gap, lx, ly))
                .filter(|(t, _)| t != &dragged && self.core.is_block_pinned(t) == dragged_pinned)
        } else {
            None
        };
        let target_rect = hit.as_ref().and_then(|(t, zone)| {
            self.core
                .rects(area, gap)
                .into_iter()
                .find(|(id, _)| id == t)
                .map(|(_, r)| drop_preview(r, *zone, self.tokens.spacing.xs))
        });
        let now = Instant::now();
        let ms = self.tokens.motion.effective(SLOW_MS);
        let changed = match (&mut self.drop, target_rect) {
            (Some(d), Some(r)) => {
                let moved = d.target != hit;
                if d.target.is_none() {
                    d.tween = RectTween::at(r, now);
                } else {
                    d.tween.retarget(r, now, ms);
                }
                d.target = hit;
                moved
            }
            (None, Some(r)) => {
                self.drop = Some(DropState {
                    target: hit,
                    tween: RectTween::at(r, now),
                });
                true
            }
            (Some(d), None) => {
                let had = d.target.is_some();
                d.target = None;
                had
            }
            (None, None) => false,
        };
        if changed {
            cx.notify();
        }
        let _ = window;
    }

    fn on_drop(&mut self, dragged: &DraggedPane, window: &mut Window, cx: &mut Context<Self>) {
        let Some(DropState {
            target: Some((target, zone)),
            ..
        }) = self.drop.take()
        else {
            return;
        };
        if let Err(e) = self.core.move_block(&dragged.block, &target, zone) {
            tracing::debug!(error = %e, "drop rejected");
        }
        self.after_change(window, cx);
    }

    /// Current drop-overlay rect (canvas coords) and whether frames are still needed.
    fn drop_overlay(&self, now: Instant) -> Option<(Rect, bool)> {
        let d = self.drop.as_ref()?;
        d.target.as_ref()?;
        Some((d.tween.value(now), d.tween.is_animating(now)))
    }
}

/// Build a terminal [`BlockSpec`] from a resolved [`zenterm_vault::EffectiveHost`].
fn block_spec_from_effective(eff: &zenterm_vault::EffectiveHost, snap: &VaultSnapshot) -> BlockSpec {
    let mut spec = BlockSpec::new(BlockId::new(new_id(BlockId::PREFIX)), view_kind::TERM);
    spec.connection = eff.connection_ref();
    spec.meta
        .insert("vault:host_id".into(), serde_json::json!(eff.host.id.to_string()));
    spec.meta
        .insert("vault:label".into(), serde_json::json!(eff.host.label));
    spec.meta.insert(
        "term:auto_reconnect".into(),
        serde_json::json!(eff.auto_reconnect),
    );
    if eff.options.use_system_ssh {
        spec.meta
            .insert("ssh:use_system_ssh".into(), serde_json::json!(true));
    }
    if eff.protocol == HostProtocol::Serial {
        if let Some(bits) = eff.options.serial_data_bits {
            spec.meta
                .insert("serial:data_bits".into(), serde_json::json!(bits));
        }
        if let Some(stop) = eff.options.serial_stop_bits {
            spec.meta
                .insert("serial:stop_bits".into(), serde_json::json!(stop));
        }
        if let Some(p) = &eff.options.serial_parity {
            spec.meta.insert("serial:parity".into(), serde_json::json!(p));
        }
        if let Some(f) = &eff.options.serial_flow_control {
            spec.meta.insert("serial:flow".into(), serde_json::json!(f));
        }
        if eff.options.serial_local_echo {
            spec.meta
                .insert("serial:local_echo".into(), serde_json::json!(true));
        }
    }
    if eff.options.session_logging {
        let safe_label: String = eff
            .host
            .label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let base_dir = zenterm_config::paths::data_dir().join("session-logs");
        let _ = std::fs::create_dir_all(&base_dir);
        let log_file = base_dir.join(format!("{safe_label}-{}.log", zenterm_vault::now_ms()));
        spec.meta.insert(
            "term:log_path".into(),
            serde_json::json!(log_file.to_string_lossy().into_owned()),
        );
    }
    if eff.protocol == HostProtocol::Mosh {
        spec.meta
            .insert("mosh:ssh_port".into(), serde_json::json!(eff.port));
    }
    if let Some(sid) = eff.startup_snippet_id
        && let Some(snip) = snap.active_snippets().find(|s| s.id == sid)
    {
        spec.meta.insert(
            "term:startup_snippet".into(),
            serde_json::json!(snip.render(&std::collections::BTreeMap::new())),
        );
    }
    spec
}

/// Recursively attaches live terminal `grid_size` (`{ cols, rows }`) onto leaf nodes in a
/// serialized [`zenterm_layout::LayoutSnapshot`].
fn enrich_snapshot_node(node: &mut serde_json::Value, shared: &Shared, cx: &gpui::App) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };
    if obj.get("kind").and_then(serde_json::Value::as_str) == Some("leaf")
        && let Some(id_str) = obj.get("block_id").and_then(serde_json::Value::as_str)
    {
        let block_id = BlockId::new(id_str);
        if let Some((cols, rows)) = shared.view(&block_id).and_then(|v| v.grid_size(cx)) {
            obj.insert(
                "grid_size".into(),
                serde_json::json!({ "cols": cols, "rows": rows }),
            );
        }
    }
    if let Some(first) = obj.get_mut("first") {
        enrich_snapshot_node(first, shared, cx);
    }
    if let Some(second) = obj.get_mut("second") {
        enrich_snapshot_node(second, shared, cx);
    }
}
