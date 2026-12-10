//! `zt file`: file operations on this host (local paths or `zt://local/...`).
//!
//! Remote URIs (`zt://<conn>/...`) are served by the zenterm app over its own
//! connection (SFTP or `zt connserver`); this binary only touches the host it
//! runs on, so it refuses them with a clear message.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Command;
use crate::cli::{Flag, Matches, Spec};
use crate::error::{CliError, Result};
use crate::fsops::{self, Entry};
use crate::output::{self, sanitize};
use crate::transport::Ctx;

pub const FILE: Command = Command {
    name: "file",
    summary: "file operations: ls, cat, info, write, append, rm, cp, mv",
    help: "Usage: zt file <action> [args]\n\n\
           Actions:\n  \
           ls [-l] [<path>]     list a directory (default: .)\n  \
           cat <path>           print a file\n  \
           info <path>          show type, size, mode and mtime\n  \
           write <path>         replace a file atomically with stdin\n  \
           append <path>        append stdin to a file\n  \
           rm [-r] <path>       remove a file (or a tree with -r)\n  \
           cp <src> <dst>       copy a file\n  \
           mv <src> <dst>       rename a file or directory\n\n\
           Paths may be plain paths or zt://local/<path> (zt:///<path>). Remote\n\
           connections are browsed from the zenterm files block.\n",
    spec: Spec::new(&[
        Flag::switch("long", Some('l')),
        Flag::switch("recursive", Some('r')),
    ]),
    run: file,
    hidden: false,
};

fn has_windows_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b.len() == 2 || matches!(b[2], b'/' | b'\\'))
}

/// Resolves a plain path or a `zt://` URI on this host.
fn resolve(arg: &str) -> Result<PathBuf> {
    let Some(rest) = arg.strip_prefix("zt://") else {
        return Ok(PathBuf::from(arg));
    };
    let (conn, path) = match rest.split_once('/') {
        Some((c, p)) if has_windows_drive(p) => (c, p.to_owned()),
        Some((c, p)) => (c, format!("/{p}")),
        None => (rest, "/".to_owned()),
    };
    match conn {
        "" | "local" => Ok(PathBuf::from(path)),
        other => Err(CliError::Invalid(format!(
            "zt file only reaches this host; open zt://{}/ from the zenterm files block",
            sanitize(other)
        ))),
    }
}

fn arg<'a>(m: &'a Matches, i: usize, action: &str) -> Result<&'a str> {
    m.pos(i)
        .ok_or_else(|| CliError::Usage(format!("file {action}: missing argument (see `zt file --help`)")))
}

fn io_err(what: &str, p: &Path) -> impl FnOnce(io::Error) -> CliError {
    let ctx = format!("{what} {}", sanitize(&p.to_string_lossy()));
    move |e| CliError::io(ctx, e)
}

fn file(ctx: &Ctx, m: &Matches) -> Result<()> {
    let action = arg(m, 0, "")?;
    let arity = if matches!(action, "cp" | "mv") { 3 } else { 2 };
    m.max_positionals(arity, "file")?;
    match action {
        "ls" => ls(ctx, &resolve(m.pos(1).unwrap_or("."))?, m.flag("long")),
        "cat" => cat(&resolve(arg(m, 1, action)?)?),
        "info" => info(ctx, &resolve(arg(m, 1, action)?)?),
        "write" => {
            let p = resolve(arg(m, 1, action)?)?;
            fsops::atomic_write(&p, &mut io::stdin().lock()).map_err(io_err("write", &p))?;
            Ok(())
        }
        "append" => {
            let p = resolve(arg(m, 1, action)?)?;
            fsops::append(&p, &mut io::stdin().lock()).map_err(io_err("append", &p))?;
            Ok(())
        }
        "rm" => {
            let p = resolve(arg(m, 1, action)?)?;
            fsops::remove(&p, m.flag("recursive")).map_err(io_err("rm", &p))
        }
        "cp" => {
            let (src, dst) = (resolve(arg(m, 1, action)?)?, resolve(arg(m, 2, action)?)?);
            let dst = into_dir(&src, dst);
            std::fs::copy(&src, &dst).map_err(io_err("cp", &src))?;
            Ok(())
        }
        "mv" => {
            let (src, dst) = (resolve(arg(m, 1, action)?)?, resolve(arg(m, 2, action)?)?);
            let dst = into_dir(&src, dst);
            std::fs::rename(&src, &dst).map_err(io_err("mv", &src))
        }
        other => Err(CliError::Usage(format!(
            "file: unknown action {:?}",
            sanitize(other)
        ))),
    }
}

