//! `zenterm-config` — filesystem locations, user configuration and hot reload.
//!
//! * [`paths`]: every zenterm location, honoring `ZENTERM_HOME` (relocates the
//!   whole tree, used by tests) and `ZENTERM_SOCK` (socket override). Env is
//!   read on every call, never cached.
//! * [`Config`]: `settings.toml` + `widgets.toml` with secure defaults; missing
//!   files fall back to defaults, unknown keys are errors.
//! * [`ConfigWatcher`]: debounced `notify` watcher that emits only configs that
//!   parse *and* validate; a broken edit keeps the last good config.
//! * [`env`]: layered environment variables (GLOBAL → TAB → PAGE): schema, validation,
//!   the shared `resolve` precedence function and the comment-preserving `write_global`.
//! * [`write_theme`] / [`read_theme_pin`]: the theme switch's pin in `settings.toml`.
#![forbid(unsafe_code)]

mod config;
pub mod env;
mod error;
pub mod limits;
pub mod paths;
mod security;
mod settings;
mod theme;
mod watcher;
mod widgets;

pub use config::{Config, SETTINGS_FILE, WIDGETS_FILE};
pub use error::ConfigError;
pub use limits::{NofileReport, current_nofile_limit, raise_nofile_limit};
pub use security::{read_pty_inject, write_pty_inject};
pub use settings::{Osc52Policy, ScaleSettings, Settings, TermSettings};
pub use theme::{read_theme_pin, write_theme};
pub use watcher::{ConfigWatcher, DEBOUNCE};
pub use widgets::{HOT_CWD, WidgetDef, default_widgets};
pub use zenterm_view_api::ThemeMode;
