//! LRN-006 fixture parity: replays `platform/learn_fixtures/layout/**.json`.
//!
//! Each case is `{ id, actions: [LayoutAction], expect: { … } }` (see `.b3/fixture_schema.md`).
//! Every action is applied in order. With `expect.error`, every action but the last succeeds and
//! the last fails with that variant, leaving the state unchanged; without it, all succeed
//! (`platform/learn_fixtures/README.md`). The final state is checked against `leaf_count`,
//! `focused`, `magnified`, `ephemeral`, `blocks`, `root_ratio` and `validate`, and must
//! survive a JSON round trip. Unknown `expect` keys fail the case so nothing goes unchecked.
//!
//! Skips (passing, with a notice) when `platform/learn_fixtures/` does not exist yet.
//! `ZT_LEARN_FIXTURES=<dir>` points at an alternative corpus root.

use std::path::{Path, PathBuf};

use serde_json::Value;
use zenterm_layout::{LayoutAction, LayoutError, LayoutNode, LayoutState};

const GROUP: &str = "layout";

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

/// `"LastBlock"` for `LayoutError::LastBlock(..)`.
fn variant(e: &LayoutError) -> String {
    let dbg = format!("{e:?}");
    dbg.split(['(', ' ', '{']).next().unwrap_or_default().to_owned()
}

fn opt_str(v: &Value, id: &str, key: &str) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => panic!("{id}: expect.{key} must be a string or null, got {other}"),
    }
}

fn check_case(id: &str, case: &Value) {
    let actions: Vec<LayoutAction> = serde_json::from_value(case["actions"].clone())
        .unwrap_or_else(|e| panic!("{id}: actions do not deserialize: {e}"));
    let expect = case["expect"]
        .as_object()
        .unwrap_or_else(|| panic!("{id}: expect must be an object"));

    let mut state = LayoutState::new();
    let mut errors = Vec::new();
    for (i, a) in actions.iter().enumerate() {
        let before = state.clone();
        if let Err(e) = state.apply(a) {
            assert_eq!(state, before, "{id}: failed action #{i} ({e}) mutated the state");
            errors.push((i, variant(&e)));
        }
    }
    match expect.get("error") {
        Some(Value::String(want)) => {
            // README: every action before the last succeeds; the last fails with `want`.
            let last = actions
                .len()
                .checked_sub(1)
                .unwrap_or_else(|| panic!("{id}: no actions"));
            assert_eq!(
                errors,
                vec![(last, want.clone())],
                "{id}: only the last action may fail, with {want}"
            );
        }
        Some(Value::Null) | None => assert!(errors.is_empty(), "{id}: unexpected errors {errors:?}"),
        Some(other) => panic!("{id}: expect.error must be a variant name, got {other}"),
    }

    for (key, want) in expect {
        let ok_str = |b: Option<&zenterm_layout::BlockId>| b.map(|b| b.as_str().to_owned());
        match key.as_str() {
            "error" => {}
            "leaf_count" => {
                let n = want
                    .as_u64()
                    .unwrap_or_else(|| panic!("{id}: leaf_count must be a number"));
                assert_eq!(state.blocks().len() as u64, n, "{id}: leaf_count");
            }
            "focused" => assert_eq!(ok_str(state.focused()), opt_str(want, id, key), "{id}: focused"),
            "magnified" => assert_eq!(
                ok_str(state.magnified.as_ref()),
                opt_str(want, id, key),
                "{id}: magnified"
            ),
            "ephemeral" => assert_eq!(
                ok_str(state.ephemeral.as_ref()),
                opt_str(want, id, key),
                "{id}: ephemeral"
            ),
            "blocks" => {
                let want: Vec<String> =
                    serde_json::from_value(want.clone()).unwrap_or_else(|e| panic!("{id}: blocks: {e}"));
                let got: Vec<String> = state.blocks().iter().map(|b| b.as_str().to_owned()).collect();
                assert_eq!(got, want, "{id}: block order");
            }
            "root_ratio" => {
                let want = want
                    .as_f64()
                    .unwrap_or_else(|| panic!("{id}: root_ratio must be a number"));
                match &state.root {
                    Some(LayoutNode::Split { ratio, .. }) => {
                        assert!(
                            (f64::from(*ratio) - want).abs() < 1e-6,
                            "{id}: root ratio {ratio} != {want}"
                        );
                    }
                    other => panic!("{id}: root_ratio expected but root is {other:?}"),
                }
            }
            "validate" => match (want.as_str(), state.validate()) {
                (Some("ok"), Ok(())) => {}
                (Some("ok"), Err(e)) => panic!("{id}: validate failed: {e}"),
                (Some(v), Err(e)) => assert_eq!(variant(&e), v, "{id}: validate error"),
                (Some(v), Ok(())) => panic!("{id}: expected validate error {v}, got ok"),
                (None, _) => panic!("{id}: validate must be \"ok\" or a variant name"),
            },
            other => panic!("{id}: unsupported expect key {other:?}"),
        }
    }

    let round =
        LayoutState::from_json(&state.to_json()).unwrap_or_else(|e| panic!("{id}: json round trip: {e}"));
    assert_eq!(round, state, "{id}: json round trip changed the state");
}

#[test]
fn layout_fixture_parity() {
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
