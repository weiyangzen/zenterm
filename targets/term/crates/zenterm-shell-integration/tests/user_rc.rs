#![cfg(unix)]
//! The integration must load the user's own startup files first, leave their
//! state intact, and still report through OSC 16162 afterwards.

mod common;

use std::fs;

use common::{Session, bash_path, printable, zsh_path};
use zenterm_shell_integration::ShellKind;

const T: u64 = 15;

#[test]
fn zsh_sources_user_files_in_order_and_restores_zdotdir() {
    let Some(zsh) = zsh_path() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let h = home.path();
    let zd = h.join(".config/zsh");
    fs::create_dir_all(&zd).unwrap();
    // ~/.zshenv moves ZDOTDIR; every later file must come from there.
    fs::write(
        h.join(".zshenv"),
        "export ZDOTDIR=$HOME/.config/zsh\nprint -r -- ORDER:env\n",
    )
    .unwrap();
    fs::write(zd.join(".zprofile"), "print -r -- ORDER:profile\n").unwrap();
    fs::write(
        zd.join(".zshrc"),
        "typeset -A uassoc; uassoc[k]=v\nsetopt autocd\nPS1='U%# '\n\
         precmd_functions+=(user_precmd)\nuser_precmd() { print -r -- \"USERSTATUS=$?\" }\n\
         print -r -- ORDER:rc:$ZDOTDIR\n",
    )
    .unwrap();
    fs::write(zd.join(".zlogin"), "print -r -- ORDER:login\n").unwrap();

    let mut s = Session::spawn(
        ShellKind::Zsh,
        zsh,
        true,
        &tmp.path().join("rt"),
        h,
        tmp.path(),
        &[],
    );
    let mark = s.wait_for("\x1b]133;B\x07", T);
    s.type_bytes(b"(exit 3)\r");
    let mark = s.wait_for_from(mark, "\x1b]133;B\x07", T);
    s.type_bytes(
        b"print -r -- \"STATE:${ZDOTDIR-unset}:$uassoc[k]:$options[autocd]:${ZENTERM_USER_ZDOTDIR-gone}:${_zenterm_wrapper_dir-gone}\"\r",
    );
    s.wait_for_from(mark, "\x1b]16162;exit;{\"code\":0}", T);
    let out = s.text();
    let dump = printable(&s.out);
    let order: Vec<&str> = out
        .lines()
        .filter_map(|l| l.trim_start_matches(|c: char| c != 'O').strip_prefix("ORDER:"))
        .collect();
    let zds = zd.to_str().unwrap();
    assert_eq!(order, ["env", "profile", &format!("rc:{zds}"), "login"], "{dump}");
    assert!(out.contains(&format!("STATE:{zds}:v:on:gone:gone")), "{dump}");
    assert!(out.contains("USERSTATUS=3"), "user precmd sees $?: {dump}");
    assert!(out.contains("\x1b]16162;exit;{\"code\":3}"), "{dump}");
}

#[test]
fn zsh_without_user_zdotdir_unsets_it_again() {
    let Some(zsh) = zsh_path() else { return };
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".zshrc"), "print -r -- HOME_ZSHRC_LOADED\n").unwrap();
    let mut s = Session::spawn(
        ShellKind::Zsh,
        zsh,
        false,
        &tmp.path().join("rt"),
        home.path(),
        tmp.path(),
        &[],
    );
    let mark = s.wait_for("\x1b]133;B\x07", T);
    s.type_bytes(b"print -r -- \"ZD=${ZDOTDIR-unset}\"; zsh -c 'print -r -- \"CHILD=${ZDOTDIR-unset}\"'\r");
    s.wait_for_from(mark, "CHILD=", T);
    s.wait_for_from(mark, "\x1b]16162;exit;{\"code\":0}", T);
    let out = s.text();
    assert!(out.contains("HOME_ZSHRC_LOADED"), "{}", printable(&s.out));
    assert!(out.contains("ZD=unset"), "{}", printable(&s.out));
    assert!(out.contains("CHILD=unset"), "{}", printable(&s.out));
}

#[test]
fn bash_keeps_user_prompt_command_status_and_debug_trap() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::write(
        home.path().join(".bashrc"),
        "PS1='U$ '\nPROMPT_COMMAND='echo \"USERPC=$?\"'\ntrap 'USERTRAP=$((USERTRAP+1))' DEBUG\necho BASHRC_LOADED\n",
    )
    .unwrap();
    let mut s = Session::spawn(
        ShellKind::Bash,
        bash_path(),
        false,
        &tmp.path().join("rt"),
        home.path(),
        tmp.path(),
        &[],
    );
    let mut mark = s.wait_for("\x1b]133;B\x07", T);
    for line in [
        &b"(exit 7) | cat; (exit 5)\r"[..],
        b"PROMPT_COMMAND=\"$PROMPT_COMMAND; echo APPENDED\"\r",
        b"true\r",
        b"echo \"TRAPS=$((USERTRAP > 0))\"\r",
    ] {
        s.type_bytes(line);
        mark = s.wait_for_from(mark, "\x1b]133;B\x07", T);
    }
    let out = s.text();
    let dump = printable(&s.out);
    assert!(out.contains("BASHRC_LOADED"), "{dump}");
    assert!(out.contains("USERPC=5"), "user PROMPT_COMMAND sees $?: {dump}");
    assert!(out.contains("TRAPS=1"), "user DEBUG trap still runs: {dump}");
    let msgs = common::osc_payloads(&s.out, "16162");
    let running: Vec<&str> = msgs.iter().filter_map(|m| m.strip_prefix("running;")).collect();
    // Exactly one preexec per command line; nothing from PROMPT_COMMAND
    // (including the appended `echo APPENDED`).
    assert_eq!(running.len(), 4, "{running:?}\n{dump}");
    assert!(running[0].contains("(exit 7) | cat; (exit 5)"), "{running:?}");
    assert!(running[2].contains("\"true\""), "{running:?}");
    let exits: Vec<&str> = msgs.iter().filter_map(|m| m.strip_prefix("exit;")).collect();
    assert_eq!(
        exits,
        ["{\"code\":5}", "{\"code\":0}", "{\"code\":0}", "{\"code\":0}"],
        "{dump}"
    );
}

#[test]
fn bash_login_emulation_reads_profile_not_bashrc() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join(".bash_profile"), "echo PROFILE_LOADED\n").unwrap();
    fs::write(home.path().join(".bashrc"), "echo BASHRC_LOADED\n").unwrap();
    for (login, want, not) in [
        (true, "PROFILE_LOADED", "BASHRC_LOADED"),
        (false, "BASHRC_LOADED", "PROFILE_LOADED"),
    ] {
        let mut s = Session::spawn(
            ShellKind::Bash,
            bash_path(),
            login,
            &tmp.path().join("rt"),
            home.path(),
            tmp.path(),
            &[],
        );
        s.wait_for("\x1b]133;B\x07", T);
        let out = s.text();
        assert!(
            out.contains(want) && !out.contains(not),
            "login={login}: {}",
            printable(&s.out)
        );
        assert!(!out.contains("ZENTERM_BASH_LOGIN"));
    }
}
