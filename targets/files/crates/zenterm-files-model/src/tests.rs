//! Model-level behaviour tests (state machine, history, actions, mutations).
use crate::{FilesModel, FollowState, VfsFactory};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_cwd::{ActiveContext, HotCwdBus, RootRef};
use zenterm_fs::{FsError, LocalVfs, Vfs};
use zenterm_view_api::{
    BlockCommand, BlockId, ConnectionRef, CwdSource, HostError, ResolutionLevel, ShellState, TermStateUpdate,
    view_kind,
};

struct LocalOnly;
impl VfsFactory for LocalOnly {
    fn vfs_for(&self, c: &ConnectionRef) -> Result<Arc<dyn Vfs>, FsError> {
        if c.is_local() {
            Ok(Arc::new(LocalVfs::new()))
        } else {
            Err(FsError::Unsupported)
        }
    }
}

fn ssh() -> ConnectionRef {
    ConnectionRef::Ssh {
        user: None,
        host: "box".into(),
        port: None,
    }
}

fn upd(block: &str, conn: ConnectionRef, cwd: &str, st: ShellState) -> TermStateUpdate {
    TermStateUpdate {
        block_id: block.into(),
        connection: conn,
        cwd: Some(cwd.into()),
        source: CwdSource::Osc7,
        shell_state: Some(st),
        has_cur_cwd: true,
        agent_badge: None,
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for d in ["a", "b", "c"] {
            std::fs::create_dir(root.join(d)).unwrap();
        }
        std::fs::write(root.join("a/file.txt"), "x").unwrap();
        Self { _dir: dir, root }
    }
    fn p(&self, rel: &str) -> String {
        if rel.is_empty() {
            return self.root.to_string_lossy().into_owned();
        }
        self.root.join(rel).to_string_lossy().into_owned()
    }
}

fn model_at(bus: &Arc<HotCwdBus>) -> FilesModel {
    FilesModel::new(bus.clone(), Arc::new(LocalOnly))
}

fn ctx(tab_root: Option<&str>, terms: &[&str]) -> ActiveContext {
    ActiveContext {
        workspace: None,
        tab: tab_root.map(|r| RootRef {
            id: "tab".into(),
            connection: ConnectionRef::Local,
            root: r.into(),
            git_branch: None,
        }),
        tab_term_blocks: terms.iter().map(|t| BlockId::from(*t)).collect(),
    }
}

#[test]
fn home_only_when_nothing_else_exists() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p(""));
    let m = model_at(&bus);
    assert_eq!(m.hot().level, ResolutionLevel::Home);
    assert_eq!(m.location().1, f.p(""));
    bus.set_context(ctx(Some(&f.p("c")), &[]));
    let m = model_at(&bus);
    assert_eq!(m.hot().level, ResolutionLevel::TabRoot);
    assert_eq!(m.location().1, f.p("c"), "tab root beats home");
    assert_eq!(m.visible_len(), 0);
    assert!(m.last_error().is_none());
}

#[test]
fn close_file_keeps_pin_until_follow() {
    let f = Fixture::new();
    let bus = HotCwdBus::new("/nonexistent-home");
    bus.set_context(ctx(None, &["t1"]));
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("a"), ShellState::Ready));
    bus.set_focus(Some("t1".into()));
    let mut m = model_at(&bus);
    assert_eq!(m.visible_len(), 1, "new() lists best-effort");
    m.open_file(&f.p("a/file.txt"));
    assert_eq!(m.opened_file(), Some(f.p("a/file.txt").as_str()));
    m.close_file();
    assert_eq!(m.state(), &FollowState::ManualPinned);
    assert_eq!(m.opened_file(), None);
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("b"), ShellState::Ready));
    assert!(!m.on_hot_cwd(bus.resolve()));
    assert_eq!(m.location().1, f.p("a"));
    m.close_file();
    assert_eq!(m.state(), &FollowState::ManualPinned);
    m.follow();
    assert!(m.is_following());
    assert_eq!(m.location().1, f.p("b"));
}

#[test]
fn stale_snapshots_are_dropped_and_drain_coalesces() {
    let f = Fixture::new();
    let bus = HotCwdBus::with_debounce("/nonexistent-home", Duration::ZERO);
    bus.set_context(ctx(None, &["t1"]));
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("a"), ShellState::Ready));
    bus.set_focus(Some("t1".into()));
    let mut m = model_at(&bus);
    let old = bus.resolve();
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("b"), ShellState::Ready));
    assert!(m.on_hot_cwd(bus.resolve()));
    assert!(!m.on_hot_cwd(old), "older seq ignored");
    assert_eq!(m.location().1, f.p("b"));

    let rx = m.subscribe();
    for d in ["a", "c"] {
        bus.publish(upd("t1", ConnectionRef::Local, &f.p(d), ShellState::Ready));
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    while m.location().1 != f.p("c") && Instant::now() < deadline {
        m.drain(&rx);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(m.location().1, f.p("c"), "newest snapshot wins");
}

#[test]
fn history_forward_and_go_up() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    assert!(!m.can_back());
    m.navigate(&f.p("b")).unwrap();
    m.navigate(&format!("{}/../c/.", f.p("b"))).unwrap();
    assert_eq!(m.location().1, f.p("c"), "lexically normalized");
    assert!(m.back());
    assert_eq!(m.location().1, f.p("b"));
    assert!(m.forward());
    assert_eq!(m.location().1, f.p("c"));
    assert!(!m.forward());
    assert!(m.go_up().unwrap());
    assert_eq!(m.location().1, f.p(""));
    let crumbs = m.breadcrumbs();
    assert_eq!(crumbs.last().map(|c| c.1.clone()), Some(f.p("")));
}

