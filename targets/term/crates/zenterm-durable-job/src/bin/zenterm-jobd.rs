//! `zenterm-jobd` — standalone durable job holder.
//!
//! ```text
//! zenterm-jobd [--socket PATH] [--db PATH] [--ring-bytes N] [--idle-exit SECS] [--detach]
//! ```
//!
//! Serves [`zenterm_durable_job::JobServer`] in the foreground; `--detach`
//! re-launches itself in a new process group with null stdio (so closing the
//! launching terminal does not hang it up), prints the child pid and exits.
#![forbid(unsafe_code)]

#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;
use zenterm_durable_job::{JobServer, JobServerConfig, default_socket_path};

const USAGE: &str = "usage: zenterm-jobd [--socket PATH] [--db PATH] [--ring-bytes N] [--nofile-limit N] [--idle-exit SECS] [--detach]";

/// Default target soft `RLIMIT_NOFILE` for `zenterm-jobd` (`TRM-015`).
const DEFAULT_NOFILE_LIMIT: u64 = 65_536;

#[derive(Debug, PartialEq)]
struct Args {
    config: JobServerConfig,
    nofile_limit: u64,
    detach: bool,
}

fn parse(mut argv: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut socket = None;
    let mut db = None;
    let mut ring_bytes = None;
    let mut nofile_limit = DEFAULT_NOFILE_LIMIT;
    let mut idle = None;
    let mut detach = false;
    while let Some(a) = argv.next() {
        let mut value = |name: &str| argv.next().ok_or_else(|| format!("{name} needs a value"));
        match a.as_str() {
            "--socket" => socket = Some(PathBuf::from(value("--socket")?)),
            "--db" => db = Some(PathBuf::from(value("--db")?)),
            "--ring-bytes" => {
                ring_bytes = Some(
                    value("--ring-bytes")?
                        .parse::<usize>()
                        .map_err(|e| format!("--ring-bytes: {e}"))?,
                )
            }
            "--nofile-limit" => {
                nofile_limit = value("--nofile-limit")?
                    .parse::<u64>()
                    .map_err(|e| format!("--nofile-limit: {e}"))?;
            }
            "--idle-exit" => {
                idle = Some(Duration::from_secs(
                    value("--idle-exit")?
                        .parse::<u64>()
                        .map_err(|e| format!("--idle-exit: {e}"))?,
                ))
            }
            "--detach" => detach = true,
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    let socket = socket.unwrap_or_else(default_socket_path);
    let mut config = JobServerConfig::new(&socket);
    config.db_path = Some(db.unwrap_or_else(|| socket.with_file_name("jobs.db")));
    if let Some(n) = ring_bytes {
        config.ring_bytes = n;
    }
    config.idle_exit = idle;
    Ok(Some(Args {
        config,
        nofile_limit,
        detach,
    }))
}

/// Raise `RLIMIT_NOFILE` safely via `rustix::process` (`#![forbid(unsafe_code)]`, `TRM-015`).
fn raise_nofile(target: u64) {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
        let cur = getrlimit(Resource::Nofile);
        let desired = match cur.maximum {
            Some(max) => target.min(max),
            None => target,
        };
        if let Some(soft) = cur.current
            && soft >= desired
        {
            return;
        }
        for cand in [desired, 16_384, 10_240, 4_096] {
            let capped = match cur.maximum {
                Some(max) => cand.min(max),
                None => cand,
            };
            if let Some(soft) = cur.current
                && capped <= soft
            {
                continue;
            }
            if setrlimit(
                Resource::Nofile,
                Rlimit {
                    current: Some(capped),
                    maximum: cur.maximum,
                },
            )
            .is_ok()
            {
                return;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = target;
}

fn detach() -> Result<u32, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate self: {e}"))?;
    let args: Vec<String> = std::env::args().skip(1).filter(|a| a != "--detach").collect();
    let mut cmd = Command::new(exe);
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
        .map_err(|e| format!("cannot start detached holder: {e}"))?;
    Ok(child.id())
}

fn main() -> ExitCode {
    let args = match parse(std::env::args().skip(1)) {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("zenterm-jobd: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    if args.detach {
        return match detach() {
            Ok(pid) => {
                println!("{pid}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("zenterm-jobd: {e}");
                ExitCode::FAILURE
            }
        };
    }
    raise_nofile(args.nofile_limit);
    let socket = args.config.socket_path.clone();
    let server = match JobServer::bind(args.config) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("zenterm-jobd: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!("zenterm-jobd listening on {}", socket.display());
    match server.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zenterm-jobd: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Result<Option<Args>, String> {
        parse(v.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_flags() {
        let a = args(&[
            "--socket",
            "/tmp/x/j.sock",
            "--ring-bytes",
            "1024",
            "--idle-exit",
            "5",
            "--detach",
        ])
        .unwrap()
        .unwrap();
        assert_eq!(a.config.socket_path, PathBuf::from("/tmp/x/j.sock"));
        assert_eq!(a.config.db_path, Some(PathBuf::from("/tmp/x/jobs.db")));
        assert_eq!(a.config.ring_bytes, 1024);
        assert_eq!(a.config.idle_exit, Some(Duration::from_secs(5)));
        assert!(a.detach);
    }

    #[test]
    fn rejects_bad_input_and_shows_help() {
        assert!(args(&["--bogus"]).is_err());
        assert!(args(&["--socket"]).is_err());
        assert!(args(&["--ring-bytes", "lots"]).is_err());
        assert!(args(&["--help"]).unwrap().is_none());
    }
}
