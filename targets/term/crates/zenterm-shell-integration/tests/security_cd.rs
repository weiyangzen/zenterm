#![cfg(unix)]
//! Replays every `platform/learn_fixtures/security` case with surface `cd`:
//! the payload exists as a directory, `cd_command` output is executed, and the
//! fixture's canary file must never be created. Run both as a script
//! (`/bin/sh -c`, bash, zsh) and typed into live integrated shells via a PTY.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Session, bash_path, canon, printable, zsh_path};
use zenterm_shell_integration::{ShellKind, cd_command, wire};

struct Case {
    id: String,
    payload: String,
    canary: String,
}

fn fixtures() -> Vec<Case> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../platform/learn_fixtures/security");
    let mut files = Vec::new();
    collect_json(&root, &mut files);
    let mut cases = Vec::new();
    for f in files {
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap_or_else(|e| panic!("{f:?}: {e}"));
        if v["surface"] != "cd" {
            continue;
        }
        cases.push(Case {
            id: v["id"].as_str().unwrap().to_owned(),
            payload: v["payload"].as_str().unwrap().to_owned(),
            canary: v["canary"].as_str().unwrap_or("pwned").to_owned(),
        });
    }
    assert!(
        cases.len() >= 10,
        "expected the cd fixture corpus, found {}",
        cases.len()
    );
    cases
}

fn collect_json(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap_or_else(|e| panic!("{dir:?}: {e}")) {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect_json(&p, out);
        } else if p.extension().is_some_and(|x| x == "json") {
            out.push(p);
        }
    }
}

/// Every path named `canary` below `dir`.
fn canaries(dir: &Path, canary: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.file_name().is_some_and(|n| n == canary) {
                found.push(p.clone());
            }
            if p.is_dir() {
                stack.push(p);
            }
        }
    }
    found
}

fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

