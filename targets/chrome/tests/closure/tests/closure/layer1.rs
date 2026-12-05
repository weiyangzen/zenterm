//! Layer 1 (workspaces): CRUD, duplicate-folder select, the last-workspace guard.
use crate::{model_err, open_new, strip};
use zenterm_chrome_closure::memory_store;
use zenterm_core::ConnectionRef;
use zenterm_workspace_model::{
    CloseOutcome, LabelError, MAX_WORKSPACES, ModelError, OpenOutcome, TwoLayerChromeEvent as Ev,
    WorkspaceModel,
};

fn tmpdirs(n: usize) -> Vec<tempfile::TempDir> {
    (0..n).map(|_| tempfile::tempdir().expect("tempdir")).collect()
}

#[test]
fn layer1_crud_duplicate_select() {
    let store = memory_store();
    let mut m = WorkspaceModel::load(store.clone()).expect("load");
    assert!(m.workspaces().is_empty(), "an empty store yields an empty model");
    let dirs = tmpdirs(4);

    // Create: each new card is inserted right after the active one and activated.
    let a = open_new(&mut m, dirs[0].path());
    let b = open_new(&mut m, dirs[1].path());
    let c = open_new(&mut m, dirs[2].path());
    assert_eq!(strip(&m), [a.clone(), b.clone(), c.clone()]);
    assert_eq!(m.active_id(), Some(&c));
    m.activate(&a).expect("activate a");
    let d = open_new(&mut m, dirs[3].path());
    assert_eq!(strip(&m), [a.clone(), d.clone(), b.clone(), c.clone()]);
    for w in m.workspaces() {
        let tabs = m.tabs(&w.id);
        assert_eq!(tabs.len(), 1, "a new workspace has exactly its Main tab");
        assert!(tabs[0].is_main());
        assert_eq!(m.active_tab(&w.id).map(|t| t.id), Some(tabs[0].id.clone()));
    }
    m.drain_events();

    // Duplicate: the same canonical folder (spelled differently, or via a symlink) selects
    // the existing card and never creates a second one.
    let spelled = dirs[1].path().join(".").join("");
    assert_eq!(
        m.open_folder(&spelled, ConnectionRef::Local).expect("reopen"),
        OpenOutcome::Selected(b.clone())
    );
    assert_eq!(m.active_id(), Some(&b));
    let ev = m.drain_events();
    assert!(
        ev.contains(&Ev::WorkspaceSelectedExisting { workspace: b.clone() }),
        "{ev:?}"
    );
    assert!(
        !ev.iter().any(|e| matches!(e, Ev::WorkspaceOpened { .. })),
        "{ev:?}"
    );
    let links = tempfile::tempdir().expect("tempdir");
    let link = links.path().join("link-to-c");
    std::os::unix::fs::symlink(dirs[2].path(), &link).expect("symlink");
    assert_eq!(
        m.open_folder(&link, ConnectionRef::Local).expect("open symlink"),
        OpenOutcome::Selected(c.clone())
    );
    assert_eq!(m.workspaces().len(), 4);

    // Rename: trimmed, unique, no control/bidi characters; empty resets to the folder name.
    m.rename(&a, "  Alpha  ").expect("rename");
    let label = |m: &WorkspaceModel, id| {
        m.workspaces()
            .into_iter()
            .find(|w| &w.id == id)
            .map(|w| w.display_name().to_owned())
            .expect("workspace")
    };
    assert_eq!(label(&m, &a), "Alpha");
    let dup = m.rename(&b, "Alpha").expect_err("duplicate label");
    assert!(matches!(
        model_err(&dup),
        ModelError::Label(LabelError::Duplicate)
    ));
    let ctl = m.rename(&b, "evil\u{1b}[2J").expect_err("escape in label");
    assert!(matches!(
        model_err(&ctl),
        ModelError::Label(LabelError::ControlChars)
    ));
    let bidi = m.rename(&b, "a\u{202E}b").expect_err("bidi override in label");
    assert!(matches!(
        model_err(&bidi),
        ModelError::Label(LabelError::ControlChars)
    ));
    let folder_name = dirs[1]
        .path()
        .canonicalize()
        .expect("canonical")
        .file_name()
        .expect("name")
        .to_string_lossy()
        .into_owned();
    assert_eq!(label(&m, &b), folder_name, "refused renames change nothing");

    // Reorder: only permutations are accepted.
    let order = [c.clone(), b.clone(), d.clone(), a.clone()];
    m.reorder(&order).expect("reorder");
    assert_eq!(strip(&m), order);
    let bad = m.reorder(&[c.clone(), b.clone()]).expect_err("not a permutation");
    assert!(matches!(model_err(&bad), ModelError::InvalidOrder(_)));
    let twice = m
        .reorder(&[c.clone(), c.clone(), d.clone(), a.clone()])
        .expect_err("duplicate in order");
    assert!(matches!(model_err(&twice), ModelError::InvalidOrder(_)));
    assert_eq!(strip(&m), order);

    // Delete: closing the active card activates its right neighbour; closing another card
    // keeps the active one. Only the closed workspace's own tabs are dropped.
    m.activate(&b).expect("activate b");
    let b_main = m.tabs(&b)[0].id.clone();
    assert_eq!(
        m.close_workspace(&b, false).expect("close b"),
        CloseOutcome::Closed {
            next_active: Some(d.clone())
        }
    );
    assert_eq!(m.active_id(), Some(&d));
    assert!(store.get_tab(&b_main).expect("get tab").is_none());
    assert_eq!(
        m.close_workspace(&c, false).expect("close c"),
        CloseOutcome::Closed {
            next_active: Some(d.clone())
        }
    );
    assert_eq!(strip(&m), [d.clone(), a.clone()]);
    for w in [&d, &a] {
        assert_eq!(
            store.list_tabs(w).expect("tabs").len(),
            1,
            "siblings keep their tabs"
        );
    }

    // Reopening a closed folder creates a fresh card (with the same deterministic id).
    let again = open_new(&mut m, dirs[1].path());
    assert_eq!(again, b, "workspace ids derive from (connection, canonical root)");

    // Persistence: a reload restores order, active card, labels and tabs exactly.
    let reloaded = WorkspaceModel::load(store.clone()).expect("reload");
    assert_eq!(strip(&reloaded), strip(&m));
    assert_eq!(reloaded.active_id(), m.active_id());
    assert_eq!(label(&reloaded, &a), "Alpha");
    for w in m.workspaces() {
        assert_eq!(reloaded.tabs(&w.id), m.tabs(&w.id));
    }
}

