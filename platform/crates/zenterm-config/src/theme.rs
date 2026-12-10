//! The theme preference in `settings.toml` (`blueprints/V131_ENV_PASTE_SPEC.md` §2.3):
//! [`write_theme`] pins or clears it the moment the user switches, [`read_theme_pin`] reads it
//! fresh at start-up. Absent key = follow the OS appearance ("System").

use std::path::Path;

use toml_edit::DocumentMut;

use crate::config::SETTINGS_FILE;
use crate::env::write::{SETTINGS_WRITE, atomic_write, read_existing};
use crate::error::ConfigError;
use zenterm_view_api::ThemeMode;

/// Top-level key of the theme pin.
const THEME_KEY: &str = "theme";

fn spelling(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    }
}

/// Pin the theme (`Some`) or follow the OS appearance (`None`, the key is removed). Rewrites
/// only the top-level `theme` key of `<dir>/settings.toml` (comments and other keys survive);
/// atomic (temp file + rename), mode 0600; a missing file or directory is created. An existing
/// file that is not valid TOML is left untouched ([`ConfigError::Parse`]).
pub fn write_theme(dir: &Path, mode: Option<ThemeMode>) -> Result<(), ConfigError> {
    let _guard = SETTINGS_WRITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let path = dir.join(SETTINGS_FILE);
    let text = read_existing(&path)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| ConfigError::Parse {
            path: path.clone(),
            message: e.to_string(),
        })?;
    match mode {
        Some(m) => {
            doc.insert(THEME_KEY, toml_edit::value(spelling(m)));
        }
        None => {
            doc.remove(THEME_KEY);
        }
    }
    atomic_write(dir, &path, doc.to_string().as_bytes()).map_err(|source| ConfigError::Io { path, source })
}

/// The pinned theme of `<dir>/settings.toml`, read fresh: `None` when the key is absent (follow
/// the OS appearance), the file is missing or unreadable, or the value is not `dark` / `light`.
pub fn read_theme_pin(dir: &Path) -> Option<ThemeMode> {
    let text = read_existing(&dir.join(SETTINGS_FILE)).ok()?;
    let doc: DocumentMut = text.parse().ok()?;
    match doc.get(THEME_KEY)?.as_str()? {
        "dark" => Some(ThemeMode::Dark),
        "light" => Some(ThemeMode::Light),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn pin_clear_and_keep_the_rest() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(read_theme_pin(d.path()), None, "no file: System");
        let f = d.path().join(SETTINGS_FILE);
        std::fs::write(&f, "# my settings\nfont_size = 15.0 # big\n\n[env]\nA = \"1\"\n").unwrap();
        write_theme(d.path(), Some(ThemeMode::Dark)).unwrap();
        let t = std::fs::read_to_string(&f).unwrap();
        assert!(
            t.contains("# my settings") && t.contains("# big") && t.contains("A = \"1\""),
            "{t}"
        );
        assert_eq!(read_theme_pin(d.path()), Some(ThemeMode::Dark));
        #[cfg(unix)]
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        write_theme(d.path(), Some(ThemeMode::Light)).unwrap();
        assert_eq!(read_theme_pin(d.path()), Some(ThemeMode::Light));
        write_theme(d.path(), None).unwrap();
        assert_eq!(read_theme_pin(d.path()), None);
        assert!(!std::fs::read_to_string(&f).unwrap().contains("theme"));
        std::fs::write(&f, "theme = [broken").unwrap();
        assert!(write_theme(d.path(), Some(ThemeMode::Dark)).is_err());
        assert_eq!(
            std::fs::read_to_string(&f).unwrap(),
            "theme = [broken",
            "a broken file is left alone"
        );
        assert_eq!(read_theme_pin(d.path()), None);
    }
}
