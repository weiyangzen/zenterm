//! Golden mode: `--golden main --theme dark|light` renders the assembled app over a fixture
//! store (two workspaces, one SSH-styled; Main tab = replayed terminal | files over an
//! embedded tree; a GitWorktree tab), opaque 1280×800, deterministic, then prints
//! `ZT_GOLDEN_READY` after the first painted frame and stays open until killed.

use crate::app::{fatal, term_factory};
use crate::hub::Hub;
use gpui::{App, Application};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use zenterm_config::Config;
use zenterm_core::{AccentToken, Block, LayoutRecord, Tab, Workspace};
use zenterm_cwd::HotCwdBus;
use zenterm_files_view::fixture::{MemVfs, SingleVfs};
use zenterm_files_view::{Clock, FilesView, FilesViewFactory, GitBadges, Pill};
use zenterm_layout::{Direction, LayoutAction, LayoutState};
use zenterm_store::Store;
use zenterm_term_view::shell::ShellKind;
use zenterm_term_view::{FakeBackend, GridSize, ViewOptions};
use zenterm_view_api::host::BlockViewFactory;
use zenterm_view_api::{
    BlockId, ConnectionRef, DesignTokens, TabId, TabKind, ThemeMode, WorkspaceId, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

/// Fixed home (never the real one).
pub const HOME: &str = "/Users/dev";
/// Fixture project root.
pub const ROOT: &str = "/Users/dev/Github/zenterm";
/// Fixed "now": 2026-03-14 10:00:00 UTC.
const NOW_MS: i64 = 1_773_482_400_000;
const MIN: i64 = 60_000;

fn osc(s: &str) -> String {
    format!("\x1b]{s}\x07")
}

/// One finished command block under a Powerline prompt.
fn block(cmd: &str, out: &[&str], code: i32) -> String {
    let mut s = format!(
        "{}\x1b[34;7m  ~/Github/zenterm \x1b[27;34;42m\u{E0B0}\x1b[49;32;7m ⎇ main \x1b[0m\x1b[32m\u{E0B0}\x1b[0m {cmd}\r\n",
        osc("16162;ready")
    );
    s.push_str(&osc(&format!("16162;running;{{\"cmd\":\"{cmd}\"}}")));
    for l in out {
        s.push_str(l);
        s.push_str("\r\n");
    }
    s.push_str(&osc(&format!("16162;exit;{{\"code\":{code}}}")));
    s
}

/// The replayed zsh session (shell integration included).
pub fn script() -> Vec<u8> {
    let mut s = osc(&format!("7;file://dev-mbp{ROOT}"));
    s.push_str(&osc("16162;meta;{\"shell\":\"zsh\",\"hascurcwd\":true}"));
    s.push_str(&block(
        "git status -sb",
        &[
            "\x1b[32m## main\x1b[0m...\x1b[31morigin/main\x1b[0m [ahead 2]",
            " \x1b[31mM\x1b[0m app/zenterm-desktop/src/app.rs",
            " \x1b[31mM\x1b[0m README.md",
            "\x1b[31m??\x1b[0m app/zenterm-desktop/tests/",
        ],
        0,
    ));
    s.push_str(&block(
        "ls --color",
        &["\x1b[1;34mapp\x1b[0m/  \x1b[1;34mplatform\x1b[0m/  \x1b[1;34mtargets\x1b[0m/  \x1b[1;34mverify\x1b[0m/  Cargo.toml  README.md  \x1b[32mbuild.sh\x1b[0m"],
        0,
    ));
    s.push_str(&block(
        "cargo test -p zenterm-desktop",
        &[
            "\x1b[1;32m    Finished\x1b[0m `test` profile [optimized] in 2.41s",
            "\x1b[1;32m     Running\x1b[0m unittests src/main.rs",
            "running 4 tests",
            "test zt::tests::notify_becomes_a_clean_toast ... \x1b[32mok\x1b[0m",
            "test zt::tests::hostile_requests_are_refused ... \x1b[32mok\x1b[0m",
            "test hub::tests::badge_overlays_header ... \x1b[32mok\x1b[0m",
            "test golden::tests::script_is_stable ... \x1b[32mok\x1b[0m",
            "",
            "test result: \x1b[32mok\x1b[0m. 4 passed; 0 failed; finished in 0.02s",
        ],
        0,
    ));
    s.push_str(&block(
        "echo \"你好, zenterm ─ 终端优先\"",
        &["你好, zenterm ─ 终端优先"],
        0,
    ));
    s.push_str(&block("cat missing.toml", &["cat: missing.toml: No such file or directory"], 1));
    s.push_str(&format!(
        "{}\x1b[34;7m  ~/Github/zenterm \x1b[27;34;42m\u{E0B0}\x1b[49;32;7m ⎇ main \x1b[0m\x1b[32m\u{E0B0}\x1b[0m ",
        osc("16162;ready")
    ));
    s.into_bytes()
}

/// The embedded files tree.
fn tree() -> Arc<MemVfs> {
    let v = MemVfs::new();
    for (d, age) in [
        (".github", 9 * 1440),
        ("app", 4),
        ("blueprints", 3 * 1440),
        ("platform", 50),
        ("targets", 25),
        ("verify", 2 * 1440),
    ] {
        v.add_dir(&format!("{ROOT}/{d}"), NOW_MS - age * MIN);
    }
    for (f, size, age) in [
        (".gitignore", 64, 120 * 1440),
        ("Cargo.lock", 148_213, 25),
        ("Cargo.toml", 2_310, 25),
        ("LICENSE", 1_071, 400 * 1440),
        ("README.md", 6_842, 4),
        ("build.sh", 845, 7 * 1440),
        ("deny.toml", 1_204, 30 * 1440),
        ("rustfmt.toml", 96, 200 * 1440),
    ] {
        v.add_sized_file(&format!("{ROOT}/{f}"), size, NOW_MS - age * MIN);
    }
    v
}

fn git(dir: &str) -> GitBadges {
    let pairs: &[(&str, char)] = if dir == ROOT {
        &[("app", 'M'), ("README.md", 'M'), ("deny.toml", 'A'), ("build.sh", '?')]
    } else {
        &[]
    };
    pairs.iter().map(|(n, c)| ((*n).to_owned(), *c)).collect()
}

/// `(block id, view kind, title)` of one pane.
pub type Pane<'a> = (&'a str, &'a str, &'a str);

