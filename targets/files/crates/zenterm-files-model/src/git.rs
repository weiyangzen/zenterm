//! Background `git status` overlay (`M` / `A` / `?` badges per directory entry).
//!
//! One worker thread per model receives "status of directory D" requests, coalesces bursts to
//! the latest one and runs git with an argv-only [`std::process::Command`] (never a shell):
//!
//! ```text
//! git -c core.fsmonitor=false -C <dir> rev-parse --show-prefix
//! git -c core.fsmonitor=false -C <dir> status --porcelain=v1 -z --no-renames --untracked-files=normal -- .
//! ```
//!
//! `core.fsmonitor` is forced off so an untrusted repository cannot make us execute a hook
//! binary, `GIT_OPTIONAL_LOCKS=0` keeps us from contending with the user's own git, and
//! inherited `GIT_DIR`/`GIT_WORK_TREE` are cleared. Callers never block: results land in a
//! shared slot tagged with the request generation, and stale results are discarded.
use crossbeam_channel::{Receiver, Sender};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Badge for an entry: modified (or renamed/deleted/conflicted inside).
pub const BADGE_MODIFIED: char = 'M';
/// Badge for an entry: added to the index.
pub const BADGE_ADDED: char = 'A';
/// Badge for an entry: untracked.
pub const BADGE_UNTRACKED: char = '?';

struct Request {
    generation: u64,
    dir: String,
}

#[derive(Default)]
struct Slot {
    generation: u64,
    dir: String,
    badges: BTreeMap<String, char>,
}

struct Shared {
    latest: AtomicU64,
    slot: Mutex<Slot>,
}

/// Handle to the overlay worker. Dropping it stops the worker.
pub(crate) struct GitOverlay {
    shared: Arc<Shared>,
    /// `None` if the worker thread could not be spawned (overlay disabled).
    tx: Option<Sender<Request>>,
}

impl GitOverlay {
    pub fn new() -> Self {
        let shared = Arc::new(Shared {
            latest: AtomicU64::new(0),
            slot: Mutex::new(Slot::default()),
        });
        let (tx, rx) = crossbeam_channel::unbounded::<Request>();
        let worker = Arc::clone(&shared);
        let spawned = std::thread::Builder::new()
            .name("zt-files-git".into())
            .spawn(move || run_worker(&worker, &rx));
        let tx = match spawned {
            Ok(_) => Some(tx),
            Err(e) => {
                tracing::warn!("git overlay disabled: {e}");
                None
            }
        };
        Self { shared, tx }
    }

    /// Request a refresh for local directory `dir` (non-blocking).
    pub fn request(&self, dir: &str) {
        let generation = self.shared.latest.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Request {
                generation,
                dir: dir.to_string(),
            });
        }
    }

    /// Invalidate any pending/known status (e.g. location moved to a remote connection).
    pub fn clear(&self) {
        self.shared.latest.fetch_add(1, Ordering::SeqCst);
        *self.shared.slot.lock() = Slot::default();
    }

    /// Latest badges for `dir` (empty if unknown, stale or not a repository).
    pub fn badges(&self, dir: &str) -> BTreeMap<String, char> {
        let slot = self.shared.slot.lock();
        if slot.dir == dir && slot.generation == self.shared.latest.load(Ordering::SeqCst) {
            slot.badges.clone()
        } else {
            BTreeMap::new()
        }
    }
}

fn run_worker(shared: &Shared, rx: &Receiver<Request>) {
    while let Ok(mut req) = rx.recv() {
        // Coalesce a burst of navigations to the newest request.
        while let Ok(newer) = rx.try_recv() {
            req = newer;
        }
        if req.generation != shared.latest.load(Ordering::SeqCst) {
            continue;
        }
        let badges = status_badges(&req.dir).unwrap_or_default();
        let mut slot = shared.slot.lock();
        if req.generation == shared.latest.load(Ordering::SeqCst) {
            *slot = Slot {
                generation: req.generation,
                dir: req.dir,
                badges,
            };
        }
    }
}

fn git(dir: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.arg("-c")
        .arg("core.fsmonitor=false")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// Run git for `dir`; `None` when git is missing or `dir` is not inside a work tree.
fn status_badges(dir: &str) -> Option<BTreeMap<String, char>> {
    let prefix = git(dir, &["rev-parse", "--show-prefix"])?;
    let prefix = String::from_utf8_lossy(&prefix)
        .trim_end_matches(['\r', '\n'])
        .to_string();
    let status = git(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=normal",
            "--",
            ".",
        ],
    )?;
    Some(parse_porcelain(&status, &prefix))
}

