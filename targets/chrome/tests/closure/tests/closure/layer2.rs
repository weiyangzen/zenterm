//! Layer 2 (tabs): terminal tabs and git worktree tabs against real temp repositories.
use crate::{model_err, open_new};
use zenterm_chrome_closure::{Repo, branches, git, memory_store, worktrees};
use zenterm_core::{TabId, TabKind, WorkspaceId};
use zenterm_cwd::HotCwdBus;
use zenterm_view_api::view_kind;
use zenterm_window_shell::ShellCore;
use zenterm_workspace_model::{ModelError, TabCloseOutcome, WORKTREES_DIR, WorkspaceModel};

fn titles(m: &WorkspaceModel, ws: &WorkspaceId) -> Vec<String> {
    m.tabs(ws).into_iter().map(|t| t.title).collect()
}

fn tab(m: &WorkspaceModel, ws: &WorkspaceId, id: &TabId) -> zenterm_core::Tab {
    m.tabs(ws).into_iter().find(|t| &t.id == id).expect("tab present")
}

#[test]
fn layer2_term_and_worktree_lifecycle() {
    let repo = Repo::new();
    let store = memory_store();
    let mut m = WorkspaceModel::load(store.clone()).expect("load");
    let ws = open_new(&mut m, &repo.root);
    let main = m.tabs(&ws)[0].clone();
    assert!(main.is_main());
    assert_eq!(main.root_path, repo.root.to_str().expect("utf8"));

    // Terminal tabs: appended, activated, lowest free "term N" title.
    let t1 = m.new_term_tab(&ws).expect("term 1");
    let t2 = m.new_term_tab(&ws).expect("term 2");
    assert_eq!(titles(&m, &ws), ["main", "term 1", "term 2"]);
    assert_eq!(m.active_tab(&ws).map(|t| t.id), Some(t2.clone()));
    assert_eq!(tab(&m, &ws, &t1).kind, TabKind::TermTab);
    assert_eq!(m.close_tab(&t1, false).expect("close"), TabCloseOutcome::Closed);
    let t3 = m.new_term_tab(&ws).expect("term again");
    assert_eq!(titles(&m, &ws), ["main", "term 2", "term 1"]);

    // Worktree tab: a real checkout at <root>/.zenterm-worktrees/<name> on a new branch.
    let wt = m.new_worktree_tab(&ws, "feat-x").expect("worktree");
    let dir = repo.worktree_dir("feat-x");
    let dir_text = dir.to_str().expect("utf8").to_owned();
    assert!(dir.join("README.md").is_file(), "worktree is checked out");
    assert!(branches(&repo.root).contains(&"feat-x".to_owned()));
    assert!(worktrees(&repo.root).contains(&dir_text));
    let t = tab(&m, &ws, &wt);
    assert_eq!(
        t.kind,
        TabKind::GitWorktree {
            name: "feat-x".into(),
            branch: "feat-x".into(),
            root: dir_text.clone(),
        }
    );
    assert_eq!(t.root_path, dir_text);
    assert_eq!(m.active_tab(&ws).map(|t| t.id), Some(wt.clone()));
    assert_eq!(
        git(&repo.root, &["status", "--porcelain", "--untracked-files=all"]),
        "",
        "the managed worktree dir is excluded from the main checkout"
    );

    // A second tab with the same worktree name is refused without touching git state.
    let before = repo.observe();
    let dup = m.new_worktree_tab(&ws, "feat-x").expect_err("duplicate worktree");
    assert!(matches!(model_err(&dup), ModelError::WorktreeExists(_)));
    assert_eq!(repo.observe(), before);

    // The branch label is read back from git.
    git(&dir, &["checkout", "--quiet", "-b", "feat-x-2"]);
    assert_eq!(
        m.refresh_branch(&wt).expect("refresh"),
        Some("feat-x-2".to_owned())
    );
    assert_eq!(tab(&m, &ws, &wt).branch(), Some("feat-x-2"));
    assert_eq!(m.refresh_branch(&t3).expect("term tab"), None);

    // Renaming changes the label only.
    m.rename_tab(&wt, "pty work").expect("rename");
    let t = tab(&m, &ws, &wt);
    assert_eq!(t.title, "pty work");
    assert_eq!(t.worktree_root(), Some(dir_text.as_str()));
    let dup_title = m.rename_tab(&t3, "pty work").expect_err("duplicate title");
    assert!(matches!(model_err(&dup_title), ModelError::Label(_)));

    // Reorder: Main stays first.
    let order: Vec<TabId> = vec![main.id.clone(), wt.clone(), t3.clone(), t2.clone()];
    m.reorder_tabs(&ws, &order).expect("reorder");
    assert_eq!(m.tabs(&ws).into_iter().map(|t| t.id).collect::<Vec<_>>(), order);
    let main_moved = m
        .reorder_tabs(&ws, &[wt.clone(), main.id.clone(), t3.clone(), t2.clone()])
        .expect_err("main must stay first");
    assert!(matches!(model_err(&main_moved), ModelError::InvalidOrder(_)));
    assert_eq!(
        m.close_tab(&main.id, true).expect("close main"),
        TabCloseOutcome::RefusedMain
    );

    // Persistence: a reload restores every tab (kind, title, branch, order) exactly.
    let reloaded = WorkspaceModel::load(store.clone()).expect("reload");
    assert_eq!(reloaded.tabs(&ws), m.tabs(&ws));
    assert_eq!(reloaded.active_tab(&ws), m.active_tab(&ws));

    // Closing a clean worktree removes the checkout but keeps the branches.
    m.activate_tab(&wt).expect("activate");
    assert_eq!(
        m.close_tab(&wt, false).expect("close wt"),
        TabCloseOutcome::Closed
    );
    assert!(!dir.exists(), "clean worktree removed from disk");
    assert_eq!(worktrees(&repo.root).len(), 1);
    let br = branches(&repo.root);
    assert!(
        br.contains(&"feat-x".to_owned()) && br.contains(&"feat-x-2".to_owned()),
        "{br:?}"
    );
    assert_eq!(
        m.active_tab(&ws).map(|t| t.id),
        Some(t3.clone()),
        "the right neighbour becomes active"
    );

    // Re-creating a worktree for an existing branch attaches to it (no new branch).
    let again = m.new_worktree_tab(&ws, "feat-x").expect("reattach");
    assert_eq!(branches(&repo.root), br);
    assert_eq!(tab(&m, &ws, &again).branch(), Some("feat-x"));

    // A folder that is not a repository: refused, nothing created on disk.
    let plain = tempfile::tempdir().expect("tempdir");
    let other = open_new(&mut m, plain.path());
    assert!(m.new_worktree_tab(&other, "feat-y").is_err());
    assert!(!plain.path().join(WORKTREES_DIR).exists());
    assert_eq!(m.tabs(&other).len(), 1);

    // Closing the workspace drops its tabs but leaves git worktrees on disk.
    m.activate(&ws).expect("activate ws");
    m.close_workspace(&ws, false).expect("close ws");
    assert!(repo.worktree_dir("feat-x").join("README.md").is_file());
    assert!(m.tabs(&ws).is_empty());

    // Through the window shell: the worktree tab's default pane is a terminal rooted in the
    // worktree, and the hot-CWD context carries the worktree branch.
    let ws = open_new(&mut m, &repo.root);
    let wt = m.new_worktree_tab(&ws, "feat-z").expect("worktree z");
    let mut core = ShellCore::new(m, HotCwdBus::new("/home/closure"), view_kind::TERM);
    core.refresh().expect("refresh");
    let (active, panes) = core.active_panes().expect("panes");
    assert_eq!(active, wt);
    let spec = panes.specs.values().next().expect("one pane");
    assert_eq!(spec.view, view_kind::TERM);
    let z = repo.worktree_dir("feat-z");
    assert_eq!(spec.cwd.as_deref(), z.to_str());
    let ctx = core.bus().state().context().clone();
    let tab_ctx = ctx.tab.expect("tab context");
    assert_eq!(tab_ctx.git_branch.as_deref(), Some("feat-z"));
    assert_eq!(Some(tab_ctx.root.as_str()), z.to_str());
}

