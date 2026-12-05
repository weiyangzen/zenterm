//! Loading and validating the combined [`Config`].

use std::collections::HashSet;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;

use crate::error::ConfigError;
use crate::settings::Settings;
use crate::widgets::{MAX_WIDGETS, WidgetDef, WidgetsFile, default_widgets};

/// File name of the settings file inside the config dir.
pub const SETTINGS_FILE: &str = "settings.toml";
/// File name of the widgets file inside the config dir.
pub const WIDGETS_FILE: &str = "widgets.toml";
/// Config files larger than this are refused.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The full user configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub settings: Settings,
    /// Widgets sorted by `order` (stable).
    pub widgets: Vec<WidgetDef>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            widgets: default_widgets(),
        }
    }
}

impl Config {
    /// Loads `settings.toml` and `widgets.toml` from `dir`. Missing files (or a
    /// missing `dir`) yield defaults; present-but-broken files are errors. The
    /// result is validated.
    pub fn load(dir: &Path) -> Result<Config, ConfigError> {
        let settings = read_toml::<Settings>(&dir.join(SETTINGS_FILE))?.unwrap_or_default();
        let mut widgets = read_toml::<WidgetsFile>(&dir.join(WIDGETS_FILE))?
            .and_then(|f| f.widget)
            .unwrap_or_else(default_widgets);
        widgets.sort_by_key(|w| w.order);
        let cfg = Config { settings, widgets };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Checks settings ranges and widget sanity (unique non-empty ids, a view, bounded count).
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.settings.validate()?;
        if self.widgets.len() > MAX_WIDGETS {
            return Err(ConfigError::Invalid(format!("more than {MAX_WIDGETS} widgets")));
        }
        let mut seen = HashSet::new();
        for w in &self.widgets {
            if w.id.trim().is_empty() {
                return Err(ConfigError::Invalid("widget id must not be empty".into()));
            }
            if w.view.trim().is_empty() {
                return Err(ConfigError::Invalid(format!(
                    "widget {:?} has an empty view",
                    w.id
                )));
            }
            if w.file
                .as_deref()
                .is_some_and(|f| f.is_empty() || f.contains('\0'))
            {
                return Err(ConfigError::Invalid(format!(
                    "widget {:?} has an invalid file",
                    w.id
                )));
            }
            if !seen.insert(w.id.as_str()) {
                return Err(ConfigError::Invalid(format!("duplicate widget id {:?}", w.id)));
            }
        }
        Ok(())
    }
}

/// Reads and parses `path`; `Ok(None)` if it does not exist.
fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, ConfigError> {
    let io_err = |source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    };
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err(e)),
    };
    if meta.len() > MAX_FILE_BYTES {
        return Err(ConfigError::Parse {
            path: path.to_path_buf(),
            message: format!("file larger than {MAX_FILE_BYTES} bytes"),
        });
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_err(e)),
    };
    toml::from_str(&text).map(Some).map_err(|e| ConfigError::Parse {
        path: path.to_path_buf(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HOT_CWD;

    #[test]
    fn missing_dir_gives_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(&d.path().join("nope")).unwrap(), Config::default());
    }

    #[test]
    fn default_is_valid_and_files_follow_hot_cwd() {
        let c = Config::default();
        c.validate().unwrap();
        let f = c.widgets.iter().find(|w| w.view == "files").unwrap();
        assert_eq!(f.file.as_deref(), Some(HOT_CWD));
    }

    #[test]
    fn widgets_loaded_and_sorted() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(
            d.path().join(WIDGETS_FILE),
            "[[widget]]\nid = \"b\"\nview = \"term\"\norder = 5\n[[widget]]\nid = \"a\"\nview = \"files\"\norder = 1\n",
        )
        .unwrap();
        let c = Config::load(d.path()).unwrap();
        let ids: Vec<_> = c.widgets.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn invalid_values_and_syntax_are_errors() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(SETTINGS_FILE), "font_size = 1000.0\n").unwrap();
        assert!(matches!(Config::load(d.path()), Err(ConfigError::Invalid(_))));
        std::fs::write(d.path().join(SETTINGS_FILE), "font_size = [[[\n").unwrap();
        assert!(matches!(Config::load(d.path()), Err(ConfigError::Parse { .. })));
        std::fs::write(d.path().join(SETTINGS_FILE), "").unwrap();
        std::fs::write(
            d.path().join(WIDGETS_FILE),
            "[[widget]]\nid = \"a\"\nview = \"term\"\n[[widget]]\nid = \"a\"\nview = \"files\"\n",
        )
        .unwrap();
        assert!(matches!(Config::load(d.path()), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn oversized_file_refused() {
        let d = tempfile::tempdir().unwrap();
        let big = format!("# {}\n", "x".repeat(MAX_FILE_BYTES as usize));
        std::fs::write(d.path().join(SETTINGS_FILE), big).unwrap();
        assert!(Config::load(d.path()).is_err());
    }
}
