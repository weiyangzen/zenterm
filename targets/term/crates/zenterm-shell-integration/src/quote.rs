//! Injection-proof quoting for text that zenterm types into a live shell.
//!
//! The output of [`quote_arg`] is always exactly one shell word whose value is
//! the input string, and it never contains a raw control character, so a line
//! editor (zle, readline, fish's reader, PSReadLine) cannot interpret part of
//! it as a key binding (Enter, Ctrl-U, Tab, …).
//!
//! * POSIX shells (zsh, bash, other `sh`): `'…'` with `'` written as `'\''`.
//!   zsh/bash switch to ANSI-C `$'…'` (`\xHH`, `\n`, …) when the string holds a
//!   control character, or a `'` together with a `!` (bash history expansion
//!   would otherwise see the `!` outside quotes).
//! * fish: `'…'` with `\\` and `\'`; control characters are spliced in as
//!   unquoted escapes (`'a'\n'b'`).
//! * pwsh: `'…'` with every single-quote form (`'` and U+2018–U+201B) doubled;
//!   control characters are spliced in as `[char]0xHH` inside `(… + …)`.
//!
//! [`cd_command`] refuses (returns an empty string) what no shell can `cd`
//! into safely: an empty path or one containing NUL, and, for
//! [`ShellKind::Other`], any control character (plain `sh` has no escape
//! syntax for them that is safe to type).

use std::fmt::Write as _;

use crate::ShellKind;

/// Quote `s` as a single argument for `shell`.
///
/// For [`ShellKind::Other`] the result is plain POSIX single-quoting; a
/// control character inside it is preserved verbatim (correct for scripts,
/// but not meant to be typed into an interactive line editor — [`cd_command`]
/// refuses such paths for `Other`).
pub fn quote_arg(shell: ShellKind, s: &str) -> String {
    match shell {
        ShellKind::Zsh | ShellKind::Bash => {
            if needs_ansi_c(s) {
                ansi_c_quote(s)
            } else {
                posix_quote(s)
            }
        }
        ShellKind::Other => posix_quote(s),
        ShellKind::Fish => fish_quote(s),
        ShellKind::Pwsh => pwsh_quote(s),
        ShellKind::Cmd => cmd_quote(s),
    }
}

/// The text to type into `shell` to change its directory to `path`, ending in
/// `\r` (Enter). The path is always passed as one quoted word after `--`
/// (`-LiteralPath` for pwsh, `/d` for cmd), so it can neither inject commands nor be taken
/// for an option. Returns an empty string (type nothing) when the path cannot
/// be expressed safely; see the module docs.
pub fn cd_command(shell: ShellKind, path: &str) -> String {
    if path.is_empty() || path.contains('\0') {
        return String::new();
    }
    match shell {
        ShellKind::Other if path.chars().any(char::is_control) => String::new(),
        ShellKind::Cmd
            if path
                .chars()
                .any(|c| c.is_control() || matches!(c, '"' | '%' | '!' | '^' | '&' | '|' | '<' | '>')) =>
        {
            String::new()
        }
        ShellKind::Zsh | ShellKind::Bash | ShellKind::Other | ShellKind::Fish => {
            format!("cd -- {}\r", quote_arg(shell, path))
        }
        ShellKind::Pwsh => format!("Set-Location -LiteralPath {}\r", quote_arg(shell, path)),
        ShellKind::Cmd => format!("cd /d \"{}\"\r", path),
    }
}

/// cmd.exe double-quoting with internal `"` doubled. Control characters and
/// expansion metacharacters (`%`, `!`) have no uniform escape inside cmd lines,
/// so [`cd_command`] refuses paths containing them.
fn cmd_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
    out
}

fn needs_ansi_c(s: &str) -> bool {
    s.chars().any(char::is_control) || (s.contains('\'') && s.contains('!'))
}

/// `'…'`, with each `'` as `'\''`.
fn posix_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// zsh/bash ANSI-C quoting: `$'…'` containing only printable characters.
/// `'` and `!` are hex-escaped so neither the quote parser nor bash history
/// expansion can see them.
fn ansi_c_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 3);
    out.push_str("$'");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\x27"),
            '!' => out.push_str("\\x21"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => push_hex_bytes(&mut out, c, "\\x"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// fish: single quotes (escapes `\\` and `\'` only), with control characters
/// spliced in as unquoted escapes, e.g. `'a'\n'b'`.
fn fish_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    let mut open = false;
    for c in s.chars() {
        if c.is_control() {
            if open {
                out.push('\'');
                open = false;
            }
            match c {
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                c => {
                    let _ = write!(out, "\\u{:04X}", u32::from(c));
                }
            }
            continue;
        }
        if !open {
            out.push('\'');
            open = true;
        }
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            c => out.push(c),
        }
    }
    if open {
        out.push('\'');
    }
    if out.is_empty() {
        out.push_str("''");
    }
    out
}

/// PowerShell single-quote characters: `'` and the typographic forms it also
/// accepts as string delimiters.
fn is_pwsh_quote(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}')
}

