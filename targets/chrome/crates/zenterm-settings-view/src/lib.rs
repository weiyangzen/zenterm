//! `zenterm-settings-view` — the Settings page (block kind `settings`,
//! `blueprints/ENV_SETTINGS_SPEC.md` §7–§8).
//!
//! * **Environment**: a GLOBAL / TAB / PAGE scope control, one row per variable (name,
//!   op, value masked for secrets, secret toggle, delete), `+ Add variable`, inline
//!   validation from `EnvLayer::validate`, an "Effective for this PAGE" preview and the
//!   "applies to new terminals" note. Every valid row saves through `env.set`
//!   ([`model::EnvBackend`]), off the UI thread, on every exit from a field: Tab, Enter,
//!   a press elsewhere, a scope switch, focus or window activation lost, the page closing.
//!   Invalid rows keep what was typed and show their reason.
//! * **About**: version and git hash, Apache-2.0, the repository and the build-time author
//!   contacts ([`about`]); links open only as `https://` ([`links`]); WeChat and e-mail copy.
//!
//! The headless surface ([`model`], [`about`]) is what the gates test; the GPUI view is
//! built only from `DesignTokens`.
#![forbid(unsafe_code)]

pub mod about;
mod author_rules;
pub mod links;
pub mod model;
mod view;

pub use view::{EnvPageState, PasteState, SettingsView};

use gpui::{AnyView, App, AppContext, Entity, FocusHandle, Focusable, Window};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_view_api::host::{BlockView, BlockViewFactory, ShellHostApi};
use zenterm_view_api::{BlockHeader, BlockId, BlockSpec};

/// The block view kind.
pub const KIND: &str = "settings";

/// Presentation and environment options of the page.
#[derive(Clone, Debug)]
pub struct SettingsOptions {
    /// Folder holding `settings.toml` (for `Open settings.toml`).
    pub config_dir: PathBuf,
    /// `$HOME`, for `~` in the effective preview.
    pub home: PathBuf,
    /// What About shows.
    pub about: about::AboutInfo,
    /// Load layers synchronously at creation (deterministic golden renders; in-memory
    /// backends only).
    pub eager: bool,
    /// Hover highlights and tooltips (off for golden renders).
    pub pointer_effects: bool,
    /// The section scrolled into view when the page opens.
    pub initial_section: Section,
}

/// A page section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    /// Environment variables (top of the page).
    #[default]
    Environment,
    /// About.
    About,
}

impl Default for SettingsOptions {
    fn default() -> Self {
        Self {
            config_dir: zenterm_config::paths::config_dir(),
            home: std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default(),
            about: about::AboutInfo::current(),
            eager: false,
            pointer_effects: true,
            initial_section: Section::Environment,
        }
    }
}

/// [`BlockViewFactory`] for `settings`.
pub struct SettingsFactory {
    backend: Arc<dyn model::EnvBackend>,
    options: SettingsOptions,
}

impl std::fmt::Debug for SettingsFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsFactory")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl SettingsFactory {
    /// A factory editing layers through `backend` (normally [`model::RpcEnvBackend`]).
    pub fn new(backend: Arc<dyn model::EnvBackend>) -> Self {
        Self {
            backend,
            options: SettingsOptions::default(),
        }
    }

    /// Replace the options.
    pub fn with_options(mut self, options: SettingsOptions) -> Self {
        self.options = options;
        self
    }

    /// The options in use.
    pub fn options(&self) -> &SettingsOptions {
        &self.options
    }
}

impl BlockViewFactory for SettingsFactory {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let (backend, options) = (self.backend.clone(), self.options.clone());
        let id = spec.block_id.clone();
        let view = cx.new(|cx| SettingsView::new(spec, host, backend, options, window, cx));
        Ok(Box::new(SettingsBlock { id, view }))
    }
}

/// A mounted `settings` block.
pub struct SettingsBlock {
    id: BlockId,
    view: Entity<SettingsView>,
}

impl SettingsBlock {
    /// The view entity.
    pub fn entity(&self) -> &Entity<SettingsView> {
        &self.view
    }
}

impl BlockView for SettingsBlock {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn block_id(&self) -> &BlockId {
        &self.id
    }
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
    fn header(&self, cx: &App) -> BlockHeader {
        self.view.read(cx).header()
    }
    fn spec(&self, cx: &App) -> BlockSpec {
        self.view.read(cx).spec()
    }
}
