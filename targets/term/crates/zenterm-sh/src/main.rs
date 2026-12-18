//! `zenterm-sh` (installed as `zt`): the small static helper CLI that lets any
//! shell talk to zenterm.
//!
//! Locally it speaks `zenterm-rpc` over the daemon's `0600` Unix socket (peer
//! UID verified by the kernel). Where no socket is reachable — typically on a
//! remote host inside an SSH session — the push-only verbs `view`, `edit`,
//! `notify`, `badge` and `focus` are written to the terminal as
//! `ESC ] 16162 ; zt ; <json> BEL`. Verbs that read data back never use that
//! channel. No async runtime, no GUI toolkit: the binary must stay <= 6 MB as a
//! static musl build.
#![forbid(unsafe_code)]

mod cli;
mod cmd;
mod dag_cli;
mod error;
mod fsops;
mod inband;
mod output;
mod shellint;
mod transport;

use std::process::ExitCode;

use error::{CliError, Result};
use transport::Ctx;

/// What the global flags asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Global {
    json: bool,
    block: Option<String>,
    help: bool,
    version: bool,
}

/// Splits leading global flags from the subcommand and its arguments.
fn parse_global(args: &[String]) -> Result<(Global, Option<&str>, &[String])> {
    let mut g = Global::default();
    let mut i = 0;
    while let Some(a) = args.get(i) {
        match a.as_str() {
            "--json" => g.json = true,
            "-h" | "--help" => g.help = true,
            "-V" | "--version" => g.version = true,
            "-b" | "--block" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| CliError::Usage("--block needs a value".into()))?;
                g.block = Some(v.clone());
            }
            s if s.starts_with("--block=") => g.block = Some(s["--block=".len()..].to_owned()),
            s if s.starts_with('-') => {
                return Err(CliError::Usage(format!(
                    "unknown global flag {:?} (see `zt --help`)",
                    output::sanitize(s)
                )));
            }
            sub => return Ok((g, Some(sub), &args[i + 1..])),
        }
        i += 1;
    }
    Ok((g, None, &[]))
}

fn run(args: &[String]) -> Result<()> {
    let (g, sub, rest) = parse_global(args)?;
    let sub = match sub {
        None if g.version => "version",
        None if g.help => return output::out(&cmd::main_help()),
        None => {
            return Err(CliError::Usage(format!(
                "missing command\n\n{}",
                cmd::main_help()
            )));
        }
        Some(s) => s,
    };
    let command = cmd::find(sub).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown command {:?} (see `zt --help`)",
            output::sanitize(sub)
        ))
    })?;
    let m = cli::parse(&command.spec, command.name, rest)?;
    if m.help || g.help {
        return output::out(command.help);
    }
    let ctx = Ctx::from_env(g.json || m.json, g.block);
    (command.run)(&ctx, &m)
}

fn main() -> ExitCode {
    let args: Vec<String> = match std::env::args_os()
        .skip(1)
        .map(|a| a.into_string())
        .collect::<std::result::Result<_, _>>()
    {
        Ok(a) => a,
        Err(_) => {
            eprintln!("zt: arguments must be valid UTF-8");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if !matches!(e, CliError::Exit(_)) {
                eprintln!("zt: {e}");
            }
            ExitCode::from(e.exit_code())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn global_flags_then_subcommand() {
        let a = args(&["--json", "-b", "blk-1", "blocks", "--view", "term"]);
        let (g, sub, rest) = parse_global(&a).expect("parse");
        assert!(g.json);
        assert_eq!(g.block.as_deref(), Some("blk-1"));
        assert_eq!(sub, Some("blocks"));
        assert_eq!(rest, ["--view", "term"]);
        let a = args(&["--block=x", "-V"]);
        let (g, sub, _) = parse_global(&a).expect("parse");
        assert_eq!((g.block.as_deref(), g.version, sub), (Some("x"), true, None));
    }

    #[test]
    fn global_errors() {
        assert!(matches!(
            parse_global(&args(&["--nope"])),
            Err(CliError::Usage(_))
        ));
        assert!(matches!(parse_global(&args(&["-b"])), Err(CliError::Usage(_))));
        assert!(matches!(run(&args(&[])), Err(CliError::Usage(_))));
        assert!(matches!(run(&args(&["frobnicate"])), Err(CliError::Usage(_))));
    }

    #[test]
    fn help_paths_succeed() {
        assert!(run(&args(&["--help"])).is_ok());
        assert!(run(&args(&["notify", "--help"])).is_ok());
        assert!(run(&args(&["--help", "blocks"])).is_ok());
        assert!(run(&args(&["version"])).is_ok());
    }
}
