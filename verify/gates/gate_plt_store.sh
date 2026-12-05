#!/usr/bin/env bash
# PLT-002 oracle: zenterm-core + zenterm-store (0600 WAL, prepared statements, 2-layer schema).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
for c in zenterm-core zenterm-store; do [ -f "platform/crates/$c/Cargo.toml" ] || zt_fail "missing crate $c"; done
zt_crate_checks zenterm-core zenterm-store
zt_step "unsafe audit core/store" python3 verify/lib/unsafe_audit.py zenterm-core zenterm-store
# prepared statements only: no SQL assembled with format!/concat
if grep -rnE 'format!\([^)]*(SELECT|INSERT|UPDATE|DELETE|PRAGMA [a-z_]+ *= *\{)' platform/crates/zenterm-store/src | grep -v '^\s*//' ; then zt_fail "SQL built with format!"; fi
grep -rq 'bundled' platform/crates/zenterm-store/Cargo.toml || zt_fail "rusqlite must use bundled sqlite"
if grep -rniE 'waveterm\.db|db_waveobj|migrations-wstore' platform/crates/zenterm-store/src; then zt_fail "legacy waveterm schema baggage (DEC-06)"; fi
zt_ok "store source policy"
T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
rusqlite = { version = "*", features = ["bundled"] }
tempfile = "3"
serde_json = "1"
EOF
cat > "$T/t.rs" <<'EOF'
use std::os::unix::fs::PermissionsExt;
use zenterm_core::*;
use zenterm_store::Store;

fn mode(p: &std::path::Path) -> u32 { std::fs::metadata(p).unwrap().permissions().mode() & 0o777 }

#[test]
fn file_permissions_and_wal() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("nested/data/zenterm.db");
    let s = Store::open(&db).unwrap();
    let w = Workspace::new("/tmp/proj", ConnectionRef::Local, AccentToken::Sage);
    s.put_workspace(&w).unwrap();
    assert_eq!(mode(&db), 0o600, "db must be 0600");
    assert_eq!(mode(db.parent().unwrap()), 0o700, "data dir must be 0700");
    for ext in ["-wal", "-shm"] {
        let p = db.with_file_name(format!("zenterm.db{ext}"));
        if p.exists() { assert_eq!(mode(&p), 0o600, "{ext} must be 0600"); }
    }
    let c = rusqlite::Connection::open(&db).unwrap();
    let jm: String = c.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(jm.to_lowercase(), "wal");
    assert_eq!(s.schema_version().unwrap(), 1);
}

#[test]
fn two_layer_crud_and_cascade() {
    let s = Store::open_in_memory().unwrap();
    let mut w = Workspace::new("/Users/x/Github/zenterm", ConnectionRef::Local, AccentToken::Cobalt);
    w.display_alias = Some("zenterm".into());
    s.put_workspace(&w).unwrap();
    let main = Tab::new(w.id.clone(), TabKind::Main, "main", "/Users/x/Github/zenterm");
    let wt = Tab::new(w.id.clone(), TabKind::GitWorktree { name: "feat-pty".into(), branch: "feat-pty".into(), root: "/Users/x/Github/zenterm/.zenterm-worktrees/feat-pty".into() }, "feat-pty", "/Users/x/Github/zenterm/.zenterm-worktrees/feat-pty");
    s.put_tab(&main).unwrap(); s.put_tab(&wt).unwrap();
    let b = Block::new(main.id.clone(), "term");
    s.put_block(&b).unwrap();
    s.put_layout(&LayoutRecord { tab_id: main.id.clone(), tree: serde_json::json!({"root": null}), version: 0 }).unwrap();
    let got = s.get_workspace(&w.id).unwrap().unwrap();
    assert_eq!(got.display_alias.as_deref(), Some("zenterm"));
    assert_eq!(got.accent, AccentToken::Cobalt);
    assert_eq!(s.list_tabs(&w.id).unwrap().len(), 2);
    let gt = s.get_tab(&wt.id).unwrap().unwrap();
    assert!(matches!(gt.kind, TabKind::GitWorktree { ref name, .. } if name == "feat-pty"));
    assert_eq!(s.list_blocks(&main.id).unwrap().len(), 1);
    assert!(s.find_workspace_by_root(&ConnectionRef::Local, "/Users/x/Github/zenterm").unwrap().is_some());
    assert!(s.find_workspace_by_root(&"ssh://box".parse().unwrap(), "/Users/x/Github/zenterm").unwrap().is_none());
    s.delete_workspace(&w.id).unwrap();
    assert!(s.get_workspace(&w.id).unwrap().is_none());
    assert!(s.get_tab(&main.id).unwrap().is_none(), "tabs cascade");
    assert!(s.get_block(&b.id).unwrap().is_none(), "blocks cascade");
    assert!(s.get_layout(&main.id).unwrap().is_none(), "layouts cascade");
}

