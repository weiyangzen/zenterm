//! Shortcut grammar: Layer 1 vs Layer 2 vs pane bindings never collide, and no `Ctrl+*`
//! chord (nor any chord without `Cmd`) is ever taken from the terminal, except the single
//! DECIDE'd `Ctrl+Tab` / `Ctrl+Shift+Tab` PAGE exception (`V12_FIXES_SPEC.md` §2, CHR-006).
//! `docs/SHORTCUTS.md` lists exactly the chrome table.
use std::collections::{HashMap, HashSet};
use zenterm_two_layer_tabbar::keys::{PaneDir, all_bindings, ctrl_exceptions, route_chrome};
use zenterm_two_layer_tabbar::{
    ChromeRoute, KeyChord, L2Action, PaneAction, bindings, chord_for, route_keystroke,
};
use zenterm_window_shell::keys::{KeyPlan, plan_chord};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Owner {
    L1,
    L2,
    Pane,
}

fn owner(r: &ChromeRoute) -> Owner {
    match r {
        ChromeRoute::L1(_) => Owner::L1,
        ChromeRoute::L2(_) => Owner::L2,
        ChromeRoute::Pane(_) => Owner::Pane,
        ChromeRoute::Terminal => panic!("Terminal is not a binding"),
    }
}

/// Declared second chords of an action (the first chord in `bindings()` is the primary).
fn aliases() -> Vec<KeyChord> {
    vec![KeyChord::new(true, false, false, true, "enter")]
}

/// Every key name a terminal user can press with modifiers.
fn all_keys() -> Vec<String> {
    let mut keys: Vec<String> = ('a'..='z').chain('0'..='9').map(String::from).collect();
    keys.extend("`-=[]\\;',./{}|:\"<>?~!@#$%^&*()_+".chars().map(String::from));
    for k in [
        "left",
        "right",
        "up",
        "down",
        "arrowleft",
        "arrowright",
        "arrowup",
        "arrowdown",
        "enter",
        "return",
        "tab",
        "escape",
        "space",
        "backspace",
        "delete",
        "home",
        "end",
        "pageup",
        "pagedown",
    ] {
        keys.push(k.to_owned());
    }
    keys.extend((1..=12).map(|n| format!("f{n}")));
    keys
}

