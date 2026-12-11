//! `zt jobmanager`: runs the durable job holder (`zenterm-durable-job`).
//!
//! The holder owns reattachable shell jobs: their PTYs, bounded output rings,
//! and a `0600` Unix socket (peer UID checked) that clients attach to. Jobs are
//! recorded in the app database (`zenterm_config::paths::db_path()`) unless
//! `--db` says otherwise. `--detach` relaunches the holder in its own process
//! group with null stdio, prints its pid and returns.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use serde_json::json;
use zenterm_durable_job::{JobServer, JobServerConfig, default_socket_path};

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::output;
use crate::transport::Ctx;

pub const JOBMANAGER: Command = Command {
    name: "jobmanager",
    summary: "durable job holder (started by zenterm; owns reattachable shell jobs)",
    help: "Usage: zt jobmanager [--socket <path>] [--db <path>] [--ring-bytes <n>]\n                     \
           [--idle-exit <secs>] [--detach]\n\n\
           Serves durable, reattachable shell jobs in the foreground until shut down.\n\n      \
           --socket <path>    job socket (default: $ZENTERM_JOBS_SOCK, else <tmp>/zenterm-<uid>/jobs.sock)\n      \
           --db <path>        job database (default: the zenterm app database)\n      \
           --ring-bytes <n>   output kept per job for replay on reattach (default 2 MiB)\n      \
           --idle-exit <s>    exit after <s> seconds with no running job and no client\n      \
           --detach           run in the background and print the holder's pid\n",
    spec: Spec::new(&[
        Flag::value("socket", None),
        Flag::value("db", None),
        Flag::value("ring-bytes", None),
        Flag::value("idle-exit", None),
        Flag::switch("detach", None),
    ]),
    run: jobmanager,
    hidden: false,
};

/// Smallest accepted ring (anything less makes replay useless).
const MIN_RING_BYTES: usize = 4 * 1024;

/// Builds the server configuration from the flags.
fn config(m: &Matches) -> Result<JobServerConfig> {
    let socket = m
        .value("socket")
        .map(PathBuf::from)
        .unwrap_or_else(default_socket_path);
    let mut cfg = JobServerConfig::new(socket);
    cfg.db_path = Some(match m.value("db") {
        Some(p) => PathBuf::from(p),
        None => {
            let data = zenterm_config::paths::data_dir();
            zenterm_config::paths::ensure_private_dir(&data)
                .map_err(|e| CliError::io(format!("create {}", data.display()), e))?;
            zenterm_config::paths::db_path()
        }
    });
    if let Some(n) = m.value("ring-bytes") {
        cfg.ring_bytes = n.parse().ok().filter(|n| *n >= MIN_RING_BYTES).ok_or_else(|| {
            CliError::Invalid(format!(
                "jobmanager: --ring-bytes must be an integer >= {MIN_RING_BYTES}"
            ))
        })?;
    }
    if let Some(s) = m.value("idle-exit") {
        let secs: u64 = s
            .parse()
            .map_err(|_| CliError::Invalid("jobmanager: --idle-exit must be whole seconds".into()))?;
        cfg.idle_exit = Some(Duration::from_secs(secs));
    }
    Ok(cfg)
}

/// Relaunches `zt jobmanager <args minus --detach>` in a new process group.
fn detach() -> Result<u32> {
    let exe = std::env::current_exe().map_err(|e| CliError::io("locate zt", e))?;
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--detach").collect();
    let mut cmd = Process::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    cmd.process_group(0);
    #[cfg(windows)]
    {
        // DETACHED_PROCESS and CREATE_NO_WINDOW are mutually exclusive per Win32 CreateProcessW docs.
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    let child = cmd
        .spawn()
        .map_err(|e| CliError::io("start detached job holder", e))?;
    Ok(child.id())
}

fn jobmanager(ctx: &Ctx, m: &Matches) -> Result<()> {
    m.max_positionals(0, "jobmanager")?;
    let cfg = config(m)?;
    if m.flag("detach") {
        let pid = detach()?;
        return if ctx.json {
            output::json(&json!({ "pid": pid, "socket": cfg.socket_path.to_string_lossy() }))
        } else {
            output::out(&format!("{pid}\n"))
        };
    }
    let server = JobServer::bind(cfg).map_err(|e| CliError::Invalid(format!("jobmanager: {e}")))?;
    server
        .run()
        .map_err(|e| CliError::Invalid(format!("jobmanager: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;

    fn m(a: &[&str]) -> Result<Matches> {
        let a: Vec<String> = a.iter().map(|s| (*s).to_owned()).collect();
        parse(&JOBMANAGER.spec, "jobmanager", &a)
    }

    #[test]
    fn flags_map_to_config() {
        let c = config(
            &m(&[
                "--socket",
                "/tmp/j.sock",
                "--db",
                "/tmp/j.db",
                "--ring-bytes",
                "65536",
                "--idle-exit",
                "30",
            ])
            .expect("parse"),
        )
        .expect("config");
        assert_eq!(c.socket_path, PathBuf::from("/tmp/j.sock"));
        assert_eq!(c.db_path, Some(PathBuf::from("/tmp/j.db")));
        assert_eq!(c.ring_bytes, 65536);
        assert_eq!(c.idle_exit, Some(Duration::from_secs(30)));
    }

    #[test]
    fn bad_values_are_rejected() {
        for bad in [
            &["--db", "/tmp/x", "--ring-bytes", "10"][..],
            &["--db", "/tmp/x", "--ring-bytes", "lots"],
            &["--db", "/tmp/x", "--idle-exit", "-1"],
        ] {
            assert!(config(&m(bad).expect("parse")).is_err(), "{bad:?}");
        }
        assert!(m(&["--frob"]).is_err());
    }

    #[test]
    fn serves_and_exits_when_idle() {
        let d = tempfile::Builder::new().prefix("ztj").tempdir().expect("tmp");
        let sock = d.path().join("j.sock");
        let db = d.path().join("j.db");
        let s = sock.to_str().expect("utf8");
        let matches = m(&[
            "--socket",
            s,
            "--db",
            db.to_str().expect("utf8"),
            "--idle-exit",
            "0",
        ])
        .expect("parse");
        let ctx = Ctx {
            json: false,
            block: None,
            socket: "/nonexistent".into(),
            push_skips_socket: false,
        };
        jobmanager(&ctx, &matches).expect("idle exit");
        assert!(!sock.exists(), "socket removed on exit");
        assert!(db.exists(), "database created");
    }
}
