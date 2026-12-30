//! Unit-level tests of the desktop assembly (argument parsing, `zt` routing, backends,
//! golden fixtures).
#![forbid(unsafe_code)]

use serde_json::json;
use zenterm_desktop::app::{apply_font_settings, spec_argv};
use zenterm_desktop::zt::{META_ARGV, plan};
use zenterm_desktop::{Mode, StartupOverrides, golden, parse_cli, parse_mode};
use zenterm_view_api::host::HostRequest;
use zenterm_view_api::{
    BlockId, BlockSpec, DesignTokens, HostError, LayoutControl, LayoutZone, Placement, ResizeTarget,
    TabControl, TabId, TabKind, Toast, ToastKind, WorkspaceId, view_kind,
};

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn modes_parse() {
    assert_eq!(parse_mode(&[]), Ok(Mode::Normal));
    assert_eq!(parse_mode(&args(&["-psn_0_1234"])), Ok(Mode::Normal));
    assert_eq!(parse_mode(&args(&["--probe", "flood"])), Ok(Mode::Probe("flood".into())));
    assert_eq!(parse_mode(&args(&["--probe", "extreme-scale"])), Ok(Mode::Probe("extreme-scale".into())));
    assert_eq!(parse_mode(&args(&["--probe", "zenpi-models"])), Ok(Mode::Probe("zenpi-models".into())));
    assert_eq!(
        parse_mode(&args(&["--golden", "main", "--theme", "light"])),
        Ok(Mode::Golden { dark: false })
    );
    assert_eq!(parse_mode(&args(&["--golden", "main"])), Ok(Mode::Golden { dark: true }));
    let (mode, ov) = parse_cli(&args(&[
        "--max-mounted-panes",
        "64",
        "--max-visible-tiles",
        "24",
        "--nofile-limit",
        "32768",
        "--ring-bytes",
        "524288",
    ]))
    .expect("cli overrides");
    assert_eq!(mode, Mode::Normal);
    assert_eq!(
        ov,
        StartupOverrides {
            max_mounted_panes: Some(64),
            max_visible_tiles: Some(24),
            nofile_limit: Some(32_768),
            ring_bytes: Some(524_288),
        }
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
    let r = plan(&json!({"verb": "view", "path": "/tmp/a.md", "block": "blk-1"}));
    let Ok(HostRequest::OpenBlock { spec, placement }) = r else {
        panic!("expected OpenBlock, got {r:?}");
    };
    assert_eq!(spec.view, view_kind::PREVIEW);
    assert_eq!(spec.meta["file"], json!("/tmp/a.md"));
    assert_eq!(placement, Placement::SplitRight);
}

#[test]
fn notify_becomes_a_clean_toast() {
    let r = plan(&json!({"verb": "notify", "title": "build", "body": "ok\u{1b}[2J"}));
    let toast = Toast { kind: ToastKind::Info, message: "build — ok[2J".into() };
    assert_eq!(r, Ok(HostRequest::Notify(toast)));
    assert!(plan(&json!({"verb": "notify"})).is_err());
}

#[test]
fn focus_badge_and_meta_target_blocks() {
    let focus = plan(&json!({"verb": "focus", "target": "blk-9", "block": "blk-1"}));
    assert_eq!(focus, Ok(HostRequest::FocusBlock { block_id: BlockId::new("blk-9") }));
    let badge = plan(&json!({"verb": "badge", "icon": "claude", "block": "blk-1"}));
    assert_eq!(badge, Ok(HostRequest::HeaderChanged { block_id: BlockId::new("blk-1") }));
    let meta = plan(&json!({"verb": "meta.set", "target": "blk-2", "meta": {"k": 1}}));
    assert_eq!(meta, Ok(HostRequest::HeaderChanged { block_id: BlockId::new("blk-2") }));
    assert!(plan(&json!({"verb": "focus"})).is_err());
}

#[test]
fn term_run_ssh_open_terminals() {
    let open = |req| match plan(&req) {
        Ok(HostRequest::OpenBlock { spec, .. }) => spec,
        other => panic!("{req} must open a terminal, got {other:?}"),
    };
    let run = open(json!({"verb": "run", "argv": ["cargo", "test"], "cwd": "/tmp"}));
    assert_eq!((run.view.as_str(), run.cwd.as_deref()), (view_kind::TERM, Some("/tmp")));
    assert_eq!(run.meta[META_ARGV], json!(["cargo", "test"]));
    let sh = open(json!({"verb": "run", "shell_cmd": "make -j8"}));
    let expected_sh = if cfg!(windows) {
        json!(["cmd.exe", "/C", "make -j8"])
    } else {
        json!(["/bin/sh", "-c", "make -j8"])
    };
    assert_eq!(sh.meta[META_ARGV], expected_sh);
    let ssh = open(json!({"verb": "ssh", "host": "prod-1", "user": "deploy", "port": 2222}));
    assert_eq!(ssh.meta[META_ARGV], json!(["ssh", "-p", "2222", "deploy@prod-1"]));
    assert!(open(json!({"verb": "term"})).meta.is_empty());
}

#[test]
fn hostile_requests_are_refused() {
    for req in [
        json!({"verb": "ssh", "host": "-oProxyCommand=sh"}),
        json!({"verb": "ssh", "host": "ok", "user": "a b"}),
        json!({"verb": "ssh", "host": "ok", "port": 70000}),
        json!({"verb": "run"}),
        json!({"verb": "getvar", "name": "AWS_SECRET_ACCESS_KEY"}),
        json!({"verb": "view"}),
        json!({"verb": "View", "path": "/etc/passwd"}),
    ] {
        assert!(plan(&req).is_err(), "{req}");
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
    assert_eq!(store.list_blocks(&TabId::new("tab-main")).expect("blocks").len(), 2);
}

#[test]
fn v14_placement_grid_layout_tab_and_close_plans() {
    // Explicit root-down placement without target/tab maps to OpenBlock with SplitRootDown.
    let r = plan(&json!({"verb": "run", "argv": ["echo", "bottom"], "placement": "root-down"})).unwrap();
    match r {
        HostRequest::OpenBlock { placement, .. } => assert_eq!(placement, Placement::SplitRootDown),
        other => panic!("expected OpenBlock(SplitRootDown), got {other:?}"),
    }

    // Targeted open with tab_title maps to OpenBlockTargeted.
    let r = plan(&json!({
        "verb": "term",
        "placement": "new-tab",
        "tab_title": "W03",
        "target_block": "blk-1",
    }))
    .unwrap();
    match r {
        HostRequest::OpenBlockTargeted { placement, target_block, tab_title, .. } => {
            assert_eq!(placement, Placement::NewTab);
            assert_eq!(target_block, Some(BlockId::new("blk-1")));
            assert_eq!(tab_title.as_deref(), Some("W03"));
        }
        other => panic!("expected OpenBlockTargeted, got {other:?}"),
    }

    // Atomic grid plan + ZENTERM_* env rejection.
    let r = plan(&json!({
        "verb": "grid",
        "rows": 2,
        "cols": 6,
        "new_tab": true,
        "tab_title": "W03",
        "specs": [{"argv": ["echo", "1"]}, {"shell_cmd": "echo 2"}]
    }))
    .unwrap();
    match r {
        HostRequest::OpenGrid { rows, cols, specs, new_tab, tab_title } => {
            assert_eq!((rows, cols, specs.len(), new_tab), (2, 6, 2, true));
            assert_eq!(tab_title.as_deref(), Some("W03"));
        }
        other => panic!("expected OpenGrid, got {other:?}"),
    }
    assert!(
        plan(&json!({
            "verb": "grid",
            "rows": 1,
            "cols": 1,
            "specs": [{"argv": ["sh"], "env": {"ZENTERM_BLOCK": "evil"}}]
        }))
        .is_err()
    );

    // Move, layout resize/optimize, close, tab.
    assert_eq!(
        plan(&json!({"verb": "move", "block": "b1", "target": "b2", "zone": "center"})).unwrap(),
        HostRequest::LayoutOp {
            tab_id: None,
            op: LayoutControl::Move {
                block: BlockId::new("b1"),
                target: BlockId::new("b2"),
                zone: LayoutZone::Center,
            }
        }
    );
    assert_eq!(
        plan(&json!({"verb": "layout", "action": "resize", "target_block": "b1", "ratio": 0.35})).unwrap(),
        HostRequest::LayoutOp {
            tab_id: None,
            op: LayoutControl::Resize { target: ResizeTarget::Block(BlockId::new("b1")), ratio: 0.35 }
        }
    );
    assert_eq!(
        plan(&json!({"verb": "close", "blocks": ["b1"]})).unwrap(),
        HostRequest::CloseBlock { block_id: BlockId::new("b1") }
    );
    assert_eq!(
        plan(&json!({"verb": "tab", "action": "switch", "target": "W03"})).unwrap(),
        HostRequest::TabOp { op: TabControl::Focus { tab_id: TabId::new("W03") } }
    );
}

#[test]
fn v141_send_refused_by_inband_plan_and_font_settings_wired() {
    // In-band / async `plan` must NEVER allow `send`, even with valid args.
    let err = plan(&json!({"verb": "send", "block": "blk-1", "text": "echo hi", "enter": true}))
        .expect_err("send must be refused outside authenticated UDS");
    assert!(matches!(err, HostError::Refused(_)));

    // Typography settings wire cleanly into DesignTokens.
    let mut tokens = DesignTokens::dark();
    let settings = zenterm_config::Settings {
        font_family: Some("JetBrainsMono Nerd Font".into()),
        font_size: 14.5,
        font_fallbacks: vec!["Symbols Nerd Font Mono".into()],
        ..zenterm_config::Settings::default()
    };
    apply_font_settings(&mut tokens, &settings);
    assert_eq!(tokens.typography.mono_family, "JetBrainsMono Nerd Font");
    assert_eq!(tokens.typography.mono_size, 14.5);
    assert_eq!(tokens.typography.mono_fallbacks, vec!["Symbols Nerd Font Mono"]);
}

#[test]
fn v184_grid_pin_back_and_call_plan_contract() {
    // UDS-only commands `call`, `pane`, and `workspace` must be refused by in-band `plan`.
    for req in [
        json!({"verb": "call", "grid_num": 3}),
        json!({"verb": "pane", "action": "pin", "target": "blk-1"}),
        json!({"verb": "workspace", "action": "pin", "workspace": "ws-1"}),
    ] {
        let err = plan(&req).expect_err("must be refused outside authenticated UDS");
        assert!(matches!(err, HostError::Refused(_)), "{req} -> {err:?}");
    }
    // `tab pin|unpin|back` map cleanly to `TabControl::{Pin, SendToBack}`.
    assert_eq!(
        plan(&json!({"verb": "tab", "action": "pin", "target": "page-2"})).unwrap(),
        HostRequest::TabOp {
            op: TabControl::Pin {
                tab_id: TabId::new("page-2"),
                pinned: true,
            }
        }
    );
    assert_eq!(
        plan(&json!({"verb": "tab", "action": "unpin", "target": "page-2"})).unwrap(),
        HostRequest::TabOp {
            op: TabControl::Pin {
                tab_id: TabId::new("page-2"),
                pinned: false,
            }
        }
    );
    assert_eq!(
        plan(&json!({"verb": "tab", "action": "back", "target": "page-2"})).unwrap(),
        HostRequest::TabOp {
            op: TabControl::SendToBack {
                tab_id: TabId::new("page-2"),
            }
        }
    );
}
