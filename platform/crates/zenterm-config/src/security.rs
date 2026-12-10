//! The opt-in `term.allow_pty_inject` security switch in `settings.toml`
//! (`blueprints/V141_FIXES_AND_INJECT_SPEC.md` §2.1): [`write_pty_inject`] persists it
//! atomically (preserving comments and unrelated keys, mode `0600`), and [`read_pty_inject`]
//! reads it fresh (fail-closed `false` when absent, unreadable, or malformed).

use std::path::Path;

use toml_edit::{DocumentMut, Item, Table};

use crate::config::SETTINGS_FILE;
use crate::env::write::{SETTINGS_WRITE, atomic_write, read_existing};
use crate::error::ConfigError;

const TERM_TABLE: &str = "term";
const ALLOW_PTY_INJECT_KEY: &str = "allow_pty_inject";

/// Persist `[term].allow_pty_inject = allow` into `<dir>/settings.toml`, preserving
/// comments and all other keys. Atomic (temp file + rename), mode `0600`.
pub fn write_pty_inject(dir: &Path, allow: bool) -> Result<(), ConfigError> {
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
    if !doc.contains_key(TERM_TABLE) {
        doc.insert(TERM_TABLE, Item::Table(Table::new()));
    }
    let Some(term) = doc[TERM_TABLE].as_table_like_mut() else {
        return Err(ConfigError::Invalid(format!(
            "`{TERM_TABLE}` in settings.toml must be a table"
        )));
    };
    term.insert(ALLOW_PTY_INJECT_KEY, toml_edit::value(allow));
    atomic_write(dir, &path, doc.to_string().as_bytes()).map_err(|source| ConfigError::Io { path, source })
}

/// Read `[term].allow_pty_inject` fresh from `<dir>/settings.toml`. Fail-closed: returns
/// `false` if the file is missing, unreadable, malformed, or the key is not literally `true`.
pub fn read_pty_inject(dir: &Path) -> bool {
    let Ok(text) = read_existing(&dir.join(SETTINGS_FILE)) else {
        return false;
    };
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return false;
    };
    doc.get(TERM_TABLE)
        .and_then(Item::as_table_like)
        .and_then(|t| t.get(ALLOW_PTY_INJECT_KEY))
        .and_then(Item::as_bool)
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn fail_closed_default_and_round_trip_preserves_comments() {
        let d = tempfile::tempdir().unwrap();
        assert!(!read_pty_inject(d.path()), "missing file fails closed");

        let f = d.path().join(SETTINGS_FILE);
        std::fs::write(
            &f,
            "# user settings\ntheme = \"dark\"\n\n[term]\ndurable = true # keep alive\n",
        )
        .unwrap();
        assert!(!read_pty_inject(d.path()), "absent key fails closed");

        write_pty_inject(d.path(), true).unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(
            text.contains("# user settings")
                && text.contains("# keep alive")
                && text.contains("theme = \"dark\""),
            "comments and other keys survive: {text}"
        );
        assert!(read_pty_inject(d.path()));
        #[cfg(unix)]
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);

        write_pty_inject(d.path(), false).unwrap();
        assert!(!read_pty_inject(d.path()));

        // Malformed TOML fails closed on read and is untouched on write.
        std::fs::write(&f, "[term\nbroken").unwrap();
        assert!(!read_pty_inject(d.path()));
        assert!(write_pty_inject(d.path(), true).is_err());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[term\nbroken");
    }
}