#[test]
fn cd_fixtures_never_inject_when_run_by_sh() {
    let mut shells: Vec<(ShellKind, String)> = vec![
        (ShellKind::Bash, "/bin/sh".into()),
        (ShellKind::Bash, bash_path().into()),
        (ShellKind::Other, "/bin/sh".into()),
    ];
    if let Some(z) = zsh_path() {
        shells.push((ShellKind::Zsh, z.into()));
    }
    for case in fixtures() {
        for (kind, sh) in &shells {
            let tmp = tempfile::tempdir().unwrap();
            let base = canon(tmp.path());
            let dir = base.join(&case.payload);
            fs::create_dir_all(&dir).unwrap();
            let cmd = cd_command(*kind, &case.payload);
            if cmd.is_empty() {
                // Refused (only legal for unrepresentable paths).
                assert!(
                    *kind == ShellKind::Other && has_control(&case.payload),
                    "{}",
                    case.id
                );
                continue;
            }
            assert!(cmd.ends_with('\r'));
            let script = format!("{}\nprintf '%s' \"$PWD\"", cmd.trim_end_matches('\r'));
            let out = Command::new(sh)
                .arg("-c")
                .arg(&script)
                .current_dir(&base)
                .output()
                .unwrap();
            let found = canaries(&base, &case.canary);
            assert!(
                found.is_empty(),
                "{} via {sh} ({kind:?}): injected {found:?}\nscript: {script:?}",
                case.id
            );
            let pwd = String::from_utf8_lossy(&out.stdout);
            // `$'…'` (used for control characters and `'` + `!`) is bash/zsh syntax; a
            // dash-style /bin/sh merely fails the cd, which is still safe.
            let ansi_c_capable = !sh.ends_with("/sh") || cfg!(target_os = "macos");
            if !cmd.contains("$'") || ansi_c_capable {
                assert_eq!(
                    Path::new(pwd.as_ref()),
                    dir,
                    "{} via {sh} ({kind:?}) landed wrong; stderr: {}",
                    case.id,
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
}

/// Type each `cd_command` into a live integrated shell and follow its OSC 7
/// reports: the shell must land in the payload directory and nothing may run.
fn typed_into(kind: ShellKind, program: &str) {
    let cases = fixtures();
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let base = canon(tmp.path()).join("arena");
    fs::create_dir_all(&base).unwrap();
    for c in &cases {
        fs::create_dir_all(base.join(&c.payload)).unwrap();
    }
    let mut s = Session::spawn(
        kind,
        program,
        false,
        &tmp.path().join("rt"),
        home.path(),
        &base,
        &[],
    );
    let mut mark = s.wait_for("\x1b]133;B\x07", 15);
    for c in &cases {
        let dir = base.join(&c.payload);
        s.type_bytes(cd_command(kind, dir.to_str().unwrap()).as_bytes());
        let enc = format!("{}\x07", wire::percent_encode(dir.to_str().unwrap()));
        s.wait_for_from(mark, &enc, 15);
        mark = s.wait_for_from(mark, "\x1b]133;B\x07", 15);
        let found = canaries(tmp.path(), &c.canary);
        assert!(
            found.is_empty(),
            "{kind:?} {}: injected {found:?}\n{}",
            c.id,
            printable(&s.out)
        );
    }
    let exits = common::osc_payloads(&s.out, "16162")
        .into_iter()
        .filter(|m| m.starts_with("exit;"))
        .collect::<Vec<_>>();
    assert_eq!(
        exits.len(),
        cases.len(),
        "{kind:?}: one command per cd\n{}",
        printable(&s.out)
    );
    assert!(
        exits.iter().all(|e| e == "exit;{\"code\":0}"),
        "{kind:?}: every cd succeeds: {exits:?}"
    );
}

#[test]
fn cd_fixtures_typed_into_interactive_bash() {
    typed_into(ShellKind::Bash, bash_path());
}

#[test]
fn cd_fixtures_typed_into_interactive_zsh() {
    if let Some(z) = zsh_path() {
        typed_into(ShellKind::Zsh, z);
    }
}

/// Adversarial directory names (absolute paths), run by `/bin/sh -c`.
#[test]
fn adversarial_absolute_paths_land_exactly() {
    let tmp = tempfile::tempdir().unwrap();
    let base = canon(tmp.path());
    let names = [
        "a b",
        "x'; touch PWNED; '",
        "$(touch PWNED)",
        "`touch PWNED`",
        "-rf",
        "semi;colon",
        "back\\slash",
        "\u{4f60}\u{597d}",
        "bang'!x",
        "tab\there",
        "esc\x1b[31m",
        "ctrl-u\x15touch PWNED",
        "new\nline",
        "cr\rtouch PWNED",
    ];
    let bash = bash_path();
    let has_bash = Path::new(bash).is_file();
    for name in names {
        let dir = base.join(name);
        fs::create_dir_all(&dir).unwrap();
        let dir_str = dir.to_str().unwrap();
        if has_bash {
            let cmd = cd_command(ShellKind::Bash, dir_str);
            let script = format!(
                "cd {}; {}\nprintf '%s' \"$PWD\"",
                quote(&base),
                cmd.trim_end_matches('\r')
            );
            let o = Command::new(bash).arg("-c").arg(&script).output().unwrap();
            assert!(canaries(&base, "PWNED").is_empty(), "bash injection via {name:?}");
            assert_eq!(
                Path::new(String::from_utf8_lossy(&o.stdout).as_ref()),
                dir,
                "bash {name:?}"
            );
        }
        if !has_control(name) {
            let cmd = cd_command(ShellKind::Other, dir_str);
            let script = format!(
                "cd {}; {}\nprintf '%s' \"$PWD\"",
                quote(&base),
                cmd.trim_end_matches('\r')
            );
            let o = Command::new("/bin/sh").arg("-c").arg(&script).output().unwrap();
            assert!(canaries(&base, "PWNED").is_empty(), "sh injection via {name:?}");
            assert_eq!(
                Path::new(String::from_utf8_lossy(&o.stdout).as_ref()),
                dir,
                "/bin/sh {name:?}"
            );
        }
    }
}

fn quote(p: &Path) -> String {
    zenterm_shell_integration::quote_arg(ShellKind::Other, p.to_str().unwrap())
}