#[test]
fn layer1_last_workspace_guard() {
    let store = memory_store();
    let mut m = WorkspaceModel::load(store.clone()).expect("load");
    let dirs = tmpdirs(2);
    let only = open_new(&mut m, dirs[0].path());
    m.drain_events();

    // Without confirmation nothing changes.
    assert_eq!(
        m.close_workspace(&only, false).expect("close last"),
        CloseOutcome::NeedsQuitConfirmation
    );
    assert_eq!(strip(&m), std::slice::from_ref(&only));
    assert_eq!(m.active_id(), Some(&only));
    assert!(m.drain_events().is_empty(), "a refused close emits nothing");

    // Confirmed: quit is requested, but the model never becomes empty and the workspace
    // survives in the store for the next launch.
    assert_eq!(
        m.close_workspace(&only, true).expect("confirm"),
        CloseOutcome::QuitRequested
    );
    assert_eq!(m.drain_events(), vec![Ev::QuitRequested]);
    assert_eq!(strip(&m), std::slice::from_ref(&only));
    let relaunch = WorkspaceModel::load(store.clone()).expect("reload");
    assert_eq!(strip(&relaunch), std::slice::from_ref(&only));
    assert_eq!(relaunch.tabs(&only).len(), 1);

    // With two cards the guard does not apply until one is left again.
    let second = open_new(&mut m, dirs[1].path());
    assert_eq!(
        m.close_workspace(&only, false).expect("close first"),
        CloseOutcome::Closed {
            next_active: Some(second.clone())
        }
    );
    assert_eq!(
        m.close_workspace(&second, false).expect("close the new last"),
        CloseOutcome::NeedsQuitConfirmation
    );
    assert_eq!(strip(&m), std::slice::from_ref(&second));

    // The Main tab of the last workspace is not a back door.
    let main = m.tabs(&second)[0].id.clone();
    assert_eq!(
        m.close_tab(&main, true).expect("close main"),
        zenterm_workspace_model::TabCloseOutcome::RefusedMain
    );
    assert_eq!(m.tabs(&second).len(), 1);

    // Bounded strip: at the limit new folders are refused, duplicates still select.
    let many = tmpdirs(MAX_WORKSPACES);
    for d in &many[..MAX_WORKSPACES - 1] {
        open_new(&mut m, d.path());
    }
    assert_eq!(m.workspaces().len(), MAX_WORKSPACES);
    assert_eq!(
        m.open_folder(many[MAX_WORKSPACES - 1].path(), ConnectionRef::Local)
            .expect("over the limit"),
        OpenOutcome::LimitReached
    );
    assert_eq!(m.workspaces().len(), MAX_WORKSPACES);
    assert_eq!(
        m.open_folder(dirs[1].path(), ConnectionRef::Local)
            .expect("duplicate at the limit"),
        OpenOutcome::Selected(second)
    );
}
