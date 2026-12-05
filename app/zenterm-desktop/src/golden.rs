//! Golden mode: `--golden main --theme dark|light` renders the assembled app over a fixture
//! store (two workspaces, one SSH-styled; Main tab = replayed terminal | files over an
//! embedded tree; a GitWorktree tab), opaque 1280×800, deterministic, then prints
//! `ZT_GOLDEN_READY` after the first painted frame and stays open until killed.
//!
//! The replayed session and the files tree are data: `fixtures/golden-session.txt` (`$ cmd`
//! starts a command block, `? n` sets its exit code, `\e` is ESC) and
//! `fixtures/golden-tree.txt` (`name[/] age-minutes size git-badge`).

use crate::{app::fatal, app::term_factory, hub::Hub};
use gpui::{App, Application};
use std::{rc::Rc, sync::Arc};
use zenterm_core::{AccentToken, Block, LayoutRecord, Tab, Workspace};
use zenterm_files_view::fixture::{MemVfs, SingleVfs};
use zenterm_files_view::{Clock, FilesView, FilesViewFactory, GitBadges, Pill};
use zenterm_layout::{Direction, LayoutAction, LayoutState};
use zenterm_store::Store;
use zenterm_term_view::{FakeBackend, GridSize, PtyBackend, ViewOptions, shell::ShellKind};
use zenterm_view_api::{BlockId, BlockSpec, ConnectionRef, DesignTokens, TabId, TabKind, ThemeMode};
use zenterm_view_api::{WorkspaceId, view_kind};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

/// Fixed home (never the real one).
pub const HOME: &str = "/Users/dev";
/// Fixture project root.
pub const ROOT: &str = "/Users/dev/Github/zenterm";
/// Fixed "now": 2026-03-14 10:00:00 UTC.
const NOW_MS: i64 = 1_773_482_400_000;
const MIN: i64 = 60_000;
const PROMPT: &str =
    "\x1b[34;7m  ~/Github/zenterm \x1b[27;34;42m\u{E0B0}\x1b[49;32;7m ⎇ main \x1b[0m\x1b[32m\u{E0B0}\x1b[0m ";

fn osc(s: &str) -> String {
    format!("\x1b]{s}\x07")
}

/// The replayed zsh session (shell integration included) under a Powerline prompt.
pub fn script() -> Vec<u8> {
    let prompt = osc("16162;ready") + PROMPT;
    let mut s =
        osc(&format!("7;file://dev-mbp{ROOT}")) + &osc("16162;meta;{\"shell\":\"zsh\",\"hascurcwd\":true}");
    let mut code = None;
    // A final empty `$ ` closes the last block and leaves the cursor at a fresh prompt.
    for line in include_str!("../fixtures/golden-session.txt").replace("\\e", "\x1b").lines().chain(["$ "]) {
        if let Some(cmd) = line.strip_prefix("$ ") {
            if let Some(c) = code.replace(0) {
                s += &osc(&format!("16162;exit;{{\"code\":{c}}}"));
            }
            s += &prompt;
            if !cmd.is_empty() {
                s += &format!("{cmd}\r\n{}", osc(&format!("16162;running;{{\"cmd\":\"{cmd}\"}}")));
            }
        } else if let Some(c) = line.strip_prefix("? ") {
            code = c.parse().ok();
        } else {
            s += &format!("{line}\r\n");
        }
    }
    s.into_bytes()
}

/// The embedded files tree and its git badges.
fn tree() -> (Arc<MemVfs>, GitBadges) {
    let (vfs, mut git) = (MemVfs::new(), GitBadges::new());
    for line in include_str!("../fixtures/golden-tree.txt").lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let [name, age, size, badge] = f[..] else { continue };
        let mtime = NOW_MS - age.parse::<i64>().unwrap_or(0) * MIN;
        match name.strip_suffix('/') {
            Some(dir) => vfs.add_dir(&format!("{ROOT}/{dir}"), mtime),
            None => vfs.add_sized_file(&format!("{ROOT}/{name}"), size.parse().unwrap_or(0), mtime),
        }
        if let Some(c) = badge.chars().next().filter(|c| *c != '-') {
            git.insert(name.trim_end_matches('/').to_owned(), c);
        }
    }
    (vfs, git)
}

/// `(block id, view kind, title)` of one pane.
pub type Pane<'a> = (&'a str, &'a str, &'a str);

