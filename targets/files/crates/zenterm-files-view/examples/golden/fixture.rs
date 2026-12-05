//! Embedded, deterministic fixture tree (in memory; never the user's home).
use std::collections::BTreeMap;
use std::sync::Arc;
use zenterm_files_view::fixture::MemVfs;

/// Fixed "now" for relative timestamps: 2026-03-14 10:00:00 UTC.
pub const NOW_MS: i64 = 1_773_482_400_000;
/// Project root of the fixture.
pub const ROOT: &str = "/Users/dev/Github/zenterm";
/// The 50,000-entry directory.
pub const BIG: &str = "/Users/dev/datasets/frames";

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;
const DAY: i64 = 24 * HOUR;

pub const README: &str = r#"# zenterm

A **terminal-first** desktop for agentic coding — pure Rust, GPU-rendered, and *fast*.
Files follow your hot terminal; see the [design notes](https://zenterm.dev/design) or the
[blocked link](javascript:alert(1)) which stays inert.

## Highlights

- Two-layer chrome: workspaces on top, worktrees below
- `files` follows the **hot** terminal's cwd within 100 ms
- Zero-script preview: code, Markdown, CSV and images
  1. tree-sitter highlighting for 25+ languages
  2. atomic `Cmd+S` saves with conflict detection

## Quick start

```rust
fn main() -> anyhow::Result<()> {
    let app = zenterm::App::new()?;
    app.run() // opens the hot workspace
}
```

| Shortcut | Action | Scope |
|---|---|---|
| `⌘E` | Open files here | hot terminal |
| `/` | Filter entries | files |
| `⌘S` | Save quick edit | preview |

> Hot-CWD updates never steal keyboard focus.
"#;

pub const HOT_CWD_RS: &str = r#"//! Hot-CWD follower: keeps the explorer on the active terminal's directory.
use std::time::{Duration, Instant};

/// Debounce window for local terminals.
pub const LOCAL_BUDGET: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq)]
pub enum Follow {
    Following { term: String },
    Pinned { reason: &'static str },
}

pub struct Follower {
    state: Follow,
    last_seq: u64,
    moved_at: Option<Instant>,
}

impl Follower {
    pub fn new(term: impl Into<String>) -> Self {
        Self { state: Follow::Following { term: term.into() }, last_seq: 0, moved_at: None }
    }

    /// Apply a snapshot; stale sequence numbers are dropped.
    pub fn apply(&mut self, seq: u64, cwd: &str) -> bool {
        if seq <= self.last_seq || cwd.is_empty() {
            return false;
        }
        self.last_seq = seq;
        match self.state {
            Follow::Following { .. } => {
                self.moved_at = Some(Instant::now());
                println!("follow -> {cwd} (seq {seq})");
                true
            }
            Follow::Pinned { reason } => {
                tracing::debug!(%reason, "pinned; ignoring background cd");
                false
            }
        }
    }

    pub fn pin(&mut self) {
        self.state = Follow::Pinned { reason: "manual" };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_stale_snapshots() {
        let mut f = Follower::new("term-1");
        assert!(f.apply(2, "/repo"));
        assert!(!f.apply(1, "/old"));
    }
}
"#;

const SRC_FILES: &[(&str, usize, i64)] = &[
    ("main.rs", 1_204, 2 * MIN),
    ("app.rs", 8_930, 40 * MIN),
    ("hot_cwd.rs", 0, 5 * MIN),
    ("files_view.rs", 23_411, 3 * HOUR),
    ("preview.rs", 15_872, 26 * HOUR),
    ("layout.rs", 6_120, 3 * DAY),
    ("theme.rs", 4_410, 5 * DAY),
    ("keymap.rs", 2_870, 12 * DAY),
    ("pty.rs", 19_650, 20 * DAY),
    ("rpc.rs", 7_734, 33 * DAY),
    ("shell_integration.zsh", 1_980, 41 * DAY),
    ("settings.toml", 712, 60 * DAY),
    ("protocol.json", 3_317, 70 * DAY),
    ("lib.rs", 980, 90 * DAY),
];

fn filler(n: usize) -> Vec<u8> {
    b"// fixture\n".iter().copied().cycle().take(n).collect()
}

/// Build the fixture filesystem.
pub fn build() -> Arc<MemVfs> {
    let v = MemVfs::new();
    let r = |p: &str| format!("{ROOT}/{p}");
    for (d, age) in [
        (".git", 2 * MIN),
        (".github", 9 * DAY),
        ("assets", 4 * DAY),
        ("crates", 25 * MIN),
        ("docs", 2 * DAY),
        ("scripts", 18 * DAY),
        ("src", 2 * MIN),
        ("target", 2 * MIN),
    ] {
        v.add_dir(&r(d), NOW_MS - age);
    }
    for (f, data, age) in [
        (".gitignore", filler(64), 120 * DAY),
        ("Cargo.lock", filler(148_213), 25 * MIN),
        ("Cargo.toml", filler(2_310), 25 * MIN),
        ("CHANGELOG.md", filler(9_842), 3 * HOUR),
        ("LICENSE", filler(1_071), 400 * DAY),
        ("README.md", README.as_bytes().to_vec(), 4 * MIN),
        (
            "benchmarks.csv",
            b"case,p50_ms,p99_ms\nkey_to_photon,2.1,3.8\nscroll_50k,4.2,7.9\n".to_vec(),
            50 * MIN,
        ),
        ("build.sh", filler(845), 7 * DAY),
        ("notes.md", filler(412), 8 * MIN),
        ("rustfmt.toml", filler(96), 200 * DAY),
        ("zenterm.svg", filler(4_096), 30 * DAY),
        ("release.tar.gz", filler(1_820_331), 6 * DAY),
    ] {
        v.add_file(&r(f), data, NOW_MS - age);
    }
    for (f, size, age) in SRC_FILES {
        let data = if *f == "hot_cwd.rs" {
            HOT_CWD_RS.as_bytes().to_vec()
        } else {
            filler(*size)
        };
        v.add_file(&r(&format!("src/{f}")), data, NOW_MS - age);
    }
    for c in [
        "zenterm-cwd",
        "zenterm-files-model",
        "zenterm-files-view",
        "zenterm-file-preview",
        "zenterm-view-api",
    ] {
        v.add_dir(&r(&format!("crates/{c}")), NOW_MS - 25 * MIN);
    }
    for i in 0..50_000usize {
        let ext = ["png", "json", "log", "csv"][i % 4];
        let size = (i * 7_919 % 900_000 + 300) as u64;
        v.add_sized_file(
            &format!("{BIG}/frame_{i:06}.{ext}"),
            size,
            NOW_MS - (i as i64 % 900) * HOUR,
        );
    }
    v
}

/// Git badges per directory (stand-in for the background `git status` overlay).
pub fn git_badges(dir: &str) -> BTreeMap<String, char> {
    let pairs: &[(&str, char)] = if dir == ROOT {
        &[
            ("README.md", 'M'),
            ("src", 'M'),
            ("CHANGELOG.md", 'A'),
            ("notes.md", '?'),
            ("benchmarks.csv", '?'),
            ("Cargo.toml", 'M'),
        ]
    } else if dir == format!("{ROOT}/src") {
        &[
            ("hot_cwd.rs", 'M'),
            ("files_view.rs", 'M'),
            ("preview.rs", 'A'),
            ("keymap.rs", '?'),
        ]
    } else {
        &[]
    };
    pairs.iter().map(|(n, c)| ((*n).to_string(), *c)).collect()
}
