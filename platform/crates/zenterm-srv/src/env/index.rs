//! Persistent index of the env secret accounts this daemon stored, so `env.gc` can find
//! secrets whose workspace or tab no longer exists. Holds account names only, never values.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name of the index inside the data dir.
pub(crate) const INDEX_FILE: &str = "env-secrets.json";
/// Index files larger than this are ignored as corrupt.
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Default, Serialize, Deserialize)]
struct IndexFile {
    accounts: BTreeSet<String>,
}

/// The account index, backed by a `0600` JSON file (atomic temp + rename writes).
#[derive(Debug)]
pub(crate) struct SecretIndex {
    path: PathBuf,
}

impl SecretIndex {
    pub(crate) fn new(dir: &Path) -> Self {
        Self {
            path: dir.join(INDEX_FILE),
        }
    }

    /// Stored accounts; a missing file is an empty index, a corrupt one is logged and empty.
    pub(crate) fn load(&self) -> BTreeSet<String> {
        let text = match fs::metadata(&self.path) {
            Ok(m) if m.len() > MAX_INDEX_BYTES => {
                tracing::warn!(path = %self.path.display(), "env secret index too large; ignoring");
                return BTreeSet::new();
            }
            Ok(_) => fs::read_to_string(&self.path),
            Err(e) => Err(e),
        };
        match text {
            Ok(t) => serde_json::from_str::<IndexFile>(&t)
                .map(|f| f.accounts)
                .unwrap_or_else(|e| {
                    tracing::warn!(path = %self.path.display(), error = %e, "corrupt env secret index; ignoring");
                    BTreeSet::new()
                }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => BTreeSet::new(),
            Err(e) => {
                tracing::warn!(path = %self.path.display(), error = %e, "cannot read env secret index");
                BTreeSet::new()
            }
        }
    }

    /// Replaces the index with `accounts`.
    pub(crate) fn save(&self, accounts: &BTreeSet<String>) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&IndexFile {
            accounts: accounts.clone(),
        })
        .map_err(io::Error::other)?;
        let dir = self.path.parent().unwrap_or(Path::new("."));
        let tmp = dir.join(format!(".{INDEX_FILE}.{}.tmp", std::process::id()));
        let result = (|| {
            let _ = fs::remove_file(&tmp);
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            fs::rename(&tmp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_private_and_tolerant() {
        let d = tempfile::tempdir().unwrap();
        let idx = SecretIndex::new(d.path());
        assert!(idx.load().is_empty());
        let set = BTreeSet::from(["global/A".to_owned(), "ws:w/B".to_owned()]);
        idx.save(&set).unwrap();
        assert_eq!(idx.load(), set);
        let mode = fs::metadata(d.path().join(INDEX_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        fs::write(d.path().join(INDEX_FILE), "not json").unwrap();
        assert!(idx.load().is_empty());
    }
}