#[test]
fn ordering_versions_window_jobs() {
    let s = Store::open_in_memory().unwrap();
    let mut ids = vec![];
    for (i, o) in [3i64, 1, 2].iter().enumerate() {
        let mut w = Workspace::new(format!("/p{i}"), ConnectionRef::Local, AccentToken::nth(i));
        w.order = *o; s.put_workspace(&w).unwrap(); ids.push(w);
    }
    let l: Vec<i64> = s.list_workspaces().unwrap().iter().map(|w| w.order).collect();
    assert_eq!(l, vec![1, 2, 3]);
    let v0 = s.get_workspace(&ids[0].id).unwrap().unwrap().version;
    s.put_workspace(&ids[0]).unwrap();
    assert!(s.get_workspace(&ids[0].id).unwrap().unwrap().version > v0, "version bumps on put");
    let mut win = s.get_window().unwrap();
    win.active_workspace = Some(ids[1].id.clone());
    win.workspace_order = ids.iter().map(|w| w.id.clone()).collect();
    s.put_window(&win).unwrap();
    assert_eq!(s.get_window().unwrap().active_workspace, Some(ids[1].id.clone()));
    let j = Job { id: new_id("job"), block_id: None, cmd: vec!["sleep".into(), "1".into()], cwd: "/tmp".into(), connection: ConnectionRef::Local, status: JobStatus::Exited { code: 3 }, created_ms: now_ms(), meta: MetaMap::new(), version: 0 };
    s.put_job(&j).unwrap();
    assert!(matches!(s.get_job(&j.id).unwrap().unwrap().status, JobStatus::Exited { code: 3 }));
    assert_eq!(s.list_jobs().unwrap().len(), 1);
    s.delete_job(&j.id).unwrap();
    assert!(s.list_jobs().unwrap().is_empty());
    s.checkpoint().unwrap();
}

#[test]
fn hostile_strings_roundtrip_and_no_injection() {
    let s = Store::open_in_memory().unwrap();
    let evil = "'; DROP TABLE workspaces; -- \" \\ 你好 \u{202e}";
    let mut w = Workspace::new(format!("/tmp/{evil}"), ConnectionRef::Local, AccentToken::Coral);
    w.display_alias = Some(evil.into());
    w.meta.insert("k'\"".into(), serde_json::json!(evil));
    s.put_workspace(&w).unwrap();
    let got = s.get_workspace(&w.id).unwrap().unwrap();
    assert_eq!(got.display_alias.as_deref(), Some(evil));
    assert_eq!(got.root_path, format!("/tmp/{evil}"));
    assert_eq!(got.meta.get("k'\""), Some(&serde_json::json!(evil)));
    assert_eq!(s.list_workspaces().unwrap().len(), 1, "table survived");
}

#[test]
fn concurrent_threads() {
    let d = tempfile::tempdir().unwrap();
    let s = std::sync::Arc::new(Store::open(&d.path().join("z.db")).unwrap());
    let hs: Vec<_> = (0..8).map(|i| { let s = s.clone(); std::thread::spawn(move || {
        for k in 0..25 { let w = Workspace::new(format!("/t{i}/{k}"), ConnectionRef::Local, AccentToken::Teal); s.put_workspace(&w).unwrap(); }
    })}).collect();
    for h in hs { h.join().unwrap(); }
    assert_eq!(s.list_workspaces().unwrap().len(), 200);
}

#[test]
fn ids_are_prefixed_and_unique() {
    let a = new_id("ws"); let b = new_id("ws");
    assert!(a.starts_with("ws-") && a != b);
}
EOF
zt_blackbox plt_store "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_plt_store"
