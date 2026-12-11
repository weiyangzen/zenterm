//! Durable local terminals (`blueprints/V12_FIXES_SPEC.md` §4.1): start the job holder
//! `zenterm-jobd` when its socket does not answer, reap jobs whose pane is gone, and kill
//! every job on a normal quit (a crash leaves them running for the next launch to reattach).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use zenterm_store::Store;
use zenterm_term_view::DurableJobs;
use zenterm_view_api::BlockId;

/// File name of the holder binary, shipped next to the app binary.
pub const HOLDER_BIN: &str = if cfg!(windows) { "zenterm-jobd.exe" } else { "zenterm-jobd" };
/// How long start-up waits for a freshly started holder to answer.
const HOLDER_WAIT: Duration = Duration::from_secs(3);
/// How often jobs of closed panes are reaped.
const REAP_EVERY: Duration = Duration::from_secs(2);
/// The holder exits this long after its last job ended and its last client left (after a
/// normal quit). While the app runs, the reaper restarts it if it went away.
pub const HOLDER_IDLE_EXIT_SECS: u64 = 60;

/// The holder binary: next to the running executable, else on `PATH`.
pub fn holder_binary() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().map(|e| e.with_file_name(HOLDER_BIN));
    if let Some(p) = beside.filter(|p| p.is_file()) {
        return Some(p);
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join(HOLDER_BIN))
        .find(|p| p.is_file())
}

/// `true` if the holder at `jobs`' socket answers.
pub fn holder_alive(jobs: &DurableJobs) -> bool {
    jobs.client().and_then(|c| c.ping().map_err(std::io::Error::other)).is_ok()
}

/// Make sure a holder serves `jobs`' socket: reuse a running one (the one that kept the panes
/// alive across a crash), else start `zenterm-jobd --detach` and wait for it. `false` means
/// panes fall back to in-process PTYs (the restore layer does that by itself).
pub fn ensure_holder(jobs: &DurableJobs) -> bool {
    if holder_alive(jobs) {
        return true;
    }
    let Some(bin) = holder_binary() else {
        tracing::warn!("{HOLDER_BIN} not found; terminals will not survive a crash");
        return false;
    };
    if let Err(e) = start_holder(&bin, jobs.socket_path()) {
        tracing::warn!(error = %e, bin = %bin.display(), "cannot start the job holder");
        return false;
    }
    let deadline = Instant::now() + HOLDER_WAIT;
    while Instant::now() < deadline {
        if holder_alive(jobs) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    tracing::warn!("the job holder did not answer in time");
    false
}

fn start_holder(bin: &Path, socket: &Path) -> std::io::Result<()> {
    let mut cmd = Command::new(bin);
    cmd.arg("--socket")
        .arg(socket)
        .arg("--idle-exit")
        .arg(HOLDER_IDLE_EXIT_SECS.to_string())
        .arg("--detach")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW (avoid combining with mutually exclusive DETACHED_PROCESS).
        cmd.creation_flags(0x0000_0200 | 0x0800_0000);
    }
    let status = cmd.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("{HOLDER_BIN} exited with {status}")))
    }
}

/// Whether `block` still exists in `store` (its pane is open or restorable).
fn block_exists(store: &Store, block: &BlockId) -> bool {
    match store.get_block(block) {
        Ok(found) => found.is_some(),
        // When unsure, keep the job: reaping is destructive.
        Err(_) => true,
    }
}

/// Reap now, then every [`REAP_EVERY`] on a helper thread: kills and removes the jobs of
/// panes that were closed (their block row is gone). Closing a pane only unmounts its view,
/// which detaches; this is what ends its shell.
pub fn start_reaper(jobs: Arc<DurableJobs>, store: Arc<Store>) {
    std::thread::Builder::new()
        .name("zenterm-job-reaper".into())
        .spawn(move || {
            loop {
                if holder_alive(&jobs) || ensure_holder(&jobs) {
                    let n = jobs.reap_orphans(&|b| block_exists(&store, b));
                    if n > 0 {
                        tracing::debug!(reaped = n, "removed jobs of closed panes");
                    }
                }
                std::thread::sleep(REAP_EVERY);
            }
        })
        .map(drop)
        .unwrap_or_else(|e| tracing::warn!(error = %e, "cannot start the job reaper"));
}

/// Normal quit: kill and remove every job this app owns (the holder then idle-exits).
pub fn on_quit(jobs: &DurableJobs) {
    let n = jobs.close_all();
    tracing::debug!(closed = n, "closed durable jobs on quit");
}
