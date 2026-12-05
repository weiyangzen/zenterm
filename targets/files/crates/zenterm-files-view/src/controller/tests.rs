//! Controller behaviour tests (headless; no window).
use super::*;
use crate::fixture::{MemVfs, SingleVfs};
use zenterm_view_api::{ConnectionRef, CwdSource, ResolutionLevel};

fn snap(cwd: &str, state: ShellState, seq: u64) -> HotCwdSnapshot {
    HotCwdSnapshot {
        block_id: Some("term-1".into()),
        connection: ConnectionRef::Local,
        cwd: cwd.into(),
        git_branch: None,
        source: CwdSource::Osc7,
        level: ResolutionLevel::FocusedTerm,
        shell_state: state,
        seq,
    }
}

fn fs() -> Arc<MemVfs> {
    let v = MemVfs::new();
    v.add_file("/p/src/main.rs", "fn main() {}\n", 1_000);
    v.add_file("/p/README.md", "# Hi\n", 2_000);
    v.add_file("/p/Cargo.toml", "[package]\n", 3_000);
    v.add_dir("/q/docs", 4_000);
    v.add_file("/q/notes.txt", "x", 5_000);
    v
}

fn ctl(v: &Arc<MemVfs>, cwd: &str, state: ShellState) -> FilesController {
    let opts = ControllerOptions {
        clock: Clock::Fixed(10_000),
        ..Default::default()
    };
    FilesController::new(snap(cwd, state, 1), Arc::new(SingleVfs(v.clone())), opts)
}

fn has_focus(fx: &[UiEffect]) -> bool {
    fx.iter().any(|e| matches!(e, UiEffect::Focus(_)))
}

#[test]
fn hot_cwd_update_never_focuses() {
    let v = fs();
    let mut c = ctl(&v, "/p", ShellState::Ready);
    assert_eq!(c.model().location().1, "/p");
    // A background `cd` moves the explorer but never produces a focus effect.
    let fx = c.on_hot_tick(Some(snap("/q", ShellState::Ready, 2)));
    assert_eq!(c.model().location().1, "/q");
    assert!(fx.contains(&UiEffect::Changed));
    assert!(!has_focus(&fx), "hot-CWD update must not take focus: {fx:?}");
    // Not even while the user is typing in the filter or reading a file.
    let _ = c.open_filter();
    let _ = c.set_filter("no");
    let fx = c.on_hot_tick(Some(snap("/p", ShellState::Ready, 3)));
    assert!(!has_focus(&fx));
    let _ = c.activate(0);
    for (i, cwd) in ["/q", "/p", "/q"].into_iter().enumerate() {
        let fx = c.on_hot_tick(Some(snap(
            cwd,
            ShellState::Running { command: None },
            4 + i as u64,
        )));
        assert!(!has_focus(&fx));
    }
    // An unchanged snapshot is a no-op.
    assert!(
        c.on_hot_tick(Some(snap("/q", ShellState::Running { command: None }, 9)))
            .is_empty()
    );
    // User intents may focus.
    assert!(has_focus(&c.open_filter()));
}

#[test]
fn cd_here_disabled_when_busy() {
    let v = fs();
    let mut c = ctl(&v, "/p", ShellState::Ready);
    let cd = c.cd_here();
    assert!(cd.enabled());
    assert_eq!(
        cd,
        CdHere::Ready {
            block: "term-1".into(),
            cmd: BlockCommand::CdTo { path: "/p".into() }
        }
    );
    let busy = ShellState::Running {
        command: Some("cargo build".into()),
    };
    let _ = c.on_hot_tick(Some(snap("/p", busy, 2)));
    let cd = c.cd_here();
    assert!(!cd.enabled(), "busy terminal must disable cd");
    assert!(cd.offers_split());
    assert!(cd.tooltip().contains("busy") && cd.tooltip().contains("cargo build"));
    assert!(cd.tooltip().contains("Open split terminal here"));
    let spec = c.split_term_spec();
    assert_eq!(spec.view, "term");
    assert_eq!(spec.cwd.as_deref(), Some("/p"));
    assert_ne!(spec.block_id, c.split_term_spec().block_id);
    // No terminal-backed location at all → unavailable (still offers the split).
    let home = HotCwdSnapshot::home("/q", 1);
    let c2 = FilesController::new(home, Arc::new(SingleVfs(v.clone())), ControllerOptions::default());
    assert!(matches!(c2.cd_here(), CdHere::Unavailable { .. }));
    assert!(c2.cd_here().offers_split());
}

#[test]
fn visible_rows_only() {
    let v = MemVfs::new();
    for i in 0..50_000 {
        v.add_file(&format!("/big/file_{i:05}.log"), Vec::new(), 1_000);
    }
    let mut c = ctl(&v, "/big", ShellState::Ready);
    assert_eq!(c.len(), 50_000);
    let rows = c.rows(25_000..25_037);
    assert_eq!(rows.len(), 37, "only the requested window is materialized");
    assert_eq!(rows[0].index, 25_000);
    assert_eq!(rows[0].name.as_ref(), "file_25000.log");
    assert!(
        c.rows(49_990..60_000).len() == 10,
        "range is clamped to the listing"
    );
    assert!(c.rows(70_000..70_010).is_empty());
    let fx = c.select(25_010);
    assert!(fx.contains(&UiEffect::ScrollTo(25_010)));
    assert!(c.rows(25_010..25_011)[0].selected);
}

