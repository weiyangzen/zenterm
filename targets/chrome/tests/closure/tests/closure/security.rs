//! LRN-006 worktree-name corpus: every hostile name is refused by the model's
//! add-worktree path before any process is spawned or anything is created on disk.
use crate::{model_err, open_new};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use zenterm_chrome_closure::{FIXTURE_GIT_ENV, Repo, memory_store, real_git, worktree_name_corpus};
use zenterm_workspace_model::{ModelError, WORKTREES_DIR, WorkspaceModel, validate_worktree_name};

/// Env var naming the log written by the intercepting `git` (set only for the re-exec).
const GIT_LOG_ENV: &str = "ZT_CLOSURE_GIT_LOG";
const INNER: &str = "security::worktree_name_corpus_spawns_no_git";

/// Replay every corpus payload through `new_worktree_tab` and check each refusal.
fn replay_corpus(m: &mut WorkspaceModel, repo: &Repo) -> usize {
    let ws = m.active_id().cloned().expect("active workspace");
    let tabs = m.tabs(&ws);
    let before = repo.observe();
    m.drain_events();
    let corpus = worktree_name_corpus();
    for case in &corpus {
        let err = m
            .new_worktree_tab(&ws, &case.payload)
            .expect_err(&format!("{}: hostile worktree name accepted", case.id));
        // The pure validator is the first statement of the add path: refusal by it means no
        // git process ran and no directory was prepared.
        assert!(
            matches!(model_err(&err), ModelError::WorktreeName(_)),
            "{}: refused too late ({err:#})",
            case.id
        );
        assert!(
            !repo.root.join(WORKTREES_DIR).exists(),
            "{}: dir created",
            case.id
        );
        assert_eq!(
            repo.observe(),
            before,
            "{}: repository or filesystem changed",
            case.id
        );
        assert_eq!(m.tabs(&ws), tabs, "{}: tab list changed", case.id);
        assert!(m.drain_events().is_empty(), "{}: events emitted", case.id);
    }
    corpus.len()
}

#[test]
fn worktree_name_injection_rejected() {
    let corpus = worktree_name_corpus();
    assert!(
        corpus.len() >= 2,
        "worktree_name corpus too small ({})",
        corpus.len()
    );
    for case in &corpus {
        assert!(
            validate_worktree_name(&case.payload).is_err(),
            "{}: validator accepted {:?}",
            case.id,
            case.payload
        );
    }
    for ok in ["feat-x", "fix_1.2", "a"] {
        assert!(validate_worktree_name(ok).is_ok(), "{ok}");
    }

    // State level: in-process replay through the model.
    let repo = Repo::new();
    let mut m = WorkspaceModel::load(memory_store()).expect("load");
    open_new(&mut m, &repo.root);
    assert_eq!(replay_corpus(&mut m, &repo), corpus.len());

    // Process level: re-run the replay in a child test process whose PATH resolves `git` to
    // a wrapper logging every call that is not a fixture call (the model clears the child
    // environment, so its calls are always logged); the log must stay empty for the corpus
    // and fill for a valid name.
    let bin = tempfile::tempdir().expect("tempdir");
    let log = bin.path().join("git-invocations.log");
    let wrapper = bin.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n[ -n \"${fixture}\" ] || printf '%s\\n' \"$*\" >> {log}\nexec {git} \"$@\"\n",
            fixture = FIXTURE_GIT_ENV,
            log = sh_quote(&log),
            git = sh_quote(&real_git())
        ),
    )
    .expect("write wrapper");
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = std::env::join_paths(
        std::iter::once(bin.path().to_path_buf()).chain(
            std::env::var_os("PATH")
                .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
                .unwrap_or_default(),
        ),
    )
    .expect("PATH");
    let out = Command::new(std::env::current_exe().expect("test binary"))
        .args([INNER, "--exact", "--ignored", "--test-threads=1", "--nocapture"])
        .env("PATH", path)
        .env(GIT_LOG_ENV, &log)
        .output()
        .expect("re-run test binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "child replay failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Child half of [`worktree_name_injection_rejected`] (skipped unless re-executed by it).
#[test]
#[ignore = "re-executed by worktree_name_injection_rejected with an intercepting git"]
fn worktree_name_corpus_spawns_no_git() {
    let Some(log) = std::env::var_os(GIT_LOG_ENV) else {
        return;
    };
    let log = Path::new(&log);
    let repo = Repo::new();
    let mut m = WorkspaceModel::load(memory_store()).expect("load");
    open_new(&mut m, &repo.root);
    // Fixture setup went through the wrapper too; start counting now.
    std::fs::write(log, "").expect("truncate log");
    replay_corpus(&mut m, &repo);
    let calls = std::fs::read_to_string(log).unwrap_or_default();
    assert!(calls.is_empty(), "hostile names reached git:\n{calls}");

    // Positive control: the wrapper does see the model's git calls for a valid name.
    let ws = m.active_id().cloned().expect("ws");
    m.new_worktree_tab(&ws, "feat-ok").expect("valid worktree");
    let calls = std::fs::read_to_string(log).unwrap_or_default();
    assert!(
        calls.contains("worktree add"),
        "wrapper not on the model's PATH:\n{calls}"
    );
}

/// Single-quote `p` for `/bin/sh`.
fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}
