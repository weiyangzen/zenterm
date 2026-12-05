#!/usr/bin/env bash
# CHR-001 oracle: zenterm-workspace-model (zenpi two-layer model, argv-only git worktree, dirty guard).
. "$(dirname "$0")/../lib/env.sh"; . verify/lib/blackbox.sh
[ -f targets/chrome/crates/zenterm-workspace-model/Cargo.toml ] || zt_fail "missing crate"
zt_crate_checks zenterm-workspace-model
zt_step "unsafe audit" python3 verify/lib/unsafe_audit.py zenterm-workspace-model
if grep -rnE 'Command::new\("(sh|bash|zsh)"\)|"-c"' targets/chrome/crates/zenterm-workspace-model/src; then zt_fail "shell interpolation for git (argv only)"; fi
zt_ok "argv-only git invocation"
T="$(mktemp -d /tmp/ztchr.XXXX)"; trap 'rm -rf "$T"' EXIT
cat > "$T/deps.toml" <<'EOF'
zenterm-workspace-model = { path = "@ROOT@/targets/chrome/crates/zenterm-workspace-model" }
zenterm-store = { path = "@ROOT@/platform/crates/zenterm-store" }
zenterm-core = { path = "@ROOT@/platform/crates/zenterm-core" }
zenterm-view-api = { path = "@ROOT@/platform/crates/zenterm-view-api" }
tempfile = "3"
EOF
cat > "$T/t.rs" <<'EOF'
use std::process::Command;
use std::sync::Arc;
use zenterm_core::*;
use zenterm_store::Store;
use zenterm_workspace_model::*;

fn git_repo() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let g = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(d.path()).args(a).output().unwrap().status.success(), "git {a:?}");
    g(&["init", "-q", "-b", "main"]); g(&["config", "user.email", "t@t"]); g(&["config", "user.name", "t"]);
    std::fs::write(d.path().join("README"), "x").unwrap(); g(&["add", "."]); g(&["commit", "-qm", "init"]);
    d
}
fn model() -> (Arc<Store>, WorkspaceModel) { let s = Arc::new(Store::open_in_memory().unwrap()); (s.clone(), WorkspaceModel::load(s).unwrap()) }

#[test]
fn worktree_name_validation() {
    for ok in ["feat-pty", "v1.2", "fix_42", "A", &"a".repeat(48)] { assert!(validate_worktree_name(ok).is_ok(), "{ok}"); }
    for bad in ["", "a b", "a;rm -rf /", "$(touch x)", "`x`", "../x", "..", "a..b", "-oops", ".hidden", "x.lock", "HEAD", &"a".repeat(49), "naïve", "a/b", "a\nb"] {
        assert!(validate_worktree_name(bad).is_err(), "{bad:?} must be rejected");
    }
}

#[test]
fn layer1_open_select_limit_close_quit() {
    let (_s, mut m) = model();
    let r1 = git_repo(); let r2 = git_repo();
    let a = match m.open_folder(r1.path(), ConnectionRef::Local).unwrap() { OpenOutcome::Opened(id) => id, o => panic!("{o:?}") };
    let again = m.open_folder(&r1.path().join("."), ConnectionRef::Local).unwrap();
    assert!(matches!(again, OpenOutcome::Selected(ref id) if *id == a), "duplicate folder selects existing");
    let b = match m.open_folder(r2.path(), ConnectionRef::Local).unwrap() { OpenOutcome::Opened(id) => id, o => panic!("{o:?}") };
    assert_eq!(m.workspaces().len(), 2);
    assert_eq!(m.tabs(&a).len(), 1);
    assert!(matches!(m.tabs(&a)[0].kind, TabKind::Main));
    m.rename(&a, "zenterm").unwrap();
    assert!(m.rename(&a, &"x".repeat(33)).is_err());
    assert!(m.rename(&a, "bad\u{1b}[2J").is_err());
    m.reorder(&[b.clone(), a.clone()]).unwrap();
    assert_eq!(m.workspaces()[0].id, b);
    match m.close_workspace(&b, false).unwrap() { CloseOutcome::Closed { next_active } => assert_eq!(next_active, Some(a.clone())), o => panic!("{o:?}") }
    assert!(matches!(m.close_workspace(&a, false).unwrap(), CloseOutcome::NeedsQuitConfirmation), "last workspace needs confirmation");
    assert_eq!(m.workspaces().len(), 1, "unconfirmed close keeps the last workspace");
    assert!(matches!(m.close_workspace(&a, true).unwrap(), CloseOutcome::QuitRequested));
    let ev = m.drain_events();
    assert!(ev.iter().any(|e| matches!(e, TwoLayerChromeEvent::WorkspaceSelectedExisting { .. })));
    assert!(ev.iter().any(|e| matches!(e, TwoLayerChromeEvent::QuitRequested)));
}

