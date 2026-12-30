//! Interactive showcase of the two-layer tab bar.
//!
//! ```text
//! cargo run -p zenterm-two-layer-tabbar --example tabbar -- --theme dark|light [--reduce-motion]
//! ```
//!
//! Opens a 1280×120 window: 4 workspaces (one with `!3`, one over SSH) and the active
//! workspace's Layer-2 strip with `main`, a running terminal tab and two worktree pills
//! (one dirty). Events are applied to an in-memory fixture so clicking, double-click
//! rename, drag-reorder, `[×]`, `[+]` and `[▾ +wt]` all work. Prints `ZT_GOLDEN_READY`
//! after the first painted frame.
#![forbid(unsafe_code)]

use gpui::{
    App, AppContext, Application, Bounds, Context, Entity, IntoElement, ParentElement, Render, Styled,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div, point, px, size,
};
use std::collections::HashMap;
use std::io::Write as _;
use zenterm_core::{AccentToken, ConnectionRef, TabId, WorkspaceId};
use zenterm_two_layer_tabbar::palette::hsla;
use zenterm_two_layer_tabbar::{
    L1Card, L2Item, L2Kind, TabBarEvent, TabBarSnapshot, TabStatus, TwoLayerTabBar,
};
use zenterm_view_api::{DesignTokens, ThemeMode};

const HOME: &str = "/Users/dev";

/// In-memory stand-in for the workspace model.
struct Fixture {
    cards: Vec<L1Card>,
    tabs: HashMap<WorkspaceId, (Vec<L2Item>, usize)>,
    active: usize,
    next_id: usize,
}

fn tab(id: &str, kind: L2Kind, title: &str, status: TabStatus, cwd: &str) -> L2Item {
    L2Item {
        id: TabId::new(id),
        kind,
        title: title.into(),
        status,
        cwd: Some(format!("{HOME}/{cwd}")),
        env: None,
        pinned: false,
    }
}

impl Fixture {
    fn new(extra_workspaces: usize) -> Self {
        let card = |id: &str, label: &str, accent, attention, connection| L1Card {
            id: WorkspaceId::new(id),
            label: label.into(),
            accent,
            attention,
            connection,
            missing: false,
            env: None,
            pinned: false,
        };
        let mut cards = vec![
            card(
                "ws-zenterm",
                "zenterm",
                AccentToken::Cobalt,
                0,
                ConnectionRef::Local,
            ),
            card("ws-zenpi", "zenpi", AccentToken::Sage, 3, ConnectionRef::Local),
            card(
                "ws-dotfiles",
                "dotfiles",
                AccentToken::Amber,
                0,
                ConnectionRef::Local,
            ),
            card(
                "ws-api",
                "api-gateway",
                AccentToken::Orchid,
                0,
                ConnectionRef::Ssh {
                    user: Some("deploy".into()),
                    host: "prod-1".into(),
                    port: None,
                },
            ),
        ];
        let mut tabs = HashMap::new();
        tabs.insert(
            cards[0].id.clone(),
            (
                vec![
                    tab("t-main", L2Kind::Main, "main", TabStatus::Idle, "Github/zenterm"),
                    tab(
                        "t-term",
                        L2Kind::Term,
                        "cargo watch",
                        TabStatus::Running,
                        "Github/zenterm/platform",
                    ),
                    tab(
                        "t-pty",
                        L2Kind::Worktree {
                            branch: "feat-pty".into(),
                            dirty: false,
                        },
                        "feat-pty",
                        TabStatus::Idle,
                        "Github/zenterm/.zenterm-worktrees/feat-pty/platform/crates/zenterm-cwd",
                    ),
                    tab(
                        "t-osc",
                        L2Kind::Worktree {
                            branch: "fix/osc7-parse".into(),
                            dirty: true,
                        },
                        "osc7",
                        TabStatus::Error,
                        "Github/zenterm/.zenterm-worktrees/osc7",
                    ),
                ],
                2,
            ),
        );
        for n in 4..extra_workspaces.max(4) {
            let names = [
                "website",
                "infra",
                "notes",
                "ml-pipeline",
                "design-system",
                "mobile",
                "docs",
                "bench",
            ];
            cards.push(card(
                &format!("ws-extra-{n}"),
                names[n % names.len()],
                AccentToken::nth(n),
                (n % 5 == 0) as u32 * 128,
                ConnectionRef::Local,
            ));
        }
        for c in &cards[1..] {
            let root = format!("src/{}", c.label);
            tabs.insert(
                c.id.clone(),
                (
                    vec![tab(
                        &format!("{}-main", c.id),
                        L2Kind::Main,
                        "main",
                        TabStatus::Idle,
                        &root,
                    )],
                    0,
                ),
            );
        }
        Self {
            cards,
            tabs,
            active: 0,
            next_id: 0,
        }
    }