#[test]
fn worktree_dirty_refuse_close() {
    let repo = Repo::new();
    let mut m = WorkspaceModel::load(memory_store()).expect("load");
    let ws = open_new(&mut m, &repo.root);
    let wt = m.new_worktree_tab(&ws, "dirty-wt").expect("worktree");
    let dir = repo.worktree_dir("dirty-wt");

    let refused = |m: &mut WorkspaceModel, n: usize| {
        assert_eq!(
            m.close_tab(&wt, false).expect("close"),
            TabCloseOutcome::RefusedDirty { changed_files: n }
        );
        assert!(dir.join("README.md").is_file(), "dirty worktree stays on disk");
        assert!(m.tabs(&ws).iter().any(|t| t.id == wt), "and its tab stays open");
    };

    // Untracked, ignored and modified files each count as dirty.
    std::fs::write(dir.join("notes.txt"), "wip\n").expect("untracked");
    refused(&mut m, 1);
    std::fs::remove_file(dir.join("notes.txt")).expect("rm");
    std::fs::write(dir.join("build.log"), "noise\n").expect("ignored");
    refused(&mut m, 1);
    std::fs::write(dir.join("README.md"), "changed\n").expect("modify");
    refused(&mut m, 2);
    let reloaded = WorkspaceModel::load(m.store().clone()).expect("reload");
    assert!(
        reloaded.tabs(&ws).iter().any(|t| t.id == wt),
        "refusal is persisted as no-op"
    );

    // Forced close removes the checkout (and only the checkout).
    assert_eq!(m.close_tab(&wt, true).expect("force"), TabCloseOutcome::Closed);
    assert!(!dir.exists());
    assert!(branches(&repo.root).contains(&"dirty-wt".to_owned()));
    assert_eq!(
        git(&repo.root, &["status", "--porcelain"]),
        "",
        "main checkout untouched"
    );

    // A clean worktree closes without force.
    let clean = m.new_worktree_tab(&ws, "clean-wt").expect("worktree");
    assert_eq!(
        m.close_tab(&clean, false).expect("close"),
        TabCloseOutcome::Closed
    );
    assert!(!repo.worktree_dir("clean-wt").exists());
    assert_eq!(m.tabs(&ws).len(), 1);
}
