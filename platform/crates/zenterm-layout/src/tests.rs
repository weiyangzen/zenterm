//! Behavioural tests for [`LayoutState::apply`] and persistence.
use crate::*;

const B: Rect = Rect::new(0.0, 0.0, 1200.0, 800.0);

fn b(s: &str) -> BlockId {
    BlockId::from(s)
}

fn ins(block: &str, target: Option<&str>, dir: Direction) -> LayoutAction {
    LayoutAction::Insert {
        block: b(block),
        target: target.map(b),
        dir,
    }
}

fn names(s: &LayoutState) -> Vec<String> {
    s.blocks().into_iter().map(|x| x.0).collect()
}

#[test]
fn first_insert_becomes_root_and_is_focused() {
    let s = replay(&[ins("a", None, Direction::Left)]).unwrap();
    assert!(matches!(s.root, Some(LayoutNode::Leaf { .. })));
    assert_eq!(s.focused(), Some(&b("a")));
    let mut s = LayoutState::new();
    assert_eq!(
        s.apply(&ins("a", Some("x"), Direction::Left)),
        Err(LayoutError::UnknownBlock(b("x")))
    );
    assert_eq!(s, LayoutState::new());
}

#[test]
fn insert_sides_and_default_target() {
    let s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Left), // splits focused a, b on the left
        ins("c", Some("a"), Direction::Up),
    ])
    .unwrap();
    assert_eq!(names(&s), ["b", "c", "a"]);
    assert_eq!(s.focus_stack, [b("c"), b("b"), b("a")]);
}

#[test]
fn insert_without_focus_falls_back_to_last_block() {
    let mut s = replay(&[ins("a", None, Direction::Right), ins("b", None, Direction::Right)]).unwrap();
    s.focus_stack.clear();
    s.apply(&ins("c", None, Direction::Down)).unwrap();
    assert_eq!(names(&s), ["a", "b", "c"]);
    let rs = s.compute_rects(B, 0.0);
    assert!(rs[2].1.y > rs[1].1.y && rs[2].1.x == rs[1].1.x);
}

#[test]
fn remove_collapses_and_refocuses_mru() {
    let mut s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Right),
        ins("c", None, Direction::Down),
        LayoutAction::Focus { block: b("a") },
        LayoutAction::Focus { block: b("c") },
    ])
    .unwrap();
    assert_eq!(s.focus_stack, [b("c"), b("a"), b("b")]);
    s.apply(&LayoutAction::Remove { block: b("c") }).unwrap();
    assert_eq!(s.focused(), Some(&b("a")));
    assert_eq!(names(&s), ["a", "b"]);
    s.apply(&LayoutAction::Remove { block: b("a") }).unwrap();
    assert!(matches!(s.root, Some(LayoutNode::Leaf { ref block, .. }) if *block == b("b")));
    let before = s.clone();
    assert_eq!(
        s.apply(&LayoutAction::Remove { block: b("b") }),
        Err(LayoutError::LastBlock(b("b")))
    );
    assert_eq!(
        s.apply(&LayoutAction::Remove { block: b("zz") }),
        Err(LayoutError::UnknownBlock(b("zz")))
    );
    assert_eq!(s, before);
}

#[test]
fn resize_clamps_and_rejects_bad_targets() {
    let mut s = replay(&[ins("a", None, Direction::Right), ins("b", None, Direction::Right)]).unwrap();
    let split = s.root.as_ref().unwrap().id();
    let leaf = s.root.as_ref().unwrap().find_leaf(&b("a")).unwrap().id();
    s.apply(&LayoutAction::Resize {
        node: split,
        ratio: 5.0,
    })
    .unwrap();
    assert!(matches!(s.root, Some(LayoutNode::Split { ratio, .. }) if ratio == MAX_RATIO));
    s.apply(&LayoutAction::Resize {
        node: split,
        ratio: 0.3,
    })
    .unwrap();
    assert!(matches!(s.root, Some(LayoutNode::Split { ratio, .. }) if ratio == 0.3));
    let before = s.clone();
    assert_eq!(
        s.apply(&LayoutAction::Resize {
            node: leaf,
            ratio: 0.5
        }),
        Err(LayoutError::NotASplit(leaf))
    );
    assert_eq!(
        s.apply(&LayoutAction::Resize {
            node: 999,
            ratio: 0.5
        }),
        Err(LayoutError::UnknownNode(999))
    );
    assert!(matches!(
        s.apply(&LayoutAction::Resize {
            node: split,
            ratio: f32::NAN
        }),
        Err(LayoutError::InvalidRatio(_))
    ));
    assert_eq!(s, before);
    let rs = s.compute_rects(B, 0.0);
    assert!((rs[0].1.w - 360.0).abs() < 1e-3);
}

