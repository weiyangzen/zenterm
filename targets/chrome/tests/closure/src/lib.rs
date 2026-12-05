//! Fixtures for the chrome closure suite (`tests/closure.rs`).
//!
//! * [`Repo`]: a real temporary git repository with one commit, driven with argv-only git
//!   (`Command::new("git")` + an argument slice, never a shell) and a hermetic config.
//! * Observation helpers ([`branches`], [`worktrees`], [`tree_listing`]) used to prove that
//!   refused operations leave no trace on disk or in the repository.
//! * [`worktree_name_corpus`]: the `worktree_name` cases of the platform security fixtures.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use zenterm_store::Store;

/// Run `git -C <dir> <args…>` argv-only with a hermetic configuration; panics (with stderr)
/// on failure. Returns trimmed stdout.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_command(dir)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("spawning git {args:?}: {e}"));
    assert!(
        out.status.success(),
        "git {args:?} in {} failed: {}",
        dir.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A `git -C <dir>` command with no system/global config, no prompts and a fixed identity.
fn git_command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "closure")
        .env("GIT_AUTHOR_EMAIL", "closure@example.invalid")
        .env("GIT_COMMITTER_NAME", "closure")
        .env("GIT_COMMITTER_EMAIL", "closure@example.invalid")
        .env("LC_ALL", "C")
        .env(FIXTURE_GIT_ENV, "1");
    cmd
}

/// Set on every fixture git call, so an intercepting `git` wrapper can tell fixture calls
/// apart from the model's (the model clears the child environment).
pub const FIXTURE_GIT_ENV: &str = "ZT_CLOSURE_FIXTURE_GIT";

/// A temporary git repository (branch `main`, one commit with `README.md` and a
/// `.gitignore` ignoring `*.log`). `root` is canonical, as the workspace model stores it.
#[derive(Debug)]
pub struct Repo {
    /// Owns the temp directory (deleted on drop). The repository lives in `root`, one
    /// level below, so traversal probes have a parent to inspect.
    pub tmp: tempfile::TempDir,
    /// Canonical repository root.
    pub root: PathBuf,
}

impl Repo {
    /// Create and commit the repository.
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path().join("repo");
        std::fs::create_dir(&dir).expect("mkdir repo");
        let root = dir.canonicalize().expect("canonical repo");
        git(&root, &["init", "--quiet", "--initial-branch=main"]);
        std::fs::write(root.join("README.md"), "closure\n").expect("readme");
        std::fs::write(root.join(".gitignore"), "*.log\n").expect("gitignore");
        git(&root, &["add", "--", "README.md", ".gitignore"]);
        git(&root, &["commit", "--quiet", "-m", "init"]);
        Self { tmp, root }
    }

    /// `<root>/.zenterm-worktrees/<name>`.
    pub fn worktree_dir(&self, name: &str) -> PathBuf {
        self.root.join(".zenterm-worktrees").join(name)
    }

    /// Everything observable about the repository and its surroundings: local branches,
    /// registered worktrees, and the file tree of the temp dir (repository included).
    pub fn observe(&self) -> Observation {
        Observation {
            branches: branches(&self.root),
            worktrees: worktrees(&self.root),
            tree: tree_listing(self.tmp.path()),
        }
    }
}

impl Default for Repo {
    fn default() -> Self {
        Self::new()
    }
}

/// A snapshot of repository + filesystem state (see [`Repo::observe`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    /// Local branch refs.
    pub branches: Vec<String>,
    /// Registered worktree paths.
    pub worktrees: Vec<String>,
    /// Every path below the temp dir.
    pub tree: BTreeSet<PathBuf>,
}

/// Local branch names of the repository at `root`.
pub fn branches(root: &Path) -> Vec<String> {
    git(root, &["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .lines()
        .map(str::to_owned)
        .collect()
}

/// Worktree paths registered with the repository at `root` (main checkout included).
pub fn worktrees(root: &Path) -> Vec<String> {
    git(root, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(str::to_owned)
        .collect()
}

/// Every path (files and directories, relative to `dir`) below `dir`.
pub fn tree_listing(dir: &Path) -> BTreeSet<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeSet<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if let Ok(rel) = p.strip_prefix(base) {
                out.insert(rel.to_path_buf());
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(base, &p, out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(dir, dir, &mut out);
    out
}

/// A fresh in-memory store.
pub fn memory_store() -> Arc<Store> {
    Arc::new(Store::open_in_memory().expect("in-memory store"))
}

/// One case of the security corpus.
#[derive(Clone, Debug)]
pub struct SecurityCase {
    /// Fixture id (`sec-wt-…`).
    pub id: String,
    /// Hostile payload.
    pub payload: String,
}

/// Root of the platform security fixtures.
pub fn security_fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../platform/learn_fixtures/security")
}

/// Every case with `"surface": "worktree_name"` under the platform security fixtures
/// (files may hold one case object or an array of them).
pub fn worktree_name_corpus() -> Vec<SecurityCase> {
    fn walk(p: &Path, out: &mut Vec<serde_json::Value>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(p)
            .unwrap_or_else(|e| panic!("reading {}: {e}", p.display()))
            .map(|e| e.expect("dir entry").path())
            .collect();
        entries.sort();
        for e in entries {
            if e.is_dir() {
                walk(&e, out);
            } else if e.extension().is_some_and(|x| x == "json") {
                let text = std::fs::read_to_string(&e).expect("fixture text");
                match serde_json::from_str(&text).expect("fixture json") {
                    serde_json::Value::Array(a) => out.extend(a),
                    o => out.push(o),
                }
            }
        }
    }
    let mut all = Vec::new();
    walk(&security_fixture_dir(), &mut all);
    all.into_iter()
        .filter(|c| c["surface"] == "worktree_name")
        .map(|c| SecurityCase {
            id: c["id"].as_str().unwrap_or("?").to_owned(),
            payload: c["payload"].as_str().expect("string payload").to_owned(),
        })
        .collect()
}

/// The first executable `git` on `PATH` (what the model would spawn).
pub fn real_git() -> PathBuf {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join("git"))
        .find(|p| p.is_file())
        .expect("git on PATH")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_fixture_is_committed_and_clean() {
        let r = Repo::new();
        assert_eq!(branches(&r.root), vec!["main".to_owned()]);
        assert_eq!(worktrees(&r.root).len(), 1);
        assert_eq!(git(&r.root, &["status", "--porcelain"]), "");
    }

    #[test]
    fn corpus_is_loaded() {
        assert!(worktree_name_corpus().len() >= 2);
    }
}
