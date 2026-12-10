#![cfg(unix)]
//! Real zsh and bash, launched with `prepare()` output through a PTY, must
//! emit OSC 7 + OSC 16162 ready/running/exit/meta + OSC 133 A/B/C/D.

mod common;

use std::fs;

use tempfile::TempDir;

use common::{Session, bash_path, canon, osc_payloads, printable, zsh_path};
use zenterm_shell_integration::{ShellKind, cd_command, wire};

const T: u64 = 15;

/// Drive one integrated shell through: first prompt, `cd` into a directory
/// whose name needs percent-encoding, `false`, and a command containing a raw
/// BEL typed via quoted-insert (Ctrl-V Ctrl-G). Returns the session.
fn exercise(kind: ShellKind, program: &str, login: bool) -> (Session, TempDir, TempDir) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let rt = tmp.path().join("rt");
    let target = canon(tmp.path()).join("with space").join("你好 %;'");
    fs::create_dir_all(&target).unwrap();
    let mut s = Session::spawn(kind, program, login, &rt, home.path(), tmp.path(), &[]);
    // Type only once the line editor is active (OSC 133;B), as a user would.
    let mark = s.wait_for("\x1b]133;B\x07", T);
    s.type_bytes(cd_command(kind, target.to_str().unwrap()).as_bytes());
    let enc = wire::percent_encode(target.to_str().unwrap());
    s.wait_for_from(mark, &format!("{enc}\x07"), T);
    let mark = s.wait_for_from(mark, "\x1b]133;B\x07", T);
    s.type_bytes(b"false\r");
    s.wait_for_from(mark, "\x1b]16162;exit;{\"code\":1}\x07", T);
    let mark = s.wait_for_from(mark, "\x1b]133;B\x07", T);
    // echo "a\"b" '<BEL>' with the BEL inserted literally by quoted-insert.
    s.type_bytes(b"echo \"q\\\"x\" '\x16\x07'\r");
    s.wait_for_from(mark, "\x1b]16162;exit;{\"code\":0}\x07", T);
    s.wait_for_from(mark, "\x1b]133;A\x07", T);
    (s, tmp, home)
}

