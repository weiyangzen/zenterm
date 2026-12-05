//! LRN-006 fixture parity: replays `platform/learn_fixtures/hot_cwd/**.json` over [`HotCwdBus`].
//!
//! Each case is `{ id, home, steps: [{op, …}], expect: {level, connection, path, block} }`
//! (see `.b3/fixture_schema.md`). Step ops mirror the bus API with arguments as named fields:
//! `publish {u}`, `set_context {ctx}`, `set_focus {block}`, `remove_block {block}`,
//! `set_git_branch {block, branch}`. The resolved snapshot must match every `expect` key
//! (`level`, `connection`, `path`, `block`, and optionally `source`, `shell_state`,
//! `git_branch`); unknown keys fail the case. The first debounced subscriber message must
//! equal the immediate resolution.
//!
//! Skips (passing, with a notice) when `platform/learn_fixtures/` does not exist yet.
//! `ZT_LEARN_FIXTURES=<dir>` points at an alternative corpus root.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use zenterm_cwd::{
    ActiveContext, BlockId, ConnectionRef, CwdSource, HotCwdBus, HotCwdSnapshot, ResolutionLevel, ShellState,
    TermStateUpdate,
};

const GROUP: &str = "hot_cwd";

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

/// All cases of the group, or `None` (skip) when the corpus is absent.
fn load_cases() -> Option<Vec<(PathBuf, Value)>> {
    let root = fixtures_root();
    if !root.is_dir() {
        println!(
            "NOTICE: {} absent; LRN-006 {GROUP} fixture parity skipped",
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
        match v {
            Value::Array(items) => cases.extend(items.into_iter().map(|c| (f.clone(), c))),
            c => cases.push((f, c)),
        }
    }
    assert!(
        !cases.is_empty(),
        "no {GROUP} fixture cases under {}",
        dir.display()
    );
    Some(cases)
}

fn field<T: serde::de::DeserializeOwned>(id: &str, step: &Value, key: &str) -> T {
    serde_json::from_value(step.get(key).cloned().unwrap_or(Value::Null))
        .unwrap_or_else(|e| panic!("{id}: step {step}: field {key:?}: {e}"))
}

fn apply_step(id: &str, bus: &HotCwdBus, step: &Value) {
    let op = step["op"]
        .as_str()
        .unwrap_or_else(|| panic!("{id}: step without op: {step}"));
    match op {
        "publish" => bus.publish(field::<TermStateUpdate>(id, step, "u")),
        "set_context" => bus.set_context(field::<ActiveContext>(id, step, "ctx")),
        "set_focus" => bus.set_focus(field::<Option<BlockId>>(id, step, "block")),
        "remove_block" => bus.remove_block(&field::<BlockId>(id, step, "block")),
        "set_git_branch" => {
            bus.set_git_branch(&field::<BlockId>(id, step, "block"), field(id, step, "branch"));
        }
        other => panic!("{id}: unsupported op {other:?}"),
    }
}

fn check_expect(id: &str, snap: &HotCwdSnapshot, expect: &serde_json::Map<String, Value>) {
    for (key, want) in expect {
        match key.as_str() {
            "level" => {
                let want: ResolutionLevel =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: level: {e}"));
                assert_eq!(snap.level, want, "{id}: level");
            }
            "connection" => {
                let want: ConnectionRef = match want {
                    Value::String(s) => s
                        .parse()
                        .unwrap_or_else(|e| panic!("{id}: connection {s:?}: {e}")),
                    other => serde_json::from_value(other.clone())
                        .unwrap_or_else(|e| panic!("{id}: connection: {e}")),
                };
                assert_eq!(snap.connection, want, "{id}: connection");
            }
            "path" | "cwd" => assert_eq!(Some(snap.cwd.as_str()), want.as_str(), "{id}: path"),
            "block" | "block_id" => {
                let want: Option<BlockId> =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: block: {e}"));
                assert_eq!(snap.block_id, want, "{id}: block");
            }
            "source" => {
                let want: CwdSource =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: source: {e}"));
                assert_eq!(snap.source, want, "{id}: source");
            }
            "shell_state" => {
                let want: ShellState =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: shell_state: {e}"));
                assert_eq!(snap.shell_state, want, "{id}: shell_state");
            }
            "git_branch" => {
                let want: Option<String> =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: git_branch: {e}"));
                assert_eq!(snap.git_branch, want, "{id}: git_branch");
            }
            other => panic!("{id}: unsupported expect key {other:?}"),
        }
    }
}

fn check_case(id: &str, case: &Value) {
    let home = case["home"]
        .as_str()
        .unwrap_or_else(|| panic!("{id}: missing home"));
    let steps = case["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("{id}: steps must be an array"));
    let expect = case["expect"]
        .as_object()
        .unwrap_or_else(|| panic!("{id}: expect must be an object"));
    assert!(expect.contains_key("level"), "{id}: expect.level is required");

    let bus = HotCwdBus::with_debounce(home, Duration::ZERO);
    for step in steps {
        apply_step(id, &bus, step);
    }
    let snap = bus.resolve();
    check_expect(id, &snap, expect);
    if snap.level == ResolutionLevel::Home {
        assert_eq!(snap.cwd, home, "{id}: level-5 must be home");
    }

    let first = bus
        .subscribe()
        .recv_timeout(Duration::from_secs(1))
        .unwrap_or_else(|e| panic!("{id}: subscriber got no first snapshot: {e}"));
    assert_eq!(
        first, snap,
        "{id}: subscriber snapshot differs from immediate resolution"
    );
}

#[test]
fn hot_cwd_fixture_parity() {
    let Some(cases) = load_cases() else { return };
    let mut ids = std::collections::BTreeSet::new();
    for (file, case) in &cases {
        let id = case["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{}: case without id", file.display()));
        assert!(ids.insert(id.to_owned()), "duplicate fixture id {id}");
        check_case(id, case);
    }
    println!("LRN-006 {GROUP}: {} case(s) replayed", cases.len());
}