    fn snapshot(&self) -> TabBarSnapshot {
        let ws = &self.cards[self.active].id;
        let (tabs, active_tab) = self.tabs.get(ws).cloned().unwrap_or_default();
        TabBarSnapshot {
            workspaces: self.cards.clone(),
            active_workspace: Some(self.active),
            tabs,
            active_tab: Some(active_tab),
            home: Some(HOME.into()),
        }
    }

    fn active_tabs(&mut self) -> &mut (Vec<L2Item>, usize) {
        let ws = self.cards[self.active].id.clone();
        self.tabs.entry(ws).or_default()
    }

    fn apply(&mut self, ev: &TabBarEvent) {
        match ev {
            TabBarEvent::SelectWorkspace(id) => {
                if let Some(i) = self.cards.iter().position(|c| &c.id == id) {
                    self.active = i;
                    self.cards[i].attention = 0;
                }
            }
            TabBarEvent::CloseWorkspace(id) if self.cards.len() > 1 => {
                if let Some(i) = self.cards.iter().position(|c| &c.id == id) {
                    self.cards.remove(i);
                    if self.active >= self.cards.len() || i < self.active {
                        self.active = self.active.saturating_sub(1).min(self.cards.len() - 1);
                    }
                }
            }
            TabBarEvent::RenameWorkspace { id, alias } => {
                if let Some(c) = self.cards.iter_mut().find(|c| &c.id == id) {
                    c.label.clone_from(alias);
                }
            }
            TabBarEvent::ReorderWorkspaces(order) => {
                let active = self.cards[self.active].id.clone();
                let mut next: Vec<L1Card> = order
                    .iter()
                    .filter_map(|id| self.cards.iter().find(|c| &c.id == id).cloned())
                    .collect();
                if next.len() == self.cards.len() {
                    std::mem::swap(&mut self.cards, &mut next);
                    self.active = self.cards.iter().position(|c| c.id == active).unwrap_or(0);
                }
            }
            TabBarEvent::SelectTab(id) => {
                let (tabs, active) = self.active_tabs();
                if let Some(i) = tabs.iter().position(|t| &t.id == id) {
                    *active = i;
                }
            }
            TabBarEvent::CloseTab(id) => {
                let (tabs, active) = self.active_tabs();
                if let Some(i) = tabs.iter().position(|t| &t.id == id && t.closable()) {
                    tabs.remove(i);
                    if *active > i {
                        *active -= 1;
                    }
                    *active = (*active).min(tabs.len() - 1);
                }
            }
            TabBarEvent::NewTermTab | TabBarEvent::NewWorktreeTab => {
                self.next_id += 1;
                let n = self.next_id;
                let kind = if matches!(ev, TabBarEvent::NewTermTab) {
                    L2Kind::Term
                } else {
                    L2Kind::Worktree {
                        branch: format!("wt-{n}"),
                        dirty: false,
                    }
                };
                let title = if matches!(kind, L2Kind::Term) {
                    format!("term {n}")
                } else {
                    format!("wt-{n}")
                };
                let (tabs, active) = self.active_tabs();
                tabs.push(tab(
                    &format!("t-new-{n}"),
                    kind,
                    &title,
                    TabStatus::Idle,
                    "Github",
                ));
                *active = tabs.len() - 1;
            }
            TabBarEvent::RenameTab { id, title } => {
                let (tabs, _) = self.active_tabs();
                if let Some(t) = tabs.iter_mut().find(|t| &t.id == id) {
                    t.title.clone_from(title);
                }
            }
            TabBarEvent::ReorderTabs(order) => {
                let (tabs, active) = self.active_tabs();
                let active_id = tabs.get(*active).map(|t| t.id.clone());
                let mut next: Vec<L2Item> = order
                    .iter()
                    .filter_map(|id| tabs.iter().find(|t| &t.id == id).cloned())
                    .collect();
                if next.len() == tabs.len() {
                    std::mem::swap(tabs, &mut next);
                    *active = tabs
                        .iter()
                        .position(|t| Some(&t.id) == active_id.as_ref())
                        .unwrap_or(0);
                }
            }
            TabBarEvent::RenameEnded => {}
            other => eprintln!("host event: {other:?}"),
        }
    }
}