#[test]
fn pill_follow_pin_and_auto_pin() {
    let v = fs();
    let mut c = ctl(&v, "/p", ShellState::Ready);
    assert_eq!(
        c.pill(),
        Pill::Following {
            label: "term-1".into()
        }
    );
    let _ = c.navigate("/q");
    assert_eq!(c.pill(), Pill::Pinned { file: None });
    // Pinned: background cd is remembered but ignored.
    let _ = c.on_hot_tick(Some(snap("/p/src", ShellState::Ready, 5)));
    assert_eq!(c.model().location().1, "/q");
    // 1-click re-sync lands on the hot terminal.
    let fx = c.follow();
    assert!(fx.contains(&UiEffect::ClosePreview));
    assert_eq!(c.model().location().1, "/p/src");
    assert!(matches!(c.pill(), Pill::Following { .. }));
    // Opening a file auto-pins with its name.
    let _ = c.go_up();
    let _ = c.follow();
    let idx = (0..c.len())
        .find(|&i| c.rows(i..i + 1)[0].name.as_ref() == "main.rs")
        .unwrap();
    let fx = c.activate(idx);
    assert!(fx.contains(&UiEffect::OpenPreview("/p/src/main.rs".into())));
    assert_eq!(
        c.pill(),
        Pill::Pinned {
            file: Some("main.rs".into())
        }
    );
    let _ = c.close_preview();
    assert_eq!(c.pill(), Pill::Pinned { file: None });
    assert!(c.persist().1);
}

#[test]
fn following_pill_uses_the_terminal_title() {
    let v = fs();
    let mut c = ctl(&v, "/p", ShellState::Ready);
    let following = |label: &str| Pill::Following { label: label.into() };
    assert_eq!(c.pill_titled(Some("vim")), following("vim"));
    assert_eq!(
        c.pill_titled(None),
        following("term-1"),
        "falls back to the block id"
    );
    assert_eq!(c.pill_titled(Some("")), following("term-1"));
    assert_eq!(
        c.pill_titled(Some("a-very-long-process-name")).clone(),
        following(&truncate_tail("a-very-long-process-name", 16))
    );
    let _ = c.navigate("/q");
    assert_eq!(
        c.pill_titled(Some("vim")),
        Pill::Pinned { file: None },
        "pinned ignores titles"
    );
}

#[test]
fn rows_format_and_filter() {
    let v = fs();
    let opts = ControllerOptions {
        clock: Clock::Fixed(10_000 + 3 * 60_000),
        git: Some(Arc::new(|_dir: &str| {
            GitBadges::from([("README.md".to_string(), 'M')])
        })),
        ..Default::default()
    };
    let mut c = FilesController::new(snap("/p", ShellState::Ready, 1), Arc::new(SingleVfs(v)), opts);
    let rows = c.rows(0..10);
    let names: Vec<_> = rows.iter().map(|r| r.name.to_string()).collect();
    assert_eq!(names, ["src", "Cargo.toml", "README.md"]);
    assert_eq!(rows[0].size.as_ref(), "—");
    assert_eq!(rows[1].size.as_ref(), "10 B");
    assert_eq!(rows[2].badge, Some('M'));
    assert_eq!(rows[2].modified.as_ref(), "3 min ago");
    let _ = c.set_filter("rd");
    assert_eq!(c.len(), 1);
    assert_eq!(c.selected(), Some(0));
    let _ = c.close_filter();
    assert_eq!(c.len(), 3);
    let _ = c.sort_by(SortKey::Size);
    assert_eq!(c.rows(1..2)[0].name.as_ref(), "Cargo.toml");
    assert!(c.move_selection(1).contains(&UiEffect::ScrollTo(0)));
}

#[test]
fn shared_bus_follows_inside_the_debounce_window() {
    let v = fs();
    // A long debounce: only the leading edge is emitted during the test.
    let bus = zenterm_cwd::HotCwdBus::with_debounce("/", std::time::Duration::from_secs(5));
    let publish = |cwd: &str| {
        bus.publish(zenterm_view_api::TermStateUpdate {
            block_id: "term-1".into(),
            connection: ConnectionRef::Local,
            cwd: Some(cwd.into()),
            source: CwdSource::Osc7,
            shell_state: Some(ShellState::Ready),
            has_cur_cwd: true,
            agent_badge: None,
        });
    };
    publish("/p");
    bus.set_focus(Some("term-1".into()));
    let opts = ControllerOptions {
        bus: Some(bus.clone()),
        clock: Clock::Fixed(10_000),
        ..Default::default()
    };
    let mut c = FilesController::new(
        snap("/", ShellState::Ready, 0),
        Arc::new(SingleVfs(v.clone())),
        opts,
    );
    assert_eq!(c.model().location().1, "/p");
    publish("/q");
    let fx = c.on_hot_tick(None);
    assert_eq!(c.model().location().1, "/q", "undebounced resolution is followed");
    assert!(!has_focus(&fx), "a background follow never moves focus");
}
