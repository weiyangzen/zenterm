//! Unit-level tests of the desktop assembly (argument parsing, `zt` routing, backends,
//! golden fixtures).
#![forbid(unsafe_code)]

use serde_json::json;
use std::io::Read as _;
use std::time::{Duration, Instant};
use zenterm_desktop::app::{mode_of, spawn_argv, spec_argv};
use zenterm_desktop::hub::Hub;
use zenterm_desktop::zt::{META_ARGV, plan};
use zenterm_desktop::{Mode, golden, parse_mode};
use zenterm_term_view::{GridSize, PtyBackend as _};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockId, BlockSpec, Placement, TabId, TabKind, ThemeMode, Toast, ToastKind, WorkspaceId, view_kind,
};

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn modes_parse() {
    assert_eq!(parse_mode(&[]), Ok(Mode::Normal));
    assert_eq!(parse_mode(&args(&["-psn_0_1234"])), Ok(Mode::Normal));
    assert_eq!(
        parse_mode(&args(&["--probe", "flood"])),
        Ok(Mode::Probe("flood".into()))
    );
    assert_eq!(
        parse_mode(&args(&["--golden", "main", "--theme", "light"])),
        Ok(Mode::Golden { dark: false })
    );
    assert_eq!(
        parse_mode(&args(&["--golden", "main"])),
        Ok(Mode::Golden { dark: true })
    );
}

#[test]
fn bad_arguments_are_rejected() {
    for a in [
        &["--probe", "nope"][..],
        &["--golden", "other"],
        &["--golden", "main", "--theme", "blue"],
        &["--frobnicate"],
    ] {
        assert!(parse_mode(&args(a)).is_err(), "{a:?}");
    }
}

#[test]
fn view_opens_a_preview_of_the_path() {
    let r = plan(
        &Hub::default(),
        &json!({"verb": "view", "path": "/tmp/a.md", "block": "blk-1"}),
    );
    let Ok(HostRequest::OpenBlock { spec, placement }) = r else {
        panic!("expected OpenBlock, got {r:?}");
    };
    assert_eq!(spec.view, view_kind::PREVIEW);
    assert_eq!(spec.meta["file"], json!("/tmp/a.md"));
    assert_eq!(placement, Placement::SplitRight);
}

#[test]
fn notify_becomes_a_clean_toast() {
    let hub = Hub::default();
    let r = plan(
        &hub,
        &json!({"verb": "notify", "title": "build", "body": "ok\u{1b}[2J"}),
    );
    let toast = Toast {
        kind: ToastKind::Info,
        message: "build — ok[2J".into(),
    };
    assert_eq!(r, Ok(HostRequest::Notify(toast)));
    assert!(plan(&hub, &json!({"verb": "notify"})).is_err());
}

#[test]
fn focus_badge_and_meta_target_blocks() {
    let hub = Hub::default();
    let focus = plan(
        &hub,
        &json!({"verb": "focus", "target": "blk-9", "block": "blk-1"}),
    );
    assert_eq!(
        focus,
        Ok(HostRequest::FocusBlock {
            block_id: BlockId::new("blk-9")
        })
    );
    let badge = plan(
        &hub,
        &json!({"verb": "badge", "icon": "claude", "block": "blk-1"}),
    );
    assert_eq!(
        badge,
        Ok(HostRequest::HeaderChanged {
            block_id: BlockId::new("blk-1")
        })
    );
    let meta = plan(
        &hub,
        &json!({"verb": "meta.set", "target": "blk-2", "meta": {"k": 1}}),
    );
    assert_eq!(
        meta,
        Ok(HostRequest::HeaderChanged {
            block_id: BlockId::new("blk-2")
        })
    );
    assert!(plan(&hub, &json!({"verb": "focus"})).is_err());
}