#[test]
fn swap_exchanges_positions_only() {
    let mut s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Right),
        ins("c", None, Direction::Down),
    ])
    .unwrap();
    let before_rects = s.compute_rects(B, 2.0);
    s.apply(&LayoutAction::Swap { a: b("a"), b: b("c") }).unwrap();
    assert_eq!(names(&s), ["c", "b", "a"]);
    let after = s.compute_rects(B, 2.0);
    assert_eq!(after[0].1, before_rects[0].1);
    assert_eq!(
        s.focused(),
        Some(&b("c")),
        "focus follows the block, not the slot"
    );
    s.apply(&LayoutAction::Swap { a: b("b"), b: b("b") }).unwrap();
    assert!(
        s.apply(&LayoutAction::Swap {
            a: b("b"),
            b: b("zz")
        })
        .is_err()
    );
}

#[test]
fn magnify_toggles_and_clears_on_remove() {
    let mut s = replay(&[ins("a", None, Direction::Right), ins("b", None, Direction::Right)]).unwrap();
    s.apply(&LayoutAction::ToggleMagnify { block: b("a") }).unwrap();
    assert_eq!(
        (s.magnified.as_ref(), s.focused()),
        (Some(&b("a")), Some(&b("a")))
    );
    s.apply(&LayoutAction::ToggleMagnify { block: b("b") }).unwrap();
    assert_eq!(s.magnified, Some(b("b")));
    s.apply(&LayoutAction::Remove { block: b("b") }).unwrap();
    assert_eq!(s.magnified, None);
    assert!(s.apply(&LayoutAction::ToggleMagnify { block: b("zz") }).is_err());
}

#[test]
fn ephemeral_lifecycle() {
    let mut s = replay(&[ins("a", None, Direction::Right)]).unwrap();
    assert!(
        s.apply(&LayoutAction::PromoteEphemeral {
            dir: Direction::Right
        })
        .is_err()
    );
    assert_eq!(
        s.apply(&LayoutAction::SetEphemeral { block: b("a") }),
        Err(LayoutError::DuplicateBlock(b("a")))
    );
    s.apply(&LayoutAction::SetEphemeral { block: b("e") }).unwrap();
    assert_eq!(names(&s), ["a"], "ephemeral is not in the tree");
    assert!(
        s.apply(&ins("e", None, Direction::Right)).is_err(),
        "ephemeral id is taken"
    );
    assert!(s.apply(&LayoutAction::Focus { block: b("e") }).is_err());
    s.apply(&LayoutAction::SetEphemeral { block: b("f") }).unwrap();
    s.apply(&LayoutAction::Remove { block: b("f") }).unwrap();
    assert!(s.ephemeral.is_none());
    s.apply(&LayoutAction::SetEphemeral { block: b("e") }).unwrap();
    s.apply(&LayoutAction::PromoteEphemeral { dir: Direction::Up })
        .unwrap();
    assert_eq!(names(&s), ["e", "a"]);
    assert_eq!(s.focused(), Some(&b("e")));
    assert!(s.ephemeral.is_none());
}

#[test]
fn promote_into_empty_layout_becomes_root() {
    let mut s = LayoutState::new();
    s.apply(&LayoutAction::SetEphemeral { block: b("e") }).unwrap();
    assert_eq!(s.compute_rects(B, 0.0), vec![(b("e"), B.centered(0.7))]);
    s.apply(&LayoutAction::PromoteEphemeral { dir: Direction::Left })
        .unwrap();
    assert_eq!(s.compute_rects(B, 0.0), vec![(b("e"), B)]);
}