#[test]
fn zero_shortcut_collision() {
    let table = bindings();
    assert!(!table.is_empty());
    let aliases = aliases();

    // One chord, one owner: no chord is bound twice, inside or across layers (Ctrl
    // exceptions included).
    let mut by_chord: HashMap<KeyChord, ChromeRoute> = HashMap::new();
    for (k, r) in all_bindings() {
        if let Some(prev) = by_chord.insert(k.clone(), r.clone()) {
            panic!("{} bound to both {prev:?} and {r:?}", k.label());
        }
    }
    // One action, one primary chord (declared aliases aside), and the router agrees with
    // the table.
    let mut routes = HashSet::new();
    let mut labels = HashSet::new();
    for (k, r) in &table {
        if aliases.contains(k) {
            assert!(
                routes.contains(&format!("{r:?}")),
                "alias {} must follow its primary chord",
                k.label()
            );
            assert_ne!(
                chord_for(r).as_ref(),
                Some(k),
                "chord_for returns the primary chord"
            );
        } else {
            assert!(routes.insert(format!("{r:?}")), "{r:?} bound twice");
            assert_eq!(chord_for(r).as_ref(), Some(k), "chord_for disagrees for {r:?}");
        }
        assert!(labels.insert(k.label()), "menu label {} repeats", k.label());
        assert_eq!(route_keystroke(k), *r, "router disagrees for {}", k.label());
        assert_eq!(route_chrome(k), *r, "shell router disagrees for {}", k.label());
        assert!(
            k.cmd && !k.ctrl,
            "{}: every bindings() chord holds Cmd and never Ctrl",
            k.label()
        );
    }
    for (k, r) in ctrl_exceptions() {
        assert!(
            routes.contains(&format!("{r:?}")),
            "{} only re-binds an existing PAGE action",
            k.label()
        );
        assert_eq!(route_chrome(&k), r);
        assert_eq!(
            route_keystroke(&k),
            ChromeRoute::Terminal,
            "route_keystroke stays pure"
        );
    }

    // Layer grammar: Layer 1 lives on Cmd+Opt (plus Cmd+Shift+O); Layer 2 never uses Opt;
    // panes use Opt only for directional focus on bare Cmd+Opt+Arrows, which Layer 1 never
    // binds (it moves TABs with Cmd+Opt+Shift+Left/Right). So the owners are disjoint by
    // construction, not by luck.
    let arrows = ["left", "right", "up", "down"];
    let mut per_owner: HashMap<Owner, HashSet<&KeyChord>> = HashMap::new();
    for (k, r) in &table {
        let o = owner(r);
        match o {
            Owner::L1 => {
                assert!(
                    k.opt || (k.shift && k.key == "o"),
                    "L1 binding {} outside Cmd+Opt",
                    k.label()
                );
                assert!(
                    !(k.opt && !k.shift && arrows.contains(&k.key.as_str())),
                    "L1 binding {} takes a pane-focus arrow",
                    k.label()
                );
            }
            Owner::L2 => assert!(!k.opt, "L2 binding {} uses Opt", k.label()),
            Owner::Pane => {
                if k.opt {
                    assert!(
                        matches!(r, ChromeRoute::Pane(PaneAction::FocusDir(_)))
                            && !k.shift
                            && arrows.contains(&k.key.as_str()),
                        "pane binding {} uses Opt outside Cmd+Opt+Arrows",
                        k.label()
                    );
                }
            }
        }
        per_owner.entry(o).or_default().insert(k);
    }
    for (a, b) in [
        (Owner::L1, Owner::L2),
        (Owner::L1, Owner::Pane),
        (Owner::L2, Owner::Pane),
    ] {
        let inter: Vec<_> = per_owner[&a].intersection(&per_owner[&b]).collect();
        assert!(inter.is_empty(), "{a:?} and {b:?} share {inter:?}");
    }
    // Digits: Cmd+N is Layer 2, Cmd+Opt+N is Layer 1.
    for d in 1..=9usize {
        let n = d.to_string();
        assert!(matches!(
            route_keystroke(&KeyChord::new(true, false, false, false, &n)),
            ChromeRoute::L2(L2Action::Jump(i)) if i == d - 1
        ));
        assert!(matches!(
            route_keystroke(&KeyChord::new(true, true, false, false, &n)),
            ChromeRoute::L1(zenterm_two_layer_tabbar::L1Action::Jump(i)) if i == d - 1
        ));
    }

    // Terminal supremacy: every chord holding Ctrl, and every chord without Cmd, reaches the
    // terminal through the tab bar router. Through the shell router and the window shell's
    // key planner the same holds for all of them except exactly `Ctrl+Tab` /
    // `Ctrl+Shift+Tab` (DECIDE ctrl_tab_exception=chrome).
    let exceptions: HashSet<KeyChord> = ctrl_exceptions().into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        exceptions,
        HashSet::from([
            KeyChord::new(false, false, true, false, "tab"),
            KeyChord::new(false, false, true, true, "tab"),
        ]),
        "the Ctrl exception is exactly Ctrl+Tab / Ctrl+Shift+Tab"
    );
    let mut stolen = HashSet::new();
    let mut swept = 0usize;
    for key in all_keys() {
        for bits in 0u8..16 {
            let (cmd, opt, ctrl, shift) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            if cmd && !ctrl {
                continue;
            }
            swept += 1;
            let k = KeyChord::new(cmd, opt, ctrl, shift, &key);
            assert_eq!(route_keystroke(&k), ChromeRoute::Terminal, "{} stolen", k.label());
            if exceptions.contains(&k) {
                assert!(matches!(route_chrome(&k), ChromeRoute::L2(_)), "{}", k.label());
                for (panes, overlay) in [(1, false), (3, false), (1, true)] {
                    assert!(matches!(
                        plan_chord(&k, panes, overlay),
                        KeyPlan::Bar(ChromeRoute::L2(_))
                    ));
                }
                stolen.insert(k);
                continue;
            }
            assert_eq!(route_chrome(&k), ChromeRoute::Terminal, "{} stolen", k.label());
            for (panes, overlay) in [(1, false), (3, false), (1, true)] {
                assert_eq!(
                    plan_chord(&k, panes, overlay),
                    KeyPlan::PassThrough,
                    "{} stolen by the shell",
                    k.label()
                );
            }
        }
    }
    assert_eq!(
        stolen, exceptions,
        "the sweep hit both exceptions and nothing else"
    );
    assert!(swept > 1000, "sweep too small ({swept})");

    // Unbound Cmd chords and block-owned pane routes pass through the shell too.
    for (k, r) in &table {
        let plan = plan_chord(k, 2, false);
        match r {
            ChromeRoute::Pane(PaneAction::Search | PaneAction::PromptPrev | PaneAction::PromptNext) => {
                assert_eq!(plan, KeyPlan::PassThrough, "{} is block-owned", k.label());
            }
            _ => assert_ne!(plan, KeyPlan::PassThrough, "{} lost by the shell", k.label()),
        }
    }
    let bound: HashSet<&KeyChord> = table.iter().map(|(k, _)| k).collect();
    for key in ('a'..='z').map(String::from) {
        for shift in [false, true] {
            let k = KeyChord::new(true, false, false, shift, &key);
            if !bound.contains(&k) {
                assert_eq!(route_keystroke(&k), ChromeRoute::Terminal, "{}", k.label());
                assert_eq!(plan_chord(&k, 2, false), KeyPlan::PassThrough, "{}", k.label());
            }
        }
    }
    // Layouts that report the shifted glyph still hit the same Layer-2 action.
    assert_eq!(
        route_keystroke(&KeyChord::new(true, false, false, true, "{")),
        ChromeRoute::L2(L2Action::Prev)
    );
    assert_eq!(
        route_keystroke(&KeyChord::new(true, false, false, true, "}")),
        ChromeRoute::L2(L2Action::Next)
    );
}

