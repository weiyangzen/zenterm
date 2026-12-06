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
#![forbid(unsafe_code)]

mod config;
pub mod env;
mod error;
pub mod paths;
mod settings;
mod watcher;
mod widgets;

pub use config::{Config, SETTINGS_FILE, WIDGETS_FILE};
pub use error::ConfigError;
pub use settings::{Osc52Policy, Settings};
pub use watcher::{ConfigWatcher, DEBOUNCE};
pub use widgets::{HOT_CWD, WidgetDef, default_widgets};
pub use zenterm_view_api::ThemeMode;
