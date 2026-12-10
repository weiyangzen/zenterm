#![cfg(unix)]
//! Exported-env report (`OSC 16162;E;<token>;<base64 json>`): real zsh and bash under a
//! PTY report the variables that differ from the spawn environment, only when the delta
//! changed, never sending never-captured or secret-like names, and keep the token out of
//! the environment.

mod common;

use base64::Engine as _;
use common::{Session, bash_path, osc_payloads, printable, zsh_path};
use zenterm_shell_integration::ShellKind;

const T: u64 = 15;
const TOKEN: &str = "tok0123456789abcdef";

fn reports(s: &Session) -> Vec<serde_json::Value> {
    osc_payloads(&s.out, "16162")
        .into_iter()
        .filter_map(|p| p.strip_prefix("E;").map(str::to_owned))
        .map(|p| {
            let (token, b64) = p.split_once(';').expect("token;data");
            assert_eq!(token, TOKEN, "report carries the spawn token");
            let raw = base64::engine::general_purpose::STANDARD
                .decode(b64)
                .expect("base64");
            serde_json::from_slice(&raw).expect("json")
        })
        .collect()
}

fn exercise(kind: ShellKind, program: &str) {
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let rt = tmp.path().join("rt");
    let env = [
        ("ZENTERM_REPORT_TOKEN", TOKEN),
        ("ZT_PRE", "1"),
        ("ZT_GONE", "x"),
        ("SPAWN_API_KEY", "inherited-not-a-delta"),
    ];
    let mut s = Session::spawn(kind, program, false, &rt, home.path(), tmp.path(), &env);
    let shell = kind.name();
    let mark = s.wait_for("\x1b]133;B\x07", T);
    s.type_bytes(
        b"export ZT_NEW='a \"q\" \\b'; export GITHUB_TOKEN=s3cret DYLD_X=1 TERM_X=2; unset ZT_GONE; export ZT_PRE=2\r",
    );
    let mark = s.wait_for_from(mark, "\x1b]133;B\x07", T);
    let after_change = reports(&s);
    let last = after_change
        .last()
        .unwrap_or_else(|| panic!("{shell}: no E report\n{}", printable(&s.out)));
    assert_eq!(last["set"]["ZT_NEW"], "a \"q\" \\b", "{shell}: {last}");
    assert_eq!(last["set"]["ZT_PRE"], "2", "{shell}: {last}");
    assert_eq!(last["unset"], serde_json::json!(["ZT_GONE"]), "{shell}: {last}");
    assert_eq!(
        last["skipped"], 1,
        "{shell}: GITHUB_TOKEN skipped and counted: {last}"
    );
    let text = last.to_string();
    for never in [
        "s3cret",
        "GITHUB_TOKEN",
        "DYLD_X",
        "TERM_X",
        "PWD",
        "SHLVL",
        "ZENTERM_",
        "SPAWN_API_KEY",
    ] {
        assert!(
            !text.contains(never),
            "{shell}: {never} must not be reported: {text}"
        );
    }
    // No change, no report; the token is not in the environment.
    s.type_bytes(b"printenv ZENTERM_REPORT_TOKEN; echo tok-rc=$?\r");
    s.wait_for_from(mark, "tok-rc=1", T);
    s.wait_for_from(mark, "\x1b]133;B\x07", T);
    assert_eq!(
        reports(&s).len(),
        after_change.len(),
        "{shell}: unchanged delta must not be re-reported"
    );
}

#[test]
fn zsh_reports_env_delta() {
    let Some(zsh) = zsh_path() else { return };
    exercise(ShellKind::Zsh, zsh);
}

#[test]
fn bash_reports_env_delta() {
    exercise(ShellKind::Bash, bash_path());
}

#[test]
fn system_bash_reports_env_delta() {
    // macOS ships bash 3.2 (no associative arrays, no `${v^^}`): the report must work there.
    if std::path::Path::new("/bin/bash").exists() {
        exercise(ShellKind::Bash, "/bin/bash");
    }
}

#[test]
fn no_token_no_report() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let mut s = Session::spawn(
        ShellKind::Bash,
        bash_path(),
        false,
        &tmp.path().join("rt"),
        home.path(),
        tmp.path(),
        &[],
    );
    let mark = s.wait_for("\x1b]133;B\x07", T);
    s.type_bytes(b"export ZT_NEW=1\r");
    s.wait_for_from(mark, "\x1b]133;B\x07", T);
    assert!(
        !osc_payloads(&s.out, "16162").iter().any(|p| p.starts_with("E;")),
        "no token, no env report"
    );
}