#[test]
fn v12_chrome_bindings_plan() {
    let k = KeyChord::new;
    assert_eq!(
        plan_chord(&k(false, false, true, false, "tab"), 1, false),
        KeyPlan::Bar(ChromeRoute::L2(L2Action::Next))
    );
    assert_eq!(
        plan_chord(&k(false, false, true, true, "tab"), 1, false),
        KeyPlan::Bar(ChromeRoute::L2(L2Action::Prev))
    );
    assert_eq!(
        plan_chord(&k(true, false, false, false, "]"), 2, false),
        KeyPlan::FocusCycle { forward: true }
    );
    assert_eq!(
        plan_chord(&k(true, false, false, false, "["), 2, false),
        KeyPlan::FocusCycle { forward: false }
    );
    for (key, d) in [
        ("left", PaneDir::Left),
        ("right", PaneDir::Right),
        ("up", PaneDir::Up),
        ("down", PaneDir::Down),
    ] {
        assert_eq!(
            plan_chord(&k(true, true, false, false, key), 2, false),
            KeyPlan::FocusDir(d)
        );
    }
    assert_eq!(
        plan_chord(&k(true, false, false, true, "w"), 1, false),
        KeyPlan::ClosePage
    );
    assert_eq!(
        plan_chord(&k(true, false, false, true, "enter"), 1, false),
        KeyPlan::Magnify
    );
    assert_eq!(
        plan_chord(&k(true, false, false, false, "m"), 1, false),
        KeyPlan::Magnify
    );
}

// ----- docs/SHORTCUTS.md agrees with all_bindings() ------------------------------------------

fn shortcuts_doc() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/SHORTCUTS.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {}: {e}", path.display()))
}