fn assert_protocol(kind: ShellKind, s: &Session, target_root: &std::path::Path) {
    let out = &s.out;
    let dump = printable(out);
    let shell = kind.name();

    // meta, exactly once.
    let metas = osc_payloads(out, "16162")
        .into_iter()
        .filter(|p| p.starts_with("meta;"))
        .collect::<Vec<_>>();
    assert_eq!(metas.len(), 1, "{shell}: one meta expected\n{dump}");
    let meta: serde_json::Value = serde_json::from_str(&metas[0]["meta;".len()..]).unwrap();
    assert_eq!(meta["shell"], shell);
    assert_eq!(meta["hascurcwd"], true);

    // OSC 7: host + byte-exact percent-encoded cwd, first the start dir then
    // the target.
    let osc7 = osc_payloads(out, "7");
    assert!(!osc7.is_empty(), "{shell}: no OSC 7\n{dump}");
    let target = target_root.join("with space").join("你好 %;'");
    let want_path = wire::percent_encode(target.to_str().unwrap());
    assert!(
        want_path.contains("with%20space/%E4%BD%A0%E5%A5%BD%20%25%3B%27"),
        "{want_path}"
    );
    assert!(
        osc7.iter()
            .any(|p| p.starts_with("file://") && p.ends_with(&want_path)),
        "{shell}: OSC 7 for target missing: {osc7:?}"
    );
    for p in &osc7 {
        let rest = p.strip_prefix("file://").expect("file:// scheme");
        assert!(
            rest.bytes()
                .all(|b| wire::is_url_safe(b) || b == b'%' || b == b'/'),
            "{shell}: unencoded byte in {p:?}"
        );
    }

    // OSC 16162 state machine.
    let msgs = osc_payloads(out, "16162");
    assert!(msgs.iter().any(|m| m == "ready"), "{shell}: ready\n{dump}");
    let running: Vec<String> = msgs
        .iter()
        .filter_map(|m| m.strip_prefix("running;"))
        .map(|j| {
            let v: serde_json::Value =
                serde_json::from_str(j).unwrap_or_else(|e| panic!("{shell}: running payload {j:?}: {e}"));
            v["cmd"].as_str().expect("cmd string").to_owned()
        })
        .collect();
    assert!(running.iter().any(|c| c.starts_with("cd -- ")), "{running:?}");
    assert!(running.iter().any(|c| c == "false"), "{running:?}");
    assert!(
        running.iter().any(|c| c == "echo \"q\\\"x\" '\x07'"),
        "{shell}: BEL/quotes must round-trip through JSON: {running:?}"
    );
    let exits: Vec<i64> = msgs
        .iter()
        .filter_map(|m| m.strip_prefix("exit;"))
        .map(|j| {
            serde_json::from_str::<serde_json::Value>(j).unwrap()["code"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert_eq!(exits, [0, 1, 0], "{shell}: exit codes\n{dump}");

    // Ordering for the `false` command: running -> exit -> ready.
    let pos = |needle: &str, from: usize| common::find(&out[from..], needle.as_bytes()).map(|p| p + from);
    let r = pos("\x1b]16162;running;{\"cmd\":\"false\"}\x07", 0).expect("running false");
    let e = pos("\x1b]16162;exit;{\"code\":1}\x07", r).expect("exit after running");
    pos("\x1b]16162;ready\x07", e).expect("ready after exit");

    // OSC 133 marks.
    let marks = osc_payloads(out, "133");
    for m in ["A", "B", "C", "D;0", "D;1"] {
        assert!(
            marks.iter().any(|x| x == m),
            "{shell}: 133;{m} missing: {marks:?}"
        );
    }
}

#[test]
fn zsh_login_emits_osc7_16162_133() {
    let Some(zsh) = zsh_path() else { return };
    let (s, tmp, _home) = exercise(ShellKind::Zsh, zsh, true);
    assert_protocol(ShellKind::Zsh, &s, &canon(tmp.path()));
}

#[test]
fn zsh_non_login_emits_osc7_16162_133() {
    let Some(zsh) = zsh_path() else { return };
    let (s, tmp, _home) = exercise(ShellKind::Zsh, zsh, false);
    assert_protocol(ShellKind::Zsh, &s, &canon(tmp.path()));
}

#[test]
fn bash_login_emits_osc7_16162_133() {
    let (s, tmp, _home) = exercise(ShellKind::Bash, bash_path(), true);
    assert_protocol(ShellKind::Bash, &s, &canon(tmp.path()));
}

#[test]
fn bash_non_login_emits_osc7_16162_133() {
    let (s, tmp, _home) = exercise(ShellKind::Bash, bash_path(), false);
    assert_protocol(ShellKind::Bash, &s, &canon(tmp.path()));
}

#[test]
fn integration_is_disabled_inside_tmux_unless_forced() {
    let cases: Vec<(ShellKind, &str)> = zsh_path()
        .map(|z| (ShellKind::Zsh, z))
        .into_iter()
        .chain([(ShellKind::Bash, bash_path())])
        .collect();
    for (kind, prog) in cases {
        for (env, active) in [
            (vec![("TMUX", "/tmp/tmux-1/default,1,0")], false),
            (vec![("STY", "123.pts-0.host")], false),
            (vec![("TERM_PROGRAM", "tmux")], false),
            (vec![], true),
            (
                vec![
                    ("TMUX", "/tmp/tmux-1/default,1,0"),
                    ("ZENTERM_SHELL_INTEGRATION", "force"),
                ],
                true,
            ),
            (vec![("ZENTERM_SHELL_INTEGRATION", "0")], false),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let home = tempfile::tempdir().unwrap();
            let mut s = Session::spawn(
                kind,
                prog,
                false,
                &tmp.path().join("rt"),
                home.path(),
                tmp.path(),
                &env,
            );
            s.type_bytes(b"echo ZT_PROBE_$((6*7))\r");
            s.wait_for("ZT_PROBE_42", T);
            assert_eq!(
                s.text().contains("\x1b]16162;"),
                active,
                "{kind:?} {env:?}: {}",
                printable(&s.out)
            );
        }
    }
}

/// The master gate's usage: type `cd` + `false` blind, 600 ms after spawn
/// (before the line editor may be up), with a normal or a dumb terminal.
#[test]
fn blind_typeahead_like_the_gate() {
    let mut cases: Vec<(ShellKind, &str)> = vec![(ShellKind::Bash, bash_path())];
    if let Some(z) = zsh_path() {
        cases.push((ShellKind::Zsh, z));
    }
    for (kind, prog) in cases {
        for term in ["xterm-256color", "dumb"] {
            let tmp = tempfile::tempdir().unwrap();
            let home = tempfile::tempdir().unwrap();
            let target = canon(tmp.path()).join("with space");
            fs::create_dir_all(&target).unwrap();
            let mut s = Session::spawn(
                kind,
                prog,
                true,
                &tmp.path().join("rt"),
                home.path(),
                tmp.path(),
                &[("TERM", term)],
            );
            std::thread::sleep(std::time::Duration::from_millis(600));
            s.type_bytes(cd_command(kind, target.to_str().unwrap()).as_bytes());
            s.type_bytes(b"false\r");
            s.wait_for("\x1b]16162;exit;{\"code\":1", T);
            let out = s.text();
            let ctx = format!("{kind:?} TERM={term}: {}", printable(&s.out));
            assert!(out.contains("\x1b]7;file://"), "{ctx}");
            assert!(out.contains("with%20space"), "{ctx}");
            assert!(out.contains("\x1b]16162;ready"), "{ctx}");
            assert!(out.contains("\x1b]133;A"), "{ctx}");
        }
    }
}