#[test]
fn term_run_ssh_open_terminals() {
    let hub = Hub::default();
    let open = |req| match plan(&hub, &req) {
        Ok(HostRequest::OpenBlock { spec, .. }) => spec,
        other => panic!("{req} must open a terminal, got {other:?}"),
    };
    let run = open(json!({"verb": "run", "argv": ["cargo", "test"], "cwd": "/tmp"}));
    assert_eq!(
        (run.view.as_str(), run.cwd.as_deref()),
        (view_kind::TERM, Some("/tmp"))
    );
    assert_eq!(run.meta[META_ARGV], json!(["cargo", "test"]));
    let sh = open(json!({"verb": "run", "shell_cmd": "make -j8"}));
    assert_eq!(sh.meta[META_ARGV], json!(["/bin/sh", "-c", "make -j8"]));
    let ssh = open(json!({"verb": "ssh", "host": "prod-1", "user": "deploy", "port": 2222}));
    assert_eq!(ssh.meta[META_ARGV], json!(["ssh", "-p", "2222", "deploy@prod-1"]));
    assert!(open(json!({"verb": "term"})).meta.is_empty());
}

#[test]
fn hostile_requests_are_refused() {
    let hub = Hub::default();
    for req in [
        json!({"verb": "ssh", "host": "-oProxyCommand=sh"}),
        json!({"verb": "ssh", "host": "ok", "user": "a b"}),
        json!({"verb": "ssh", "host": "ok", "port": 70000}),
        json!({"verb": "run"}),
        json!({"verb": "getvar", "name": "AWS_SECRET_ACCESS_KEY"}),
        json!({"verb": "view"}),
        json!({"verb": "View", "path": "/etc/passwd"}),
    ] {
        assert!(plan(&hub, &req).is_err(), "{req}");
    }
}

#[test]
fn argv_meta_selects_an_explicit_process() {
    let mut spec = BlockSpec::new(BlockId::new("blk-1"), view_kind::TERM);
    assert_eq!(spec_argv(&spec), None);
    spec.meta.insert(META_ARGV.into(), json!(["echo", "hi"]));
    assert_eq!(spec_argv(&spec), Some(vec!["echo".into(), "hi".into()]));
    spec.meta.insert(META_ARGV.into(), json!([]));
    assert_eq!(spec_argv(&spec), None);
    spec.meta.insert(META_ARGV.into(), json!(["echo", 1]));
    assert_eq!(spec_argv(&spec), None);
}

#[test]
fn appearance_maps_to_theme() {
    assert_eq!(mode_of(gpui::WindowAppearance::VibrantDark), ThemeMode::Dark);
    assert_eq!(mode_of(gpui::WindowAppearance::Light), ThemeMode::Light);
}

#[test]
fn proc_pty_runs_argv() {
    let argv = vec!["/bin/echo".to_owned(), "zt-proc-ok".to_owned()];
    let spec = BlockSpec::new(BlockId::new("blk-proc"), view_kind::TERM)
        .with_cwd(std::env::temp_dir().to_string_lossy());
    let mut p = spawn_argv(&spec, &argv, GridSize::default()).expect("spawn");
    let mut r = p.take_reader().expect("reader");
    let (mut out, mut buf) = (Vec::new(), [0u8; 256]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !String::from_utf8_lossy(&out).contains("zt-proc-ok") {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    assert!(String::from_utf8_lossy(&out).contains("zt-proc-ok"));
    p.kill();
}

#[test]
fn golden_script_is_stable() {
    assert_eq!(golden::script(), golden::script());
    let s = String::from_utf8(golden::script()).expect("utf-8");
    assert!(s.contains("7;file://dev-mbp/Users/dev/Github/zenterm"));
    assert!(s.contains("你好"));
}

#[test]
fn golden_store_has_two_workspaces_and_a_worktree_tab() {
    let store = golden::seed().expect("seed");
    let wss = store.list_workspaces().expect("workspaces");
    assert_eq!(wss.len(), 2);
    assert!(wss.iter().any(|w| !w.connection.is_local()));
    let tabs = store.list_tabs(&WorkspaceId::new("ws-zenterm")).expect("tabs");
    assert!(tabs.iter().any(|t| matches!(t.kind, TabKind::GitWorktree { .. })));
    assert_eq!(
        store.list_blocks(&TabId::new("tab-main")).expect("blocks").len(),
        2
    );
}
