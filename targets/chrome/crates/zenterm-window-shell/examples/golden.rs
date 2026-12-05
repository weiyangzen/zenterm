//! Golden scenes for the window shell (protocol: `.b3/leaf_contract.md` "Golden scenes").
//!
//! ```text
//! cargo run -p zenterm-window-shell --example golden -- --scene <S> --theme dark|light
//! ```
//!
//! Scenes: `ws1`, `ws4`, `ws12` (Layer-1 overflow), `worktree` (Main + TermTab + two
//! GitWorktree pills, one busy), `split` (4 panes, focus ring, 60 % inactive headers, rail),
//! `zoom` (`Cmd+M` magnified pane). The window is opaque, 1280×800, deterministic (fixture
//! store seeded in memory, fixed ids, Reduce Motion on, pointer hover ignored, stub
//! factories only), and prints `ZT_GOLDEN_READY` after the first painted frame.
#![forbid(unsafe_code)]

use gpui::{
    AnyView, App, AppContext, Application, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, div, px,
};
use std::io::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use zenterm_config::Config;
use zenterm_core::{AccentToken, Block, LayoutRecord, Tab, Workspace};
use zenterm_cwd::HotCwdBus;
use zenterm_layout::{Direction, LayoutAction, LayoutState};
use zenterm_store::Store;
use zenterm_view_api::host::{BlockView, BlockViewFactory, BlockViewRegistry, ShellHostApi};
use zenterm_view_api::{
    BlockHeader, BlockId, BlockSpec, BlockStatus, ConnectionRef, DesignTokens, TabId, TabKind, ThemeMode,
    WorkspaceId, view_kind,
};
use zenterm_window_shell::{ShellDeps, WindowStyle, open_main_window};

const HOME: &str = "/Users/dev";
const SCENES: [&str; 6] = ["ws1", "ws4", "ws12", "worktree", "split", "zoom"];

// ----- stub block views ------------------------------------------------------------------

/// A solid tinted pane with a label — stands in for real leaf views.
struct StubPane {
    spec: BlockSpec,
    tokens: DesignTokens,
    focus: FocusHandle,
}

impl StubPane {
    fn tint(&self) -> zenterm_view_api::Rgba {
        let a = &self.tokens.terminal.ansi;
        match self.spec.view.as_str() {
            view_kind::TERM => a[4],
            view_kind::FILES => a[2],
            view_kind::SYSINFO => a[3],
            view_kind::PROCESSES => a[5],
            _ => a[6],
        }
    }
}

impl Focusable for StubPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for StubPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.tokens;
        let tint = self.tint();
        let fill: Hsla = tint.alpha(0.07).over(t.surface.canvas).into();
        let title = meta(&self.spec, "title").unwrap_or_else(|| self.spec.view.clone());
        let r = t.geometry.tab_radius - t.geometry.hairline;
        div()
            .track_focus(&self.focus)
            .size_full()
            .rounded_b(px(r))
            .bg(fill)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(t.spacing.sm))
            .child(
                div()
                    .px(px(t.spacing.sm))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .rounded(px(t.spacing.xs))
                    .bg(Hsla::from(tint.alpha(0.16)))
                    .text_size(px(t.typography.ui_size_small))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Hsla::from(tint))
                    .child(self.spec.view.clone()),
            )
            .child(
                div()
                    .font_family(t.typography.mono_family.clone())
                    .text_size(px(t.typography.mono_size))
                    .text_color(Hsla::from(t.text.secondary))
                    .child(title),
            )
    }
}

struct StubBlock {
    entity: Entity<StubPane>,
    spec: BlockSpec,
}

fn meta(spec: &BlockSpec, key: &str) -> Option<String> {
    spec.meta.get(key).and_then(|v| v.as_str()).map(str::to_owned)
}

impl BlockView for StubBlock {
    fn kind(&self) -> &'static str {
        match self.spec.view.as_str() {
            view_kind::TERM => view_kind::TERM,
            view_kind::FILES => view_kind::FILES,
            view_kind::SYSINFO => view_kind::SYSINFO,
            _ => view_kind::PROCESSES,
        }
    }
    fn block_id(&self) -> &BlockId {
        &self.spec.block_id
    }
    fn view(&self) -> AnyView {
        self.entity.clone().into()
    }
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.entity.read(cx).focus.clone()
    }
    fn header(&self, _cx: &App) -> BlockHeader {
        BlockHeader {
            title: meta(&self.spec, "title").unwrap_or_else(|| self.spec.view.clone()),
            location: self.spec.cwd.as_ref().map(|c| match &self.spec.connection {
                ConnectionRef::Local => c.clone(),
                other => format!("{other} · {c}"),
            }),
            status: match meta(&self.spec, "status").as_deref() {
                Some("running") => BlockStatus::Running,
                Some("error") => BlockStatus::Error,
                _ => BlockStatus::Idle,
            },
            badge: meta(&self.spec, "badge"),
        }
    }
    fn spec(&self, _cx: &App) -> BlockSpec {
        self.spec.clone()
    }
}