/// `cp a dir/` semantics: a directory destination receives the source name.
fn into_dir(src: &Path, dst: PathBuf) -> PathBuf {
    match src.file_name() {
        Some(name) if dst.is_dir() => dst.join(name),
        _ => dst,
    }
}

fn ls(ctx: &Ctx, dir: &Path, long: bool) -> Result<()> {
    let entries = if dir.is_dir() {
        fsops::list(dir).map_err(io_err("ls", dir))?
    } else {
        vec![Entry::stat(dir).map_err(io_err("ls", dir))?]
    };
    if ctx.json {
        return output::json(&Value::Array(entries.iter().map(Entry::to_json).collect()));
    }
    let text: String = entries
        .iter()
        .map(|e| {
            let slash = if e.kind == "dir" { "/" } else { "" };
            if long {
                format!("{:>4o} {:>12} {}{}\n", e.mode, e.size, sanitize(&e.name), slash)
            } else {
                format!("{}{}\n", sanitize(&e.name), slash)
            }
        })
        .collect();
    output::out(&text)
}

fn cat(p: &Path) -> Result<()> {
    let mut f = std::fs::File::open(p).map_err(io_err("cat", p))?;
    let mut out = io::stdout().lock();
    io::copy(&mut f, &mut out)
        .and_then(|_| out.flush())
        .map_err(io_err("cat", p))
}

fn info(ctx: &Ctx, p: &Path) -> Result<()> {
    let e = Entry::stat(p).map_err(io_err("info", p))?;
    if ctx.json {
        return output::json(&e.to_json());
    }
    output::out(&format!(
        "path  {}\nkind  {}\nsize  {}\nmode  {:o}\nmtime {}\n",
        sanitize(&e.path),
        e.kind,
        e.size,
        e.mode,
        e.mtime
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse;

    fn ctx() -> Ctx {
        Ctx {
            json: true,
            block: None,
            socket: "/nonexistent".into(),
            push_skips_socket: false,
        }
    }

    fn run(a: &[&str]) -> Result<()> {
        let a: Vec<String> = a.iter().map(|s| (*s).to_owned()).collect();
        file(&ctx(), &parse(&FILE.spec, "file", &a)?)
    }

    #[test]
    fn uri_resolution() {
        assert_eq!(
            resolve("zt://local/etc/hosts").expect("local"),
            PathBuf::from("/etc/hosts")
        );
        assert_eq!(resolve("zt:///tmp").expect("empty conn"), PathBuf::from("/tmp"));
        assert_eq!(
            resolve("zt://local/C:/Users/dev").expect("win slash"),
            PathBuf::from("C:/Users/dev")
        );
        assert_eq!(
            resolve(r"zt://local/D:\work").expect("win backslash"),
            PathBuf::from(r"D:\work")
        );
        assert_eq!(resolve("rel/p").expect("plain"), PathBuf::from("rel/p"));
        assert!(resolve("zt://prod-box/etc").is_err());
    }

    #[test]
    fn local_actions() {
        let d = tempfile::tempdir().expect("tmp");
        let a = d.path().join("a.txt");
        std::fs::write(&a, b"x").expect("w");
        let sub = d.path().join("sub");
        std::fs::create_dir(&sub).expect("mkdir");
        let s = |p: &Path| p.to_str().expect("utf8").to_owned();
        run(&["ls", &s(d.path())]).expect("ls");
        run(&["info", &s(&a)]).expect("info");
        run(&["cp", &s(&a), &s(&sub)]).expect("cp into dir");
        assert!(sub.join("a.txt").exists());
        run(&["mv", &s(&a), &s(&d.path().join("b.txt"))]).expect("mv");
        assert!(!a.exists());
        assert!(run(&["rm", &s(&sub)]).is_err());
        run(&["rm", "-r", &s(&sub)]).expect("rm -r");
        assert!(!sub.exists());
        assert!(matches!(run(&["frob"]), Err(CliError::Usage(_))));
        assert!(matches!(run(&[]), Err(CliError::Usage(_))));
        assert!(matches!(run(&["cat", "a", "b"]), Err(CliError::Usage(_))));
        assert!(run(&["cat", &s(&d.path().join("missing"))]).is_err());
    }
}