#[test]
fn failed_navigation_leaves_model_unchanged() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    assert_eq!(m.navigate(&f.p("missing")), Err(FsError::NotFound));
    assert!(
        m.navigate(&f.p("a/file.txt")).is_err(),
        "files are not directories"
    );
    assert_eq!(m.navigate("~"), Err(FsError::Escape));
    assert!(m.is_following());
    assert_eq!(m.location().1, f.p("a"));
    assert!(!m.can_back());
    assert_eq!(m.navigate_on(&ssh(), "/srv"), Err(FsError::Unsupported));
}

#[test]
fn unreachable_hot_location_records_error() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    bus.set_context(ctx(None, &["r1"]));
    bus.publish(upd("r1", ssh(), "/srv/app", ShellState::Ready));
    bus.set_focus(Some("r1".into()));
    assert!(m.on_hot_cwd(bus.resolve()), "follows to the ssh location");
    assert_eq!(m.location(), (ssh(), "/srv/app".to_string()));
    assert_eq!(m.last_error(), Some(&FsError::Unsupported));
    assert!(m.entries().is_empty());
    assert!(m.git_status().is_empty());
    assert_eq!(m.refresh(), Err(FsError::Unsupported));
}

#[test]
fn cd_hot_term_requires_terminal_and_same_connection() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    assert_eq!(
        m.cd_hot_term_here(),
        Err(HostError::Unsupported),
        "home is not terminal-backed"
    );
    bus.set_context(ctx(None, &["r1"]));
    bus.publish(upd("r1", ssh(), "/srv", ShellState::Ready));
    bus.set_focus(Some("r1".into()));
    m.pin();
    m.on_hot_cwd(bus.resolve());
    assert_eq!(
        m.cd_hot_term_here(),
        Err(HostError::Unsupported),
        "cross-connection"
    );
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("b"), ShellState::Unknown));
    bus.set_focus(Some("t1".into()));
    m.on_hot_cwd(bus.resolve());
    assert_eq!(
        m.cd_hot_term_here(),
        Err(HostError::TerminalBusy),
        "unknown is not ready"
    );
    bus.publish(upd("t1", ConnectionRef::Local, &f.p("b"), ShellState::Ready));
    m.on_hot_cwd(bus.resolve());
    assert_eq!(
        m.cd_hot_term_here(),
        Ok((BlockId::from("t1"), BlockCommand::CdTo { path: f.p("a") }))
    );
    let spec = m.split_term_here(BlockId::from("n1"));
    assert_eq!(spec.view, view_kind::TERM);
    assert_eq!(spec.cwd, Some(f.p("a")));
    assert_eq!(spec.connection, ConnectionRef::Local);
}

#[test]
fn filter_hidden_and_sort_via_model() {
    let f = Fixture::new();
    std::fs::write(f.root.join(".dot"), "").unwrap();
    std::fs::write(f.root.join("big.bin"), vec![0u8; 64]).unwrap();
    let bus = HotCwdBus::new(f.p(""));
    let mut m = model_at(&bus);
    assert!(!m.show_hidden());
    assert_eq!(m.all_entries().len(), 5);
    assert_eq!(m.visible_len(), 4);
    m.sort_by(crate::SortKey::Size, true);
    assert_eq!(m.sort(), (crate::SortKey::Size, true));
    assert_eq!(m.visible_entry(3).map(|e| e.name.as_str()), Some("big.bin"));
    m.set_filter("bg");
    assert_eq!(m.filter(), "bg");
    assert_eq!(m.visible().count(), 1);
    m.set_filter("");
    m.toggle_hidden();
    assert!(m.entries().iter().any(|e| e.name == ".dot"));
}

#[test]
fn contained_mutations() {
    let f = Fixture::new();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    let d = m.create_dir("new").unwrap();
    assert!(Path::new(&d).is_dir());
    assert!(m.entries().iter().any(|e| e.name == "new"), "re-listed");
    let p = m.create_file("note.md").unwrap();
    assert!(Path::new(&p).is_file());
    assert!(m.create_file("note.md").is_err(), "never replaces");
    let r = m.rename_entry("note.md", "renamed.md").unwrap();
    assert!(Path::new(&r).is_file() && !Path::new(&p).exists());
    assert!(m.rename_entry("renamed.md", "file.txt").is_err(), "no clobber");
    for bad in ["../b", "..", "x/y", "", "a\0"] {
        assert_eq!(m.create_dir(bad), Err(FsError::Escape), "{bad:?}");
        assert_eq!(m.trash(bad), Err(FsError::Escape), "{bad:?}");
    }
    m.delete_permanently("new").unwrap();
    assert!(!Path::new(&d).exists());
    assert!(m.visible().all(|e| e.name != "new"));
}

#[cfg(unix)]
#[test]
fn mutations_never_follow_symlinks_out() {
    let f = Fixture::new();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), f.root.join("a/out")).unwrap();
    let bus = HotCwdBus::new(f.p("a"));
    let mut m = model_at(&bus);
    assert!(m.create_file("out").is_err(), "no write through a symlink");
    m.delete_permanently("out").unwrap();
    assert!(outside.path().exists(), "only the link was removed");
}

#[test]
fn git_overlay_through_model() {
    if std::process::Command::new("git")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let f = Fixture::new();
    let ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&f.root)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        return;
    }
    let bus = HotCwdBus::new(f.p(""));
    let mut m = model_at(&bus);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut badges = m.git_status();
    while badges.is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        badges = m.git_status();
    }
    assert_eq!(badges.get("a"), Some(&'?'), "{badges:?}");
    m.navigate(&f.p("b")).unwrap();
    assert!(
        !m.git_status().contains_key("a"),
        "old directory's badges never leak"
    );
}