/// pwsh: `'…'` with quote characters doubled; with control characters the
/// result becomes an expression `('a'+[char]0x0A+'b')`.
fn pwsh_quote(s: &str) -> String {
    let literal = |seg: &str| {
        let mut out = String::with_capacity(seg.len() + 2);
        out.push('\'');
        for c in seg.chars() {
            if is_pwsh_quote(c) {
                out.push(c);
            }
            out.push(c);
        }
        out.push('\'');
        out
    };
    if !s.chars().any(char::is_control) {
        return literal(s);
    }
    let mut parts: Vec<String> = Vec::new();
    let mut seg = String::new();
    for c in s.chars() {
        if c.is_control() {
            if !seg.is_empty() {
                parts.push(literal(&seg));
                seg.clear();
            }
            parts.push(format!("[char]0x{:02X}", u32::from(c)));
        } else {
            seg.push(c);
        }
    }
    if !seg.is_empty() {
        parts.push(literal(&seg));
    }
    // Leading '' forces string concatenation even if the first part is a char.
    format!("(''+{})", parts.join("+"))
}

fn push_hex_bytes(out: &mut String, c: char, prefix: &str) {
    let mut buf = [0u8; 4];
    for b in c.encode_utf8(&mut buf).bytes() {
        let _ = write!(out, "{prefix}{b:02X}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_plain_quoting() {
        assert_eq!(quote_arg(ShellKind::Bash, "a b"), "'a b'");
        assert_eq!(quote_arg(ShellKind::Zsh, ""), "''");
        assert_eq!(quote_arg(ShellKind::Bash, "x'y"), "'x'\\''y'");
        assert_eq!(quote_arg(ShellKind::Other, "$(id)`id`"), "'$(id)`id`'");
        assert_eq!(quote_arg(ShellKind::Zsh, "a!b"), "'a!b'");
        assert_eq!(quote_arg(ShellKind::Bash, "你好"), "'你好'");
    }

    #[test]
    fn posix_ansi_c_for_controls_and_bang_quote() {
        assert_eq!(quote_arg(ShellKind::Bash, "a\nb"), "$'a\\nb'");
        assert_eq!(quote_arg(ShellKind::Zsh, "a\rb\tc"), "$'a\\rb\\tc'");
        assert_eq!(quote_arg(ShellKind::Bash, "\x1b[0m\x15"), "$'\\x1B[0m\\x15'");
        assert_eq!(quote_arg(ShellKind::Bash, "x'!y"), "$'x\\x27\\x21y'");
        assert_eq!(quote_arg(ShellKind::Bash, "\\\n"), "$'\\\\\\n'");
        assert_eq!(quote_arg(ShellKind::Zsh, "\u{9c}"), "$'\\xC2\\x9C'");
        // Other has no ANSI-C quoting: control characters stay inside '…'.
        assert_eq!(quote_arg(ShellKind::Other, "a\nb"), "'a\nb'");
    }

    #[test]
    fn quoted_text_never_contains_raw_controls() {
        let nasty = "a\x03b\x04c\x15d\x16e\x1bf\x7fg\u{85}h\r\n\t'!\\";
        for k in [ShellKind::Zsh, ShellKind::Bash, ShellKind::Fish, ShellKind::Pwsh] {
            let q = quote_arg(k, nasty);
            assert!(!q.chars().any(char::is_control), "{k:?}: {q:?}");
            let cd = cd_command(k, nasty);
            assert!(cd.ends_with('\r'));
            assert!(!cd[..cd.len() - 1].chars().any(char::is_control), "{k:?}: {cd:?}");
        }
    }

    #[test]
    fn fish_quoting() {
        assert_eq!(quote_arg(ShellKind::Fish, ""), "''");
        assert_eq!(quote_arg(ShellKind::Fish, "a'b"), "'a\\'b'");
        assert_eq!(quote_arg(ShellKind::Fish, "a\\b$c"), "'a\\\\b$c'");
        assert_eq!(quote_arg(ShellKind::Fish, "a\nb"), "'a'\\n'b'");
        assert_eq!(quote_arg(ShellKind::Fish, "\x1b"), "\\u001B");
    }

    #[test]
    fn pwsh_quoting() {
        assert_eq!(quote_arg(ShellKind::Pwsh, "a'b"), "'a''b'");
        assert_eq!(quote_arg(ShellKind::Pwsh, "a\u{2019}b"), "'a\u{2019}\u{2019}b'");
        assert_eq!(quote_arg(ShellKind::Pwsh, "$env:x"), "'$env:x'");
        assert_eq!(quote_arg(ShellKind::Pwsh, "a\nb"), "(''+'a'+[char]0x0A+'b')");
    }

    #[test]
    fn cd_commands() {
        assert_eq!(cd_command(ShellKind::Bash, "/tmp/a b"), "cd -- '/tmp/a b'\r");
        assert_eq!(cd_command(ShellKind::Zsh, "-rf"), "cd -- '-rf'\r");
        assert_eq!(cd_command(ShellKind::Fish, "/x"), "cd -- '/x'\r");
        assert_eq!(
            cd_command(ShellKind::Pwsh, "/x"),
            "Set-Location -LiteralPath '/x'\r"
        );
        assert_eq!(cd_command(ShellKind::Other, "/a'b"), "cd -- '/a'\\''b'\r");
    }

    #[test]
    fn cd_refuses_unrepresentable_paths() {
        for k in [
            ShellKind::Zsh,
            ShellKind::Bash,
            ShellKind::Fish,
            ShellKind::Pwsh,
            ShellKind::Other,
        ] {
            assert_eq!(cd_command(k, ""), "");
            assert_eq!(cd_command(k, "/a\0b"), "");
        }
        assert_eq!(cd_command(ShellKind::Other, "/a\nb"), "");
        assert_eq!(cd_command(ShellKind::Bash, "/a\nb"), "cd -- $'/a\\nb'\r");
    }
}
