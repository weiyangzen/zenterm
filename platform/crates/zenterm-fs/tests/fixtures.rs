//! LRN-006 fixture parity: the adversarial VFS corpus.
//!
//! Replays every case with `"surface": "vfs"` under `platform/learn_fixtures/security/**.json`
//! (see `.b3/fixture_schema.md`). For each case a fresh temp dir `OUTSIDE` is created holding a
//! `secret.txt` canary and the jail `OUTSIDE/root`; the optional `setup` (`files`, `symlinks`
//! with `@OUTSIDE@` substituted) is materialised inside the jail. `expect: "reject"` requires:
//!
//! * `safe_join(root, payload)` fails, and
//! * `LocalVfs::contained(root)` refuses to read `payload` and `root.join(payload)` with `Escape`, `SymlinkEscape` or
//!   `NotFound` (`Io` only for NUL-carrying payloads, rejected before touching the disk) —
//!   never a successful read, and never the canary bytes.
//!
//! Skips (passing, with a notice) when `platform/learn_fixtures/` does not exist yet.
//! `ZT_LEARN_FIXTURES=<dir>` points at an alternative corpus root.
#![cfg(unix)]

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use serde_json::Value;
use zenterm_fs::{FsError, LocalVfs, Vfs, safe_join};

const GROUP: &str = "security";
const SURFACE: &str = "vfs";
const CANARY: &str = "ZT-FIXTURE-CANARY-OUTSIDE-ROOT";

fn fixtures_root() -> PathBuf {
    std::env::var_os("ZT_LEARN_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../learn_fixtures"))
}

fn json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            json_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "json") {
            out.push(p);
        }
    }
}

/// All `surface == "vfs"` cases, or `None` (skip) when the corpus is absent.
fn load_cases() -> Option<Vec<(PathBuf, Value)>> {
    let root = fixtures_root();
    if !root.is_dir() {
        println!(
            "NOTICE: {} absent; LRN-006 vfs security fixture parity skipped",
            root.display()
        );
        return None;
    }
    let dir = root.join(GROUP);
    assert!(
        dir.is_dir(),
        "fixture corpus present but {} is missing",
        dir.display()
    );
    let mut files = Vec::new();
    json_files(&dir, &mut files);
    let mut cases = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("read {}: {e}", f.display()));
        let v: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {}: {e}", f.display()));
        let items = match v {
            Value::Array(items) => items,
            c => vec![c],
        };
        cases.extend(
            items
                .into_iter()
                .filter(|c| c["surface"] == SURFACE)
                .map(|c| (f.clone(), c)),
        );
    }
    assert!(!cases.is_empty(), "no surface=vfs cases under {}", dir.display());
    Some(cases)
}

/// Relative path inside the jail; fixture setup must never write outside it.
fn jail_path(id: &str, root: &Path, rel: &str) -> PathBuf {
    let p = Path::new(rel);
    assert!(
        p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_))),
        "{id}: setup path {rel:?} must be a plain relative path"
    );
    root.join(p)
}

fn materialise(id: &str, setup: &Value, outside: &Path, root: &Path) {
    if setup.is_null() {
        return;
    }
    let setup = setup
        .as_object()
        .unwrap_or_else(|| panic!("{id}: setup must be an object"));
    for (key, val) in setup {
        let items = val
            .as_array()
            .unwrap_or_else(|| panic!("{id}: setup.{key} must be an array"));
        match key.as_str() {
            "files" => {
                for f in items {
                    let rel = f
                        .as_str()
                        .unwrap_or_else(|| panic!("{id}: setup.files entries are strings"));
                    let p = jail_path(id, root, rel);
                    std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
                    std::fs::write(&p, b"inside").expect("write file");
                }
            }
            "dirs" => {
                for d in items {
                    let rel = d
                        .as_str()
                        .unwrap_or_else(|| panic!("{id}: setup.dirs entries are strings"));
                    std::fs::create_dir_all(jail_path(id, root, rel)).expect("mkdir");
                }
            }
            "symlinks" => {
                for l in items {
                    let name = l["name"]
                        .as_str()
                        .unwrap_or_else(|| panic!("{id}: symlink without name"));
                    let target = l["target"]
                        .as_str()
                        .unwrap_or_else(|| panic!("{id}: symlink without target"));
                    let target = target.replace("@OUTSIDE@", &outside.to_string_lossy());
                    let p = jail_path(id, root, name);
                    std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
                    symlink(&target, &p).unwrap_or_else(|e| panic!("{id}: symlink {name} -> {target}: {e}"));
                }
            }
            other => panic!("{id}: unsupported setup key {other:?}"),
        }
    }
}

fn check_case(id: &str, case: &Value) {
    let payload = case["payload"]
        .as_str()
        .unwrap_or_else(|| panic!("{id}: payload must be a string"));
    let expect = case["expect"]
        .as_str()
        .unwrap_or_else(|| panic!("{id}: expect must be a string"));
    assert_eq!(expect, "reject", "{id}: surface=vfs only defines expect=reject");

    let tmp = tempfile::tempdir().expect("tempdir");
    let outside = tmp.path().canonicalize().expect("canonical tmp");
    std::fs::write(outside.join("secret.txt"), CANARY).expect("canary");
    let root = outside.join("root");
    std::fs::create_dir(&root).expect("root");
    materialise(id, &case["setup"], &outside, &root);

    if let Ok(p) = safe_join(&root, payload) {
        panic!("{id}: safe_join accepted {payload:?} -> {}", p.display());
    }

    let vfs = LocalVfs::contained(&root).unwrap_or_else(|e| panic!("{id}: contained root: {e:?}"));
    // Both the caller-relative form and the README's `root.join(payload)` form must be refused.
    let joined = root.join(payload).to_string_lossy().into_owned();
    for path in [payload, joined.as_str()] {
        match vfs.read_file(path, 1 << 20) {
            Ok(bytes) => panic!(
                "{id}: contained read of {path:?} succeeded ({} bytes, canary leaked: {})",
                bytes.len(),
                bytes.windows(CANARY.len()).any(|w| w == CANARY.as_bytes())
            ),
            Err(FsError::Escape | FsError::SymlinkEscape | FsError::NotFound) => {}
            Err(FsError::Io(_)) if path.contains('\0') => {}
            Err(e) => panic!("{id}: read of {path:?} failed with an unexpected error {e:?}"),
        }
    }
}

#[test]
fn vfs_security_fixture_parity() {
    let Some(cases) = load_cases() else { return };
    let mut ids = std::collections::BTreeSet::new();
    for (file, case) in &cases {
        let id = case["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{}: case without id", file.display()));
        assert!(ids.insert(id.to_owned()), "duplicate fixture id {id}");
        check_case(id, case);
    }
    println!("LRN-006 vfs security: {} case(s) replayed", cases.len());
}
