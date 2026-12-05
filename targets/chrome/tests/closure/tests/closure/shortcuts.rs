//! Shortcut grammar: Layer 1 vs Layer 2 vs pane bindings never collide, and no `Ctrl+*`
//! chord (nor any chord without `Cmd`) is ever taken from the terminal.
use std::collections::{HashMap, HashSet};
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

    // One chord, one owner: no chord is bound twice, inside or across layers.
    let mut by_chord: HashMap<&KeyChord, &ChromeRoute> = HashMap::new();
    for (k, r) in &table {
        if let Some(prev) = by_chord.insert(k, r) {
            panic!("{} bound to both {prev:?} and {r:?}", k.label());
        }
    }
    // One action, one chord, and the router agrees with the table.
    let mut routes = HashSet::new();
    let mut labels = HashSet::new();
    for (k, r) in &table {
        assert!(routes.insert(format!("{r:?}")), "{r:?} bound twice");
        assert!(labels.insert(k.label()), "menu label {} repeats", k.label());
        assert_eq!(route_keystroke(k), *r, "router disagrees for {}", k.label());
        assert_eq!(chord_for(r).as_ref(), Some(k), "chord_for disagrees for {r:?}");
        assert!(
            k.cmd && !k.ctrl,
            "{}: every binding holds Cmd and never Ctrl",
            k.label()
        );
    }

    // Layer grammar: Layer 1 lives on Cmd+Opt (plus Cmd+Shift+O); Layer 2 and panes never
    // use Opt. So the layers are disjoint by construction, not by luck.
    let mut per_owner: HashMap<Owner, HashSet<&KeyChord>> = HashMap::new();
    for (k, r) in &table {
        let o = owner(r);
        match o {
            Owner::L1 => assert!(
                k.opt || (k.shift && k.key == "o"),
                "L1 binding {} outside Cmd+Opt",
                k.label()
            ),
            Owner::L2 | Owner::Pane => assert!(!k.opt, "{o:?} binding {} uses Opt", k.label()),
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
    // terminal — through the tab bar router and through the window shell's key planner.
    for key in all_keys() {
        for bits in 0u8..16 {
            let (cmd, opt, ctrl, shift) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            if cmd && !ctrl {
                continue;
            }
            let k = KeyChord::new(cmd, opt, ctrl, shift, &key);
            assert_eq!(route_keystroke(&k), ChromeRoute::Terminal, "{} stolen", k.label());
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