/// Store one tab with its blocks and a layout (`ratio` splits the first two panes).
pub fn put_tab(store: &Store, ws: &Workspace, tab: Tab, panes: &[Pane<'_>], ratio: f32) -> anyhow::Result<()> {
    store.put_tab(&tab)?;
    let mut layout = LayoutState::new();
    let mut prev: Option<BlockId> = None;
    for (id, view, title) in panes {
        let mut b = Block::new(tab.id.clone(), view);
        b.id = BlockId::new(*id);
        b.connection = ws.connection.clone();
        b.cwd = Some(tab.root_path.clone());
        b.meta.insert("title".into(), (*title).into());
        store.put_block(&b)?;
        layout.apply(&LayoutAction::Insert {
            block: b.id.clone(),
            target: prev.clone(),
            dir: Direction::Right,
        })?;
        prev.get_or_insert(b.id);
    }
    if panes.len() > 1 {
        layout.apply(&LayoutAction::Resize { node: 1, ratio })?;
    }
    layout.apply(&LayoutAction::Focus {
        block: BlockId::new(panes[0].0),
    })?;
    store.put_layout(&LayoutRecord::new(tab.id.clone(), layout.to_json()))?;
    Ok(())
}

/// The fixture store.
pub fn seed() -> anyhow::Result<Arc<Store>> {
    let store = Arc::new(Store::open_in_memory()?);
    let ssh = ConnectionRef::Ssh {
        user: Some("deploy".into()),
        host: "prod-1".into(),
        port: None,
    };
    let mut local = Workspace::new(ROOT, ConnectionRef::Local, AccentToken::Cobalt);
    local.id = WorkspaceId::new("ws-zenterm");
    let mut remote = Workspace::new("/srv/api-gateway", ssh, AccentToken::Orchid);
    remote.id = WorkspaceId::new("ws-api");
    remote.order = 1;
    remote.attention = 2;
    let tab = |ws: &Workspace, id: &str, kind: TabKind, title: &str, root: &str, order: i64| {
        let mut t = Tab::new(ws.id.clone(), kind, title, root);
        t.id = TabId::new(id);
        t.order = order;
        t
    };
    let wt_root = format!("{ROOT}/.zenterm-worktrees/hot-cwd");
    let main = tab(&local, "tab-main", TabKind::Main, "main", ROOT, 0);
    let wt = tab(
        &local,
        "tab-wt",
        TabKind::GitWorktree {
            name: "hot-cwd".into(),
            branch: "hot-cwd".into(),
            root: wt_root.clone(),
        },
        "hot-cwd",
        &wt_root,
        1,
    );
    let api = tab(&remote, "tab-api", TabKind::Main, "main", "/srv/api-gateway", 0);
    for (ws, tabs) in [(&mut local, vec![&main, &wt]), (&mut remote, vec![&api])] {
        ws.created_ms = NOW_MS - 30 * 1440 * MIN + ws.order;
        ws.tab_order = tabs.iter().map(|t| t.id.clone()).collect();
        ws.active_tab = Some(tabs[0].id.clone());
        store.put_workspace(ws)?;
    }
    put_tab(
        &store,
        &local,
        main,
        &[("zsh", view_kind::TERM, "zsh"), ("blk-files", view_kind::FILES, "files")],
        0.5,
    )?;
    put_tab(&store, &local, wt, &[("blk-wt", view_kind::TERM, "cargo watch")], 1.0)?;
    put_tab(&store, &remote, api, &[("blk-api", view_kind::TERM, "zsh")], 1.0)?;
    let mut win = store.get_window()?;
    win.workspace_order = vec![local.id.clone(), remote.id.clone()];
    win.active_workspace = Some(local.id);
    store.put_window(&win)?;
    Ok(store)
}

/// Golden-mode factories: replayed terminals, fixture files.
fn golden_factories(hub: &Rc<Hub>) -> Vec<Rc<dyn BlockViewFactory>> {
    let bytes = script();
    let opts = ViewOptions {
        static_pointer: true,
        blink: false,
        home: Some(HOME.into()),
        reduce_motion: Some(true),
        settle_bytes: Some(bytes.len() as u64),
        spawn_size: Some(GridSize {
            rows: 40,
            cols: 96,
            ..GridSize::default()
        }),
        ..ViewOptions::default()
    };
    let backend = Arc::new(move |_: &zenterm_view_api::BlockSpec, _: GridSize| {
        Ok(Box::new(FakeBackend::replay(bytes.clone(), ShellKind::Zsh)) as Box<dyn zenterm_term_view::PtyBackend>)
    });
    let files = FilesViewFactory::default()
        .with_vfs(Arc::new(SingleVfs(tree())))
        .with_git(Arc::new(git))
        .with_clock(Clock::Fixed(NOW_MS))
        .with_static_pointer();
    vec![Rc::new(term_factory(hub, backend, opts)), Rc::new(files)]
}

/// Run golden mode.
pub fn run(dark: bool) {
    let mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
    let store = seed().unwrap_or_else(|e| fatal(&format!("seeding the golden store: {e:#}")));
    Application::new().run(move |cx: &mut App| {
        let hub = Rc::new(Hub::default());
        let mut config = Config::default();
        config.settings.theme = mode;
        config.settings.reduce_motion = Some(true);
        let registry = hub.registry(golden_factories(&hub));
        let mut deps = ShellDeps::new(store, HotCwdBus::new(HOME), registry, config);
        deps.tokens = DesignTokens::for_mode(mode);
        deps.home = Some(HOME.into());
        deps.style = WindowStyle {
            title: Some("zenterm golden main".into()),
            size: (1280.0, 800.0),
            opaque: true,
            ignore_hover: true,
        };
        let handle = match open_main_window(cx, deps) {
            Ok(h) => h,
            Err(e) => fatal(&format!("cannot open the golden window: {e:#}")),
        };
        // Deterministic: wait (bounded) until the files pane follows the replayed terminal
        // and finished listing, then report after the next painted frame.
        cx.spawn(async move |cx| {
            for _ in 0..300 {
                let settled = cx.update(|cx| {
                    hub.all::<FilesView>().iter().all(|(_, f)| {
                        let c = f.read(cx).controller();
                        !c.is_loading() && c.pill() == Pill::Following { label: "zsh".into() }
                    })
                });
                if settled.unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(10)).await;
            }
            let _ = handle.update(cx, |_, window, _| {
                window.refresh();
                window.on_next_frame(|window, _| {
                    window.on_next_frame(|_, _| crate::emit("ZT_GOLDEN_READY"));
                });
            });
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_stable() {
        assert_eq!(script(), script());
        let s = String::from_utf8(script()).expect("utf-8");
        assert!(s.contains("7;file://dev-mbp/Users/dev/Github/zenterm"));
        assert!(s.contains("你好"));
    }

    #[test]
    fn fixture_store_has_two_workspaces_and_a_worktree_tab() {
        let store = seed().expect("seed");
        let wss = store.list_workspaces().expect("workspaces");
        assert_eq!(wss.len(), 2);
        assert!(wss.iter().any(|w| !w.connection.is_local()));
        let tabs = store.list_tabs(&WorkspaceId::new("ws-zenterm")).expect("tabs");
        assert!(tabs.iter().any(|t| matches!(t.kind, TabKind::GitWorktree { .. })));
        let blocks = store.list_blocks(&TabId::new("tab-main")).expect("blocks");
        assert_eq!(blocks.len(), 2);
    }
}