#[test]
fn max_workspaces() {
    let (_s, mut m) = model();
    let base = tempfile::tempdir().unwrap();
    for i in 0..MAX_WORKSPACES { let p = base.path().join(format!("p{i}")); std::fs::create_dir(&p).unwrap(); assert!(matches!(m.open_folder(&p, ConnectionRef::Local).unwrap(), OpenOutcome::Opened(_))); }
    let p = base.path().join("overflow"); std::fs::create_dir(&p).unwrap();
    assert!(matches!(m.open_folder(&p, ConnectionRef::Local).unwrap(), OpenOutcome::LimitReached));
    assert_eq!(MAX_WORKSPACES, 64);
}

#[test]
fn layer2_term_and_worktree_tabs() {
    let (store, mut m) = model();
    let r = git_repo();
    let ws = match m.open_folder(r.path(), ConnectionRef::Local).unwrap() { OpenOutcome::Opened(id) => id, o => panic!("{o:?}") };
    let t = m.new_term_tab(&ws).unwrap();
    let wt = m.new_worktree_tab(&ws, "feat-pty").unwrap();
    let wt_dir = r.path().canonicalize().unwrap().join(".zenterm-worktrees/feat-pty");
    assert!(wt_dir.join("README").exists(), "git worktree created");
    let tab = m.tabs(&ws).into_iter().find(|x| x.id == wt).unwrap();
    assert!(matches!(tab.kind, TabKind::GitWorktree { ref branch, .. } if branch == "feat-pty"));
    let pwn = std::env::temp_dir().join("zt-pwned-chr");
    let _ = std::fs::remove_file(&pwn);
    for evil in ["x; touch /tmp/zt-pwned-chr", "$(touch /tmp/zt-pwned-chr)", "../escape", "-b", "--help"] {
        assert!(m.new_worktree_tab(&ws, evil).is_err(), "{evil}");
    }
    assert!(!pwn.exists(), "no command injection");
    assert!(!r.path().join("escape").exists() && !r.path().parent().unwrap().join("escape").exists());
    // dirty guard
    std::fs::write(wt_dir.join("wip.txt"), "uncommitted").unwrap();
    assert!(matches!(m.close_tab(&wt, false).unwrap(), TabCloseOutcome::RefusedDirty { changed_files } if changed_files >= 1));
    assert!(wt_dir.join("wip.txt").exists(), "refusal keeps data");
    let main = m.tabs(&ws).into_iter().find(|x| matches!(x.kind, TabKind::Main)).unwrap();
    assert!(matches!(m.close_tab(&main.id, true).unwrap(), TabCloseOutcome::RefusedMain));
    assert!(matches!(m.close_tab(&t, false).unwrap(), TabCloseOutcome::Closed));
    m.activate_tab(&wt).unwrap();
    m.rename_tab(&wt, "pty work").unwrap();
    m.bump_attention(&ws); m.bump_attention(&ws);
    assert_eq!(m.active().unwrap().attention, 2);
    m.clear_attention(&ws);
    // persistence: reload from the same store
    let m2 = WorkspaceModel::load(store).unwrap();
    assert_eq!(m2.workspaces().len(), 1);
    assert_eq!(m2.active_tab(&ws).unwrap().id, wt);
    assert_eq!(m2.tabs(&ws).len(), 2);
}
EOF
zt_blackbox chr_workspace_model "$T/deps.toml" "$T/t.rs"
zt_validate_stack
echo "PASS gate_chr_workspace_model"