/// With many workspaces, start on a card in the middle so both overflow fades show.
fn active_index(workspaces: usize) -> usize {
    if workspaces > 8 { workspaces / 2 } else { 0 }
}

struct Showcase {
    tokens: DesignTokens,
    bar: Entity<TwoLayerTabBar>,
    fixture: Fixture,
}

impl Showcase {
    fn new(tokens: DesignTokens, workspaces: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut fixture = Fixture::new(workspaces);
        fixture.active = active_index(workspaces);
        let bar = cx.new(|cx| TwoLayerTabBar::new(tokens.clone(), fixture.snapshot(), window, cx));
        cx.subscribe(&bar, |this: &mut Self, bar, ev: &TabBarEvent, cx| {
            this.fixture.apply(ev);
            let snap = this.fixture.snapshot();
            bar.update(cx, |bar, cx| bar.set_snapshot(snap, cx));
        })
        .detach();
        Self { tokens, bar, fixture }
    }
}

impl Render for Showcase {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = &self.tokens;
        let prompt = self
            .fixture
            .snapshot()
            .active_item()
            .and_then(|it| it.cwd.clone())
            .map(|c| c.replacen(HOME, "~", 1))
            .unwrap_or_default();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(t.surface.canvas))
            .child(self.bar.clone())
            .child(
                div()
                    .flex_1()
                    .px(px(16.0))
                    .pt(px(12.0))
                    .font_family(t.typography.mono_family.clone())
                    .text_size(px(t.typography.mono_size))
                    .text_color(hsla(t.terminal.foreground))
                    .flex()
                    .gap(px(8.0))
                    .child(div().text_color(hsla(t.terminal.ansi[4])).child(prompt))
                    .child(div().text_color(hsla(t.terminal.ansi[2])).child("❯"))
                    .child("cargo test -p zenterm-two-layer-tabbar"),
            )
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let theme = args
        .windows(2)
        .find(|w| w[0] == "--theme")
        .map(|w| w[1].clone())
        .unwrap_or_else(|| "dark".into());
    let mode = match theme.as_str() {
        "light" => ThemeMode::Light,
        "dark" => ThemeMode::Dark,
        other => {
            eprintln!("unknown --theme {other} (dark|light)");
            std::process::exit(2);
        }
    };
    let mut tokens = DesignTokens::for_mode(mode);
    tokens.motion.reduce_motion = args.iter().any(|a| a == "--reduce-motion");
    // `--workspaces N` (default 4) exercises Layer-1 overflow scrolling and fades.
    let workspaces = args
        .windows(2)
        .find(|w| w[0] == "--workspaces")
        .and_then(|w| w[1].parse::<usize>().ok())
        .unwrap_or(4)
        .clamp(1, 64);

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(120.0)), cx);
        // Traffic lights: 12 px discs, first centre at x = 20, centre y = 17 (canon §2).
        let titlebar = TitlebarOptions {
            title: Some(format!("zenterm tabbar {theme}").into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(13.0), px(10.0))),
        };
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(titlebar),
                window_background: WindowBackgroundAppearance::Opaque,
                ..Default::default()
            },
            |window, cx| {
                window.on_next_frame(|_, _| {
                    println!("ZT_GOLDEN_READY");
                    let _ = std::io::stdout().flush();
                });
                cx.new(|cx| Showcase::new(tokens.clone(), workspaces, window, cx))
            },
        );
        if let Err(e) = opened {
            eprintln!("failed to open window: {e:#}");
            cx.quit();
        }
        cx.activate(true);
    });
}