/// Table rows (cells, trimmed) of the `## <heading>` section.
fn section_rows(doc: &str, heading: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut inside = false;
    for line in doc.lines() {
        if line.starts_with("## ") {
            inside = line.starts_with(&format!("## {heading}"));
            continue;
        }
        let l = line.trim();
        if !inside || !l.starts_with('|') || l.starts_with("|---") {
            continue;
        }
        let cells: Vec<String> = l
            .trim_matches('|')
            .split(" | ")
            .map(|c| c.trim().to_owned())
            .collect();
        if cells
            .first()
            .is_some_and(|c| c == "Keys" || c.starts_with("Keys "))
        {
            continue;
        }
        rows.push(cells);
    }
    rows
}

/// Code spans of a cell, in order, with whether the text before each one holds `…`.
fn spans(cell: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = cell;
    let mut gap = String::new();
    while let Some(a) = rest.find('`') {
        gap.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        let Some(b) = after.find('`') else { break };
        out.push((after[..b].to_owned(), gap.contains('…')));
        gap.clear();
        rest = &after[b + 1..];
    }
    out
}

/// Expand `X1` … `X9` ranges into the nine labels.
fn expand_keys(cell: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (s, ranged) in spans(cell) {
        if ranged {
            let from = keys.pop().expect("a range needs a start");
            let (pa, a) = from.split_at(from.len() - 1);
            let (pb, b) = s.split_at(s.len() - 1);
            assert_eq!(pa, pb, "range {from} … {s} changes modifiers");
            let (a, b): (u32, u32) = (a.parse().expect("digit"), b.parse().expect("digit"));
            keys.extend((a..=b).map(|d| format!("{pa}{d}")));
        } else {
            keys.push(s);
        }
    }
    keys
}

#[test]
fn shortcuts_doc_matches_bindings() {
    let doc = shortcuts_doc();
    let rows = section_rows(&doc, "Chrome and panes");
    assert!(rows.len() >= 15, "chrome table not found ({} rows)", rows.len());
    let mut doc_map: HashMap<String, String> = HashMap::new();
    for row in &rows {
        assert!(
            row.len() >= 4,
            "row needs Keys | Effect | Route | Reference: {row:?}"
        );
        assert!(!row[3].is_empty(), "row without a reference: {row:?}");
        let keys = expand_keys(&row[0]);
        let routes: Vec<String> = spans(&row[2]).into_iter().map(|(s, _)| s).collect();
        assert!(!keys.is_empty() && !routes.is_empty(), "empty row {row:?}");
        for (i, key) in keys.iter().enumerate() {
            let route = if routes.len() == keys.len() {
                routes[i].clone()
            } else {
                assert_eq!(routes.len(), 1, "row {row:?}: one route, or one per key");
                routes[0].replace("0..=8", &i.to_string())
            };
            if let Some(prev) = doc_map.insert(key.clone(), route.clone()) {
                panic!("{key} listed twice ({prev} and {route})");
            }
        }
    }
    let table: HashMap<String, String> = all_bindings()
        .into_iter()
        .map(|(k, r)| (k.label(), format!("{r:?}")))
        .collect();
    for (label, route) in &table {
        assert_eq!(
            doc_map.get(label),
            Some(route),
            "docs/SHORTCUTS.md is missing or misroutes {label}"
        );
    }
    for label in doc_map.keys() {
        assert!(
            table.contains_key(label),
            "docs/SHORTCUTS.md lists {label}, which all_bindings() does not bind"
        );
    }

    // App-menu key equivalents never overlap the chrome grammar.
    let menu = section_rows(&doc, "App menu");
    assert!(menu.len() >= 5, "app menu table not found");
    for row in &menu {
        for (label, _) in spans(&row[0]) {
            assert!(
                !table.contains_key(&label),
                "app menu {label} collides with the chrome grammar"
            );
        }
    }
    // The pane table is present (TRM-007 owns the encoder; the rows are listed here).
    let pane = section_rows(&doc, "Terminal pane");
    for want in ["`⌘←`", "`⌥←`", "`⇧↩`", "`⌘=`"] {
        assert!(
            pane.iter().any(|r| r[0].contains(want)),
            "pane table lacks {want}"
        );
    }
}