#[test]
fn move_side_zone_and_center() {
    let mut s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Right),
        ins("c", None, Direction::Right),
    ])
    .unwrap();
    s.apply(&LayoutAction::Move {
        block: b("c"),
        target: b("a"),
        zone: DropZone::Top,
    })
    .unwrap();
    assert_eq!(names(&s), ["c", "a", "b"]);
    let rs = s.compute_rects(B, 0.0);
    assert_eq!(rs[0].1.x, rs[1].1.x);
    assert!(rs[0].1.y < rs[1].1.y);
    s.apply(&LayoutAction::Move {
        block: b("b"),
        target: b("c"),
        zone: DropZone::Center,
    })
    .unwrap();
    assert_eq!(names(&s), ["b", "a", "c"]);
    assert_eq!(
        s.apply(&LayoutAction::Move {
            block: b("a"),
            target: b("a"),
            zone: DropZone::Left
        }),
        Err(LayoutError::SameBlock(b("a")))
    );
    assert!(
        s.apply(&LayoutAction::Move {
            block: b("zz"),
            target: b("a"),
            zone: DropZone::Left
        })
        .is_err()
    );
    s.validate().unwrap();
}

#[test]
fn focus_direction_moves_and_noops_at_edges() {
    let mut s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Right),
        ins("c", None, Direction::Down),
    ])
    .unwrap();
    s.apply(&LayoutAction::FocusDirection { dir: Direction::Up })
        .unwrap();
    assert_eq!(s.focused(), Some(&b("b")));
    s.apply(&LayoutAction::FocusDirection {
        dir: Direction::Right,
    })
    .unwrap();
    assert_eq!(s.focused(), Some(&b("b")), "no neighbour → unchanged");
    s.apply(&LayoutAction::FocusDirection { dir: Direction::Left })
        .unwrap();
    assert_eq!(s.focused(), Some(&b("a")));
    assert_eq!(
        LayoutState::new().apply(&LayoutAction::FocusDirection { dir: Direction::Left }),
        Err(LayoutError::NoFocus)
    );
}

#[test]
fn json_roundtrip_and_rejection() {
    let mut s = replay(&[
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Down),
        LayoutAction::SetEphemeral { block: b("e") },
        LayoutAction::ToggleMagnify { block: b("a") },
    ])
    .unwrap();
    let split = s.root.as_ref().unwrap().id();
    s.apply(&LayoutAction::Resize {
        node: split,
        ratio: 0.37,
    })
    .unwrap();
    let v = s.to_json();
    assert_eq!(LayoutState::from_json(&v).unwrap(), s);
    assert_eq!(
        LayoutState::from_json(&serde_json::json!({})).unwrap(),
        LayoutState::new()
    );
    assert!(matches!(
        LayoutState::from_json(&serde_json::json!({"root": 5})),
        Err(LayoutError::Json(_))
    ));

    let mut bad = v.clone();
    bad["focus_stack"] = serde_json::json!(["zz"]);
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
    let mut bad = v.clone();
    bad["root"]["ratio"] = serde_json::json!(0.95);
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
    let mut bad = v.clone();
    bad["root"]["second"]["block"] = serde_json::json!("a");
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::DuplicateBlock(_))
    ));
    let mut bad = v.clone();
    bad["next_node_id"] = serde_json::json!(0);
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
    let mut bad = v.clone();
    bad["root"]["second"]["id"] = bad["root"]["id"].clone();
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
    let mut bad = v.clone();
    bad["ephemeral"] = serde_json::json!("b");
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
    let mut bad = v;
    bad["magnified"] = serde_json::json!("zz");
    assert!(matches!(
        LayoutState::from_json(&bad),
        Err(LayoutError::Invalid(_))
    ));
}

#[test]
fn actions_serialize_and_replay_deterministically() {
    let actions = vec![
        ins("a", None, Direction::Right),
        ins("b", None, Direction::Down),
        LayoutAction::Move {
            block: b("a"),
            target: b("b"),
            zone: DropZone::Bottom,
        },
    ];
    let json = serde_json::to_string(&actions).unwrap();
    let back: Vec<LayoutAction> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, actions);
    assert_eq!(replay(&back).unwrap(), replay(&actions).unwrap());
    assert!(replay(&[LayoutAction::Remove { block: b("x") }]).is_err());
}

