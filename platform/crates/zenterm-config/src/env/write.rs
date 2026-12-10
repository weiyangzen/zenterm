//! [`write_global`]: comment-preserving, atomic, owner-only rewrite of `[env]`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use toml_edit::{Array, DocumentMut, InlineTable, Item, Table, Value};

use super::schema::{EnvLayer, EnvOp};
use crate::config::SETTINGS_FILE;
use crate::error::ConfigError;

/// Key of the GLOBAL layer table in `settings.toml`.
const ENV_KEY: &str = "env";
/// Serialises every read-modify-write of `settings.toml` in this process (the daemon's
/// `env.set` and the theme switch run on different threads).
pub(crate) static SETTINGS_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Largest `settings.toml` this function will rewrite.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// Rewrites only the `[env]` table of `<dir>/settings.toml` (toml_edit). Comments and other
/// keys survive; the write is atomic (temp file + rename) with mode 0600.
///
/// The layer is validated first and nothing is written if it is invalid. An empty layer removes
/// the `[env]` table. A missing file (or directory, created `0700`) is created. An existing file
/// that is not valid TOML is left untouched and reported as [`ConfigError::Parse`].
pub fn write_global(dir: &Path, layer: &EnvLayer) -> Result<(), ConfigError> {
    layer.validate()?;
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
    if layer.is_empty() {
        doc.remove(ENV_KEY);
    } else {
        match doc.get_mut(ENV_KEY).and_then(Item::as_table_mut) {
            // Keep the header's position and surrounding comments; replace only the entries.
            Some(table) => {
                table.clear();
                fill(table, layer);
            }
            None => {
                let mut table = Table::new();
                fill(&mut table, layer);
                doc.insert(ENV_KEY, Item::Table(table));
            }
        }
    }
    atomic_write(dir, &path, doc.to_string().as_bytes()).map_err(|source| ConfigError::Io { path, source })
}

/// Reads the GLOBAL layer fresh from `<dir>/settings.toml` (no caching). Only the `[env]` table
/// is interpreted, so a problem elsewhere in the file does not hide the layer; a missing file
/// or table is an empty layer. The result is not validated.
pub fn read_global(dir: &Path) -> Result<EnvLayer, ConfigError> {
    let path = dir.join(SETTINGS_FILE);
    let text = read_existing(&path)?;
    let parse_err = |message: String| ConfigError::Parse {
        path: path.clone(),
        message,
    };
    let mut table: toml::Table = toml::from_str(&text).map_err(|e| parse_err(e.to_string()))?;
    match table.remove(ENV_KEY) {
        None => Ok(EnvLayer::default()),
        Some(v) => v
            .try_into::<EnvLayer>()
            .map_err(|e| parse_err(format!("[{ENV_KEY}]: {e}"))),
    }
}

pub(crate) fn read_existing(path: &Path) -> Result<String, ConfigError> {
    let io_err = |source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    };
    match fs::metadata(path) {
        Ok(m) if m.len() > MAX_FILE_BYTES => {
            return Err(ConfigError::Parse {
                path: path.to_path_buf(),
                message: format!("file larger than {MAX_FILE_BYTES} bytes"),
            });
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(e) => return Err(io_err(e)),
    }
    match fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(io_err(e)),
    }
}

fn fill(table: &mut Table, layer: &EnvLayer) {
    for (name, op) in &layer.0 {
        table.insert(name, op_item(op));
    }
}

fn op_item(op: &EnvOp) -> Item {
    let single = |key: &str, v: Value| {
        let mut t = InlineTable::new();
        t.insert(key, v);
        Item::Value(Value::InlineTable(t))
    };
    let list = |items: &[String]| Value::Array(items.iter().map(String::as_str).collect::<Array>());
    match op {
        EnvOp::Set(v) => toml_edit::value(v.as_str()),
        EnvOp::Unset => single("unset", Value::from(true)),
        EnvOp::Prepend(items) => single("prepend", list(items)),
        EnvOp::Append(items) => single("append", list(items)),
        EnvOp::Secret => single("secret", Value::from(true)),
    }
}

/// Writes `bytes` to a fresh `0600` temp file in `dir`, syncs it and renames it over `path`.
pub(crate) fn atomic_write(dir: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    #[cfg(windows)]
    {
        zenterm_secrets::fs_sec::ensure_private_dir(dir)?;
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::create_dir_all(dir)?;
    }
    let tmp: PathBuf = dir.join(format!(
        ".{SETTINGS_FILE}.{}.{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // The umask can only remove bits, but be explicit about the final mode.
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        // Release the handle before applying Windows ACLs or renaming over `path`.
        drop(f);
        #[cfg(windows)]
        {
            zenterm_secrets::fs_sec::set_private_file_permissions(&tmp)?;
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    // Best effort: persist the rename itself.
    #[cfg(unix)]
    if let Ok(d) = fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;
    use serde_json::json;

    fn layer(v: serde_json::Value) -> EnvLayer {
        EnvLayer::from_json(&v).unwrap()
    }

    #[test]
    fn replaces_env_keeps_rest_and_position() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join(SETTINGS_FILE);
        fs::write(&f, "# head\n[env]\nOLD = \"1\"\n").unwrap();
        // A table defined before other keys would be odd TOML; only [env] exists here.
        write_global(d.path(), &layer(json!({"A": {"append": ["/x"]}, "B": "v"}))).unwrap();
        let s = fs::read_to_string(&f).unwrap();
        assert!(s.starts_with("# head\n[env]\n"), "{s}");
        assert!(
            s.contains("A = { append = [\"/x\"] }") && s.contains("B = \"v\""),
            "{s}"
        );
        let cfg = Config::load(d.path()).unwrap();
        assert_eq!(
            cfg.settings.env,
            layer(json!({"A": {"append": ["/x"]}, "B": "v"}))
        );
    }

    #[test]
    fn empty_layer_removes_table_and_invalid_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join(SETTINGS_FILE);
        fs::write(&f, "font_size = 14.0\n\n[env]\nA = \"1\"\n").unwrap();
        write_global(d.path(), &EnvLayer::default()).unwrap();
        let s = fs::read_to_string(&f).unwrap();
        assert!(!s.contains("[env]") && s.contains("font_size = 14.0"), "{s}");
        let bad = EnvLayer(std::collections::BTreeMap::from([("TERM".into(), EnvOp::Unset)]));
        assert!(write_global(d.path(), &bad).is_err());
        assert_eq!(fs::read_to_string(&f).unwrap(), s, "nothing written");
    }

    #[test]
    fn broken_file_is_not_clobbered() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join(SETTINGS_FILE);
        fs::write(&f, "font_size = [[[\n").unwrap();
        assert!(matches!(
            write_global(d.path(), &layer(json!({"A": "1"}))),
            Err(ConfigError::Parse { .. })
        ));
        assert_eq!(fs::read_to_string(&f).unwrap(), "font_size = [[[\n");
    }

    #[test]
    fn creates_missing_dir_private() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("a/config");
        write_global(&dir, &layer(json!({"X": "1"}))).unwrap();
        assert!(dir.join(SETTINGS_FILE).is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(
                fs::metadata(dir.join(SETTINGS_FILE))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }
}