struct StubFactory(&'static str);

impl BlockViewFactory for StubFactory {
    fn kind(&self) -> &'static str {
        self.0
    }
    fn create(
        &self,
        spec: BlockSpec,
        host: Rc<dyn ShellHostApi>,
        _window: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<Box<dyn BlockView>> {
        let tokens = host.tokens(cx);
        let entity = cx.new(|cx| StubPane {
            spec: spec.clone(),
            tokens,
            focus: cx.focus_handle(),
        });
        Ok(Box::new(StubBlock { entity, spec }))
    }
}

// ----- fixture store ---------------------------------------------------------------------

struct WsFixture {
    id: &'static str,
    root: &'static str,
    accent: AccentToken,
    attention: u32,
    conn: ConnectionRef,
}

fn workspaces(n: usize) -> Vec<WsFixture> {
    let ws = |id, root, accent, attention, conn| WsFixture {
        id,
        root,
        accent,
        attention,
        conn,
    };
    let ssh = ConnectionRef::Ssh {
        user: Some("deploy".into()),
        host: "prod-1".into(),
        port: None,
    };
    let all = vec![
        ws(
            "ws-zenterm",
            "/Users/dev/Github/zenterm",
            AccentToken::Cobalt,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-zenpi",
            "/Users/dev/Github/zenpi",
            AccentToken::Sage,
            3,
            ConnectionRef::Local,
        ),
        ws(
            "ws-dotfiles",
            "/Users/dev/dotfiles",
            AccentToken::Amber,
            0,
            ConnectionRef::Local,
        ),
        ws("ws-api", "/srv/api-gateway", AccentToken::Orchid, 0, ssh),
        ws(
            "ws-website",
            "/Users/dev/Github/website",
            AccentToken::Teal,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-infra",
            "/Users/dev/Github/infra",
            AccentToken::Coral,
            12,
            ConnectionRef::Local,
        ),
        ws(
            "ws-notes",
            "/Users/dev/notes",
            AccentToken::Sage,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-ml",
            "/Users/dev/Github/ml-pipeline",
            AccentToken::Cobalt,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-design",
            "/Users/dev/Github/design-system",
            AccentToken::Amber,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-mobile",
            "/Users/dev/Github/mobile",
            AccentToken::Orchid,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-docs",
            "/Users/dev/Github/docs",
            AccentToken::Teal,
            0,
            ConnectionRef::Local,
        ),
        ws(
            "ws-bench",
            "/Users/dev/Github/bench",
            AccentToken::Coral,
            0,
            ConnectionRef::Local,
        ),
    ];
    all.into_iter().take(n).collect()
}

/// One pane in a fixture layout.
struct PaneFixture {
    id: String,
    view: &'static str,
    title: &'static str,
    cwd: &'static str,
    status: Option<&'static str>,
    badge: Option<&'static str>,
}

fn pane(id: &str, view: &'static str, title: &'static str, cwd: &'static str) -> PaneFixture {
    PaneFixture {
        id: id.into(),
        view,
        title,
        cwd,
        status: None,
        badge: None,
    }
}

/// Layout shapes used by the scenes.
enum Shape {
    /// One pane.
    Single,
    /// `a | b` at `ratio`.
    Columns(f32),
    /// `a | (b / (c | d))`, the 4-pane split.
    Quad,
}

struct TabFixture {
    id: String,
    kind: TabKind,
    title: &'static str,
    root: &'static str,
    panes: Vec<PaneFixture>,
    shape: Shape,
    /// Index of the focused pane.
    focus: usize,
    magnify: bool,
}

fn build_layout(t: &TabFixture) -> anyhow::Result<LayoutState> {
    let ids: Vec<BlockId> = t.panes.iter().map(|p| BlockId::new(p.id.as_str())).collect();
    let mut l = LayoutState::new();
    let insert = |l: &mut LayoutState, i: usize, target: Option<usize>, dir| {
        l.apply(&LayoutAction::Insert {
            block: ids[i].clone(),
            target: target.map(|t| ids[t].clone()),
            dir,
        })
    };
    insert(&mut l, 0, None, Direction::Right)?;
    match t.shape {
        Shape::Single => {}
        Shape::Columns(ratio) => {
            insert(&mut l, 1, Some(0), Direction::Right)?;
            l.apply(&LayoutAction::Resize { node: 1, ratio })?;
        }
        Shape::Quad => {
            insert(&mut l, 1, Some(0), Direction::Right)?;
            insert(&mut l, 2, Some(1), Direction::Down)?;
            insert(&mut l, 3, Some(2), Direction::Right)?;
            l.apply(&LayoutAction::Resize { node: 1, ratio: 0.56 })?;
            l.apply(&LayoutAction::Resize { node: 3, ratio: 0.52 })?;
        }
    }
    l.apply(&LayoutAction::Focus {
        block: ids[t.focus].clone(),
    })?;
    if t.magnify {
        l.apply(&LayoutAction::ToggleMagnify {
            block: ids[t.focus].clone(),
        })?;
    }
    Ok(l)
}

fn main_tab(root: &'static str, id: &str) -> TabFixture {
    TabFixture {
        id: id.into(),
        kind: TabKind::Main,
        title: "main",
        root,
        panes: vec![pane(&format!("blk-{id}"), view_kind::TERM, "zsh", root)],
        shape: Shape::Single,
        focus: 0,
        magnify: false,
    }
}

/// `(workspace count, active index, tabs of the active workspace, active tab index)`.
fn scene(name: &str) -> Option<(usize, usize, Vec<TabFixture>, usize)> {
    const ROOT: &str = "/Users/dev/Github/zenterm";
    let term_tab = || TabFixture {
        id: "tab-watch".into(),
        kind: TabKind::TermTab,
        title: "cargo watch",
        root: ROOT,
        panes: vec![pane("blk-watch", view_kind::TERM, "cargo watch -x test", ROOT)],
        shape: Shape::Single,
        focus: 0,
        magnify: false,
    };
    let quad = |magnify: bool| {
        let mut claude = pane(
            "blk-claude",
            view_kind::TERM,
            "zsh — claude",
            "/Users/dev/Github/zenterm/platform",
        );
        claude.badge = Some("claude");
        claude.status = Some("running");
        TabFixture {
            id: "tab-main".into(),
            kind: TabKind::Main,
            title: "main",
            root: ROOT,
            panes: vec![
                claude,
                pane("blk-files", view_kind::FILES, "files", ROOT),
                pane("blk-sys", view_kind::SYSINFO, "sysinfo", ROOT),
                pane("blk-proc", view_kind::PROCESSES, "processes", ROOT),
            ],
            shape: Shape::Quad,
            focus: 0,
            magnify,
        }
    };
    Some(match name {
        "ws1" => (1, 0, vec![main_tab(ROOT, "tab-main")], 0),
        "ws4" => {
            let mut main = main_tab(ROOT, "tab-main");
            main.panes = vec![
                pane("blk-zsh", view_kind::TERM, "zsh", ROOT),
                pane("blk-files", view_kind::FILES, "files", ROOT),
            ];
            main.shape = Shape::Columns(0.62);
            (4, 0, vec![main, term_tab()], 0)
        }
        "ws12" => {
            let root = "/Users/dev/Github/ml-pipeline";
            let mut main = main_tab(root, "tab-ml-main");
            main.panes = vec![
                pane("blk-train", view_kind::TERM, "python train.py", root),
                pane("blk-proc", view_kind::PROCESSES, "processes", root),
            ];
            main.shape = Shape::Columns(0.5);
            main.focus = 1;
            (12, 7, vec![main], 0)
        }
        "worktree" => {
            let wt = |id: &str, name: &str, title, panes, shape| TabFixture {
                id: id.into(),
                kind: TabKind::GitWorktree {
                    name: name.into(),
                    branch: name.into(),
                    root: format!("{ROOT}/.zenterm-worktrees/{name}"),
                },
                title,
                root: ROOT,
                panes,
                shape,
                focus: 0,
                magnify: false,
            };
            let mut busy = pane(
                "blk-osc7",
                view_kind::TERM,
                "cargo test -p zenterm-cwd",
                "/Users/dev/Github/zenterm/.zenterm-worktrees/fix-osc7",
            );
            busy.status = Some("running");
            let tabs = vec![
                main_tab(ROOT, "tab-main"),
                term_tab(),
                wt(
                    "tab-pty",
                    "feat-pty",
                    "feat-pty",
                    vec![
                        pane(
                            "blk-pty",
                            view_kind::TERM,
                            "nvim src/pty.rs",
                            "/Users/dev/Github/zenterm/.zenterm-worktrees/feat-pty",
                        ),
                        pane(
                            "blk-pty-files",
                            view_kind::FILES,
                            "files",
                            "/Users/dev/Github/zenterm/.zenterm-worktrees/feat-pty",
                        ),
                    ],
                    Shape::Columns(0.6),
                ),
                wt("tab-osc7", "fix-osc7", "osc7", vec![busy], Shape::Single),
            ];
            (4, 0, tabs, 2)
        }
        "split" => (4, 0, vec![quad(false)], 0),
        "zoom" => (4, 0, vec![quad(true)], 0),
        _ => return None,
    })
}

/// Seed an in-memory store with the scene (workspaces, tabs, layouts, blocks, window).
fn seed(name: &str) -> anyhow::Result<Arc<Store>> {
    let (n, active, tabs, active_tab) = scene(name).ok_or_else(|| anyhow::anyhow!("unknown scene"))?;
    let store = Arc::new(Store::open_in_memory()?);
    let wss = workspaces(n);
    let active_id = WorkspaceId::new(wss[active].id);
    for (i, f) in wss.iter().enumerate() {
        let mut w = Workspace::new(f.root, f.conn.clone(), f.accent);
        w.id = WorkspaceId::new(f.id);
        w.order = i as i64;
        w.attention = f.attention;
        w.created_ms = 1_700_000_000_000 + i as i64;
        let ws_tabs: Vec<TabFixture> = if w.id == active_id {
            Vec::new()
        } else {
            vec![main_tab(f.root, &format!("tab-{}-main", f.id))]
        };
        let tab_list: Vec<&TabFixture> = if w.id == active_id {
            tabs.iter().collect()
        } else {
            ws_tabs.iter().collect()
        };
        w.tab_order = tab_list.iter().map(|t| TabId::new(t.id.as_str())).collect();
        let act = if w.id == active_id { active_tab } else { 0 };
        w.active_tab = Some(TabId::new(tab_list[act].id.as_str()));
        store.put_workspace(&w)?;
        for (order, t) in tab_list.iter().enumerate() {
            let mut tab = Tab::new(w.id.clone(), t.kind.clone(), t.title, t.root);
            tab.id = TabId::new(t.id.as_str());
            tab.order = order as i64;
            store.put_tab(&tab)?;
            for p in &t.panes {
                let mut b = Block::new(tab.id.clone(), p.view);
                b.id = BlockId::new(p.id.as_str());
                b.connection = f.conn.clone();
                b.cwd = Some(p.cwd.into());
                b.meta.insert("title".into(), p.title.into());
                if let Some(s) = p.status {
                    b.meta.insert("status".into(), s.into());
                }
                if let Some(badge) = p.badge {
                    b.meta.insert("badge".into(), badge.into());
                }
                store.put_block(&b)?;
            }
            store.put_layout(&LayoutRecord::new(tab.id.clone(), build_layout(t)?.to_json()))?;
        }
    }
    let mut win = store.get_window()?;
    win.workspace_order = wss.iter().map(|f| WorkspaceId::new(f.id)).collect();
    win.active_workspace = Some(active_id);
    store.put_window(&win)?;
    Ok(store)
}

fn arg(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let scene_name = arg(&args, "--scene").unwrap_or_else(|| "split".into());
    if !SCENES.contains(&scene_name.as_str()) {
        eprintln!("unknown --scene {scene_name} (one of {})", SCENES.join(", "));
        std::process::exit(2);
    }
    let mode = match arg(&args, "--theme").as_deref().unwrap_or("dark") {
        "dark" => ThemeMode::Dark,
        "light" => ThemeMode::Light,
        other => {
            eprintln!("unknown --theme {other} (dark|light)");
            std::process::exit(2);
        }
    };
    let store = match seed(&scene_name) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("seeding scene {scene_name}: {e:#}");
            std::process::exit(1);
        }
    };
    let mut registry = BlockViewRegistry::new();
    for kind in [
        view_kind::TERM,
        view_kind::FILES,
        view_kind::SYSINFO,
        view_kind::PROCESSES,
    ] {
        registry.register(Rc::new(StubFactory(kind)));
    }
    let mut config = Config::default();
    config.settings.theme = mode;
    config.settings.reduce_motion = Some(true);
    let mut deps = ShellDeps::new(store, HotCwdBus::new(HOME), registry, config);
    deps.home = Some(HOME.into());
    deps.style = WindowStyle {
        title: Some(format!("zenterm golden {scene_name}")),
        size: (1280.0, 800.0),
        // `--vibrancy` previews the normal frosted window (not part of the golden protocol).
        opaque: !args.iter().any(|a| a == "--vibrancy"),
        // The capture must not depend on where the real mouse pointer is (rail buttons,
        // pane-header buttons, tab `[×]` would otherwise light up under it).
        ignore_hover: true,
    };

    Application::new().run(move |cx: &mut App| match open_main_window(cx, deps) {
        Ok(handle) => {
            let _ = handle.update(cx, |_, window, _| {
                window.on_next_frame(|_, _| {
                    println!("ZT_GOLDEN_READY");
                    let _ = std::io::stdout().flush();
                });
            });
        }
        Err(e) => {
            eprintln!("failed to open window: {e:#}");
            cx.quit();
            std::process::exit(1);
        }
    });
}