#[test]
fn deep_300_node_split_chain_json_roundtrips_iteratively() {
    let mut s = LayoutState::new();
    for i in 0..300 {
        s.apply(&LayoutAction::Insert {
            block: BlockId::new(format!("b-{i:04}")),
            target: None,
            dir: if i % 2 == 0 {
                Direction::Right
            } else {
                Direction::Down
            },
        })
        .unwrap();
    }
    let v = s.to_json();
    let back = LayoutState::from_json(&v).expect("300-deep layout must roundtrip");
    assert_eq!(back, s);
    assert_eq!(back.blocks().len(), 300);
}

#[test]
fn minimize_restore_remove_from_tab_and_json_roundtrip() {
    let mut s = LayoutState::new();
    s.apply(&ins("a", None, Direction::Right)).unwrap();
    s.apply(&ins("b", Some("a"), Direction::Right)).unwrap();
    s.apply(&ins("c", Some("b"), Direction::Right)).unwrap();

    // Minimize middle block: removed from visible tree, kept in minimized dock.
    s.apply(&LayoutAction::Minimize { block: b("b") }).unwrap();
    assert_eq!(s.blocks(), vec![b("a"), b("c")]);
    assert_eq!(s.minimized(), &[b("b")]);
    assert_eq!(s.all_blocks(), vec![b("a"), b("c"), b("b")]);
    assert!(s.is_minimized(&b("b")));
    // Duplicate insert of minimized block is rejected atomically.
    assert!(matches!(
        s.apply(&LayoutAction::Place { block: b("b") }),
        Err(LayoutError::DuplicateBlock(_))
    ));
    // JSON round-trip preserves minimized blocks cleanly.
    let v = s.to_json();
    let back = LayoutState::from_json(&v).unwrap();
    assert_eq!(back, s);
    // Legacy JSON without `minimized` field still loads cleanly.
    let mut legacy = v.clone();
    legacy.as_object_mut().unwrap().remove("minimized");
    assert!(LayoutState::from_json(&legacy).unwrap().minimized().is_empty());

    // Minimize remaining visible panes all the way to an empty visible canvas.
    s.apply(&LayoutAction::Minimize { block: b("a") }).unwrap();
    s.apply(&LayoutAction::Minimize { block: b("c") }).unwrap();
    assert!(s.blocks().is_empty());
    assert_eq!(s.minimized(), &[b("b"), b("a"), b("c")]);
    assert!(s.focused().is_none());

    // Closing a minimized pane removes it from dock; last remaining block returns LastBlock.
    s.apply(&LayoutAction::Close { block: b("c") }).unwrap();
    assert_eq!(s.minimized(), &[b("b"), b("a")]);
    s.apply(&LayoutAction::Close { block: b("a") }).unwrap();
    assert_eq!(s.minimized(), &[b("b")]);
    assert!(matches!(
        s.apply(&LayoutAction::Close { block: b("b") }),
        Err(LayoutError::LastBlock(_))
    ));

    // Restore puts pane back into root and focuses it.
    s.apply(&LayoutAction::Restore { block: b("b") }).unwrap();
    assert_eq!(s.blocks(), vec![b("b")]);
    assert!(s.minimized().is_empty());
    assert_eq!(s.focused(), Some(&b("b")));

    // TileGrid preserves minimized panes while optimizing visible ones.
    s.apply(&LayoutAction::Place { block: b("x") }).unwrap();
    s.apply(&LayoutAction::Place { block: b("y") }).unwrap();
    s.apply(&LayoutAction::Minimize { block: b("y") }).unwrap();
    s.apply(&LayoutAction::TileGrid {
        blocks: vec![b("x"), b("b")],
        rows: 1,
        cols: 2,
    })
    .unwrap();
    assert_eq!(s.blocks(), vec![b("x"), b("b")]);
    assert_eq!(s.minimized(), &[b("y")]);

    // RemoveFromTab detaches minimized, visible, or sole remaining block without LastBlock error.
    s.apply(&LayoutAction::RemoveFromTab { block: b("y") }).unwrap();
    assert!(s.minimized().is_empty());
    s.apply(&LayoutAction::RemoveFromTab { block: b("x") }).unwrap();
    assert_eq!(s.blocks(), vec![b("b")]);
    s.apply(&LayoutAction::RemoveFromTab { block: b("b") }).unwrap();
    assert!(s.blocks().is_empty());
    assert!(s.root.is_none());
}