/// Store one tab with its blocks and a layout (`ratio` splits the first two panes).
pub fn put_tab(
    store: &Store, ws: &Workspace, tab: Tab, panes: &[Pane<'_>], ratio: f32,
) -> anyhow::Result<()> {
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
    layout.apply(&LayoutAction::Focus { block: BlockId::new(panes[0].0) })?;
    store.put_layout(&LayoutRecord::new(tab.id.clone(), layout.to_json()))?;
    Ok(())
}

/// The fixture store.
pub fn seed() -> anyhow::Result<Arc<Store>> {
    let store = Arc::new(Store::open_in_memory()?);
    let ssh = ConnectionRef::Ssh { user: Some("deploy".into()), host: "prod-1".into(), port: None };
    let mut local = Workspace::new(ROOT, ConnectionRef::Local, AccentToken::Cobalt);
    local.id = WorkspaceId::new("ws-zenterm");
    let mut remote = Workspace::new("/srv/api-gateway", ssh, AccentToken::Orchid);
    (remote.id, remote.order, remote.attention) = (WorkspaceId::new("ws-api"), 1, 2);
    let tab = |ws: &Workspace, id: &str, kind: TabKind, title: &str, root: &str, order: i64| {
        let mut t = Tab::new(ws.id.clone(), kind, title, root);
        (t.id, t.order) = (TabId::new(id), order);
        t
    };
    let wt_root = format!("{ROOT}/.zenterm-worktrees/hot-cwd");
    let main = tab(&local, "tab-main", TabKind::Main, "main", ROOT, 0);
    let kind =
        TabKind::GitWorktree { name: "hot-cwd".into(), branch: "hot-cwd".into(), root: wt_root.clone() };
    let wt = tab(&local, "tab-wt", kind, "hot-cwd", &wt_root, 1);
    let api = tab(&remote, "tab-api", TabKind::Main, "main", "/srv/api-gateway", 0);
    for (ws, tabs) in [(&mut local, vec![&main, &wt]), (&mut remote, vec![&api])] {
        ws.created_ms = NOW_MS - 30 * 1440 * MIN + ws.order;
        ws.tab_order = tabs.iter().map(|t| t.id.clone()).collect();
        ws.active_tab = Some(tabs[0].id.clone());
        store.put_workspace(ws)?;
    }
    let main_panes = [("zsh", view_kind::TERM, "zsh"), ("blk-files", view_kind::FILES, "files")];
    put_tab(&store, &local, main, &main_panes, 0.5)?;
    put_tab(&store, &local, wt, &[("blk-wt", view_kind::TERM, "cargo watch")], 1.0)?;
    put_tab(&store, &remote, api, &[("blk-api", view_kind::TERM, "zsh")], 1.0)?;
    let mut win = store.get_window()?;
    win.workspace_order = vec![local.id.clone(), remote.id.clone()];
    win.active_workspace = Some(local.id);
    store.put_window(&win)?;
    Ok(store)
}

/// Run golden mode.
pub fn run(dark: bool) {
    let mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
    let store = seed().unwrap_or_else(|e| fatal(&format!("seeding the golden store: {e:#}")));
    Application::new().run(move |cx: &mut App| {
        let hub = Rc::new(Hub::default());
        let mut config = zenterm_config::Config::default();
        (config.settings.theme, config.settings.reduce_motion) = (mode, Some(true));
        // Replayed terminals (settled on the whole script) and fixture files.
        let bytes = script();
        let opts = ViewOptions {
            home: Some(HOME.into()),
            reduce_motion: Some(true),
            settle_bytes: Some(bytes.len() as u64),
            spawn_size: Some(GridSize { rows: 40, cols: 96, ..GridSize::default() }),
            ..crate::app::quiet_opts()
        };
        let backend = Arc::new(move |_: &BlockSpec, _: GridSize| {
            Ok(Box::new(FakeBackend::replay(bytes.clone(), ShellKind::Zsh)) as Box<dyn PtyBackend>)
        });
        let (vfs, git) = tree();
        let files = FilesViewFactory::default()
            .with_vfs(Arc::new(SingleVfs(vfs)))
            .with_git(Arc::new(move |dir: &str| if dir == ROOT { git.clone() } else { GitBadges::new() }))
            .with_clock(Clock::Fixed(NOW_MS))
            .with_static_pointer();
        let mut registry = zenterm_view_api::host::BlockViewRegistry::new();
        registry.register(Rc::new(term_factory(&hub, backend, opts)));
        registry.register(Rc::new(files));
        let mut deps = ShellDeps::new(store, zenterm_cwd::HotCwdBus::new(HOME), registry, config);
        (deps.tokens, deps.home) = (DesignTokens::for_mode(mode), Some(HOME.into()));
        let (title, size) = (Some("zenterm golden main".into()), (1280.0, 800.0));
        deps.style = WindowStyle { title, size, opaque: true, ignore_hover: true };
        let handle = open_main_window(cx, deps)
            .and_then(|h| hub.bind(h, cx).map(|()| h))
            .unwrap_or_else(|e| fatal(&format!("cannot open the golden window: {e:#}")));
        // Deterministic: wait (bounded) until the files pane follows the replayed terminal
        // and finished listing, then report after the next painted frame.
        cx.spawn(async move |cx| {
            let following = Pill::Following { label: "zsh".into() };
            crate::probe::until(cx, 3_000, |cx| {
                let c = |f: &gpui::Entity<FilesView>| f.read(cx).controller();
                hub.all::<FilesView>().iter().all(|(_, f)| !c(f).is_loading() && c(f).pill() == following)
            })
            .await;
            let _ = handle.update(cx, |_, window, _| {
                window.refresh();
                window.on_next_frame(|window, _| window.on_next_frame(|_, _| crate::emit("ZT_GOLDEN_READY")));
            });
        })
        .detach();
    });
}
