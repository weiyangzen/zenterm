//! Debounced hot reload of the config directory.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::config::{Config, SETTINGS_FILE, WIDGETS_FILE};
use crate::error::ConfigError;

/// Quiet period after the last filesystem event before reloading.
pub const DEBOUNCE: Duration = Duration::from_millis(100);
/// Bound on reload notifications not yet consumed.
const OUTPUT_QUEUE: usize = 16;

/// Watches a config directory and emits each new *valid* [`Config`].
///
/// Edits are debounced by [`DEBOUNCE`]. A reload that fails to parse or
/// validate is logged and skipped, so receivers always hold the last good
/// config. Identical reloads are not re-emitted. Dropping the watcher stops it.
pub struct ConfigWatcher {
    _watcher: RecommendedWatcher,
    dir: PathBuf,
}

impl std::fmt::Debug for ConfigWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigWatcher").field("dir", &self.dir).finish()
    }
}

impl ConfigWatcher {
    /// Starts watching `dir` (created if missing).
    pub fn start(dir: &Path) -> Result<(ConfigWatcher, Receiver<Config>), ConfigError> {
        std::fs::create_dir_all(dir).map_err(|source| ConfigError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let dir = dir.canonicalize().map_err(|source| ConfigError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let last_good = match Config::load(&dir) {
            Ok(c) => Some(c),
            Err(e) => {
                tracing::error!(error = %e, "initial config invalid; waiting for a valid edit");
                None
            }
        };

        let (raw_tx, raw_rx) = crossbeam_channel::unbounded::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = raw_tx.send(res);
        })?;
        watcher.watch(&dir, RecursiveMode::NonRecursive)?;

        let (out_tx, out_rx) = crossbeam_channel::bounded(OUTPUT_QUEUE);
        let thread_dir = dir.clone();
        std::thread::Builder::new()
            .name("zt-config-watch".into())
            .spawn(move || debounce_loop(&thread_dir, &raw_rx, &out_tx, last_good))
            .map_err(ConfigError::Thread)?;

        Ok((
            ConfigWatcher {
                _watcher: watcher,
                dir,
            },
            out_rx,
        ))
    }

    /// The (canonical) directory being watched.
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn debounce_loop(
    dir: &Path,
    raw: &Receiver<notify::Result<Event>>,
    out: &Sender<Config>,
    mut last_good: Option<Config>,
) {
    loop {
        // Wait for a relevant change; exits when the watcher is dropped.
        match raw.recv() {
            Ok(ev) if is_relevant(&ev) => {}
            Ok(_) => continue,
            Err(_) => return,
        }
        // Coalesce bursts (editors write temp files, rename, chmod, ...).
        loop {
            match raw.recv_timeout(DEBOUNCE) {
                Ok(_) => continue,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        match Config::load(dir) {
            Ok(cfg) => {
                if last_good.as_ref() == Some(&cfg) {
                    continue;
                }
                tracing::info!(dir = %dir.display(), "config reloaded");
                last_good = Some(cfg.clone());
                if out.send(cfg).is_err() {
                    return;
                }
            }
            Err(e) => tracing::error!(error = %e, "config edit rejected; keeping last good config"),
        }
    }
}

/// Changes to our two files (or unattributed events) trigger a reload; reads
/// (including our own) never do.
fn is_relevant(ev: &notify::Result<Event>) -> bool {
    match ev {
        Ok(ev) => {
            !matches!(ev.kind, EventKind::Access(_))
                && (ev.paths.is_empty() || ev.paths.iter().any(|p| is_config_file(p)))
        }
        Err(e) => {
            tracing::warn!(error = %e, "config watcher error; rescanning");
            true
        }
    }
}

fn is_config_file(p: &Path) -> bool {
    p.file_name()
        .is_some_and(|n| n == OsStr::new(SETTINGS_FILE) || n == OsStr::new(WIDGETS_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, body: &str) {
        std::fs::write(dir.join(name), body).unwrap();
    }

    #[test]
    fn emits_valid_reloads_only() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), SETTINGS_FILE, "font_size = 14.0\n");
        let (_w, rx) = ConfigWatcher::start(d.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));

        write(d.path(), SETTINGS_FILE, "font_size = 16.0\n");
        let got = rx.recv_timeout(Duration::from_secs(5)).expect("reload");
        assert_eq!(got.settings.font_size, 16.0);
        while rx.recv_timeout(Duration::from_millis(400)).is_ok() {}

        write(d.path(), SETTINGS_FILE, "font_size = {{{\n");
        assert!(rx.recv_timeout(Duration::from_millis(1000)).is_err());
        write(d.path(), SETTINGS_FILE, "font_size = 500.0\n");
        assert!(rx.recv_timeout(Duration::from_millis(1000)).is_err());

        write(
            d.path(),
            WIDGETS_FILE,
            "[[widget]]\nid = \"only\"\nview = \"term\"\n",
        );
        write(d.path(), SETTINGS_FILE, "font_size = 17.0\n");
        let got = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("recovers after fix");
        let got = std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(400)).ok())
            .last()
            .unwrap_or(got);
        assert_eq!(got.settings.font_size, 17.0);
        assert_eq!(got.widgets.len(), 1);
    }

    #[test]
    fn unrelated_files_ignored() {
        let d = tempfile::tempdir().unwrap();
        let (_w, rx) = ConfigWatcher::start(d.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        write(d.path(), "notes.txt", "hello");
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    }

    #[test]
    fn relevance_filter() {
        let ev = |kind, p: &str| Ok(Event::new(kind).add_path(PathBuf::from(p)));
        assert!(is_relevant(&ev(EventKind::Any, "/x/settings.toml")));
        assert!(is_relevant(&ev(EventKind::Any, "/x/widgets.toml")));
        assert!(!is_relevant(&ev(EventKind::Any, "/x/other.toml")));
        assert!(!is_relevant(&ev(
            EventKind::Access(notify::event::AccessKind::Any),
            "/x/settings.toml"
        )));
        assert!(is_relevant(&Ok(Event::new(EventKind::Any))));
    }
}