/// Parse `git status --porcelain=v1 -z` output into per-entry badges for the directory
/// whose repository-relative prefix is `prefix` (`""` at the repo root, else `"a/b/"`).
/// Children are aggregated onto their top-level entry with priority `M` > `A` > `?`.
pub(crate) fn parse_porcelain(out: &[u8], prefix: &str) -> BTreeMap<String, char> {
    let mut badges = BTreeMap::new();
    let mut records = out.split(|&b| b == 0);
    while let Some(rec) = records.next() {
        if rec.len() < 4 || rec[2] != b' ' {
            continue;
        }
        let (x, y) = (rec[0], rec[1]);
        if matches!(x, b'R' | b'C') {
            // Rename/copy records carry the source path as an extra field.
            records.next();
        }
        let badge = match (x, y) {
            (b'?', b'?') => BADGE_UNTRACKED,
            (b'!', b'!') => continue,
            (b'A', _) => BADGE_ADDED,
            _ => BADGE_MODIFIED,
        };
        let path = String::from_utf8_lossy(&rec[3..]);
        let Some(rel) = path.strip_prefix(prefix) else {
            continue;
        };
        let Some(name) = rel.split('/').find(|c| !c.is_empty()) else {
            continue;
        };
        badges
            .entry(name.to_string())
            .and_modify(|b: &mut char| {
                if rank(badge) > rank(*b) {
                    *b = badge;
                }
            })
            .or_insert(badge);
    }
    badges
}

fn rank(badge: char) -> u8 {
    match badge {
        BADGE_MODIFIED => 3,
        BADGE_ADDED => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn parses_and_aggregates() {
        let out = b" M src/lib.rs\0A  new.rs\0?? notes/\0?? src/x.tmp\0D  gone.rs\0R  b.rs\0a.rs\0!! target/\0MM top.txt\0";
        let m = parse_porcelain(out, "");
        assert_eq!(m.get("src"), Some(&'M'), "M beats ? inside a dir");
        assert_eq!(m.get("new.rs"), Some(&'A'));
        assert_eq!(m.get("notes"), Some(&'?'));
        assert_eq!(m.get("top.txt"), Some(&'M'));
        assert_eq!(m.get("b.rs"), Some(&'M'));
        assert!(!m.contains_key("a.rs"), "rename source is skipped");
        assert!(!m.contains_key("target"), "ignored entries are skipped");
    }

    #[test]
    fn strips_prefix() {
        let out = b" M src/lib.rs\0?? src/sub/new.txt\0 M other/x\0";
        let m = parse_porcelain(out, "src/");
        assert_eq!(m.get("lib.rs"), Some(&'M'));
        assert_eq!(m.get("sub"), Some(&'?'));
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn tolerates_garbage() {
        assert!(parse_porcelain(b"\0\0xx\0", "").is_empty());
    }

    fn git_available() -> bool {
        Command::new("git").arg("--version").output().is_ok()
    }

    #[test]
    fn background_status_of_real_repo() {
        if !git_available() {
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let r = root.to_string_lossy().into_owned();
        assert!(git(&r, &["init", "-q"]).is_some());
        std::fs::write(root.join("tracked.txt"), "1").unwrap();
        assert!(git(&r, &["add", "tracked.txt"]).is_some());
        std::fs::write(root.join("new.txt"), "2").unwrap();
        let overlay = GitOverlay::new();
        let t0 = Instant::now();
        overlay.request(&r);
        assert!(t0.elapsed() < Duration::from_millis(50), "request never blocks");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut badges = BTreeMap::new();
        while Instant::now() < deadline {
            badges = overlay.badges(&r);
            if !badges.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(badges.get("tracked.txt"), Some(&'A'));
        assert_eq!(badges.get("new.txt"), Some(&'?'));
        assert!(overlay.badges("/elsewhere").is_empty());
        overlay.clear();
        assert!(overlay.badges(&r).is_empty());
    }

    #[test]
    fn non_repo_is_empty() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(status_badges(&d.path().to_string_lossy()), None);
    }
}
