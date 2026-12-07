//! CLI coding-agent detection for the pane-header badge.

/// Launchers whose next argument is the real program (`node /x/opencode`, `npx codex`).
const LAUNCHERS: &[&str] = &[
    "node", "nodejs", "bun", "bunx", "deno", "npx", "pnpx", "pnpm", "yarn", "npm", "python", "python3",
    "env", "exec", "nice", "nohup", "time", "command",
];

/// Map a program basename (without script extension) to its badge.
fn badge_for(name: &str) -> Option<&'static str> {
    match name {
        "claude" | "claude-code" => Some("claude"),
        "codex" => Some("codex"),
        "omp" => Some("omp"),
        "zenpi" => Some("zenpi"),
        "opencode" => Some("opencode"),
        _ => None,
    }
}

/// Basename of a path or npm package spec, minus a script/binary extension and npm version
/// suffix (`@anthropic-ai/claude-code@1.2` → `claude-code`).
fn program_name(token: &str) -> String {
    let base = token.rsplit(['/', '\\']).next().unwrap_or(token);
    let base = match base.split_once('@') {
        Some((name, _)) if !name.is_empty() => name,
        _ => base,
    };
    let base = ["js", "mjs", "cjs", "ts", "exe", "cmd", "sh", "py"]
        .iter()
        .find_map(|ext| base.strip_suffix(ext).and_then(|b| b.strip_suffix('.')))
        .unwrap_or(base);
    base.to_ascii_lowercase()
}

/// For generic entry scripts (`…/claude-code/cli.js`), the badge of the enclosing package.
fn package_badge(token: &str, name: &str) -> Option<&'static str> {
    if !matches!(name, "cli" | "index" | "main" | "bin" | "run") {
        return None;
    }
    token
        .split(['/', '\\'])
        .rev()
        .skip(1)
        .take(3)
        .find_map(|seg| badge_for(&program_name(seg)))
}

/// Detect a CLI coding agent from a process name or command line:
/// `claude`, `codex`, `zenpi` or `opencode`.
///
/// The first word is checked; when it is a launcher (`node`, `npx`, `bun`, `env`, …) the
/// following non-flag, non-assignment words are checked too, so `vim claude.md` is not an agent.
pub fn detect_agent(cmdline_or_name: &str) -> Option<&'static str> {
    let mut words = cmdline_or_name.split_whitespace();
    let first = program_name(words.next()?);
    if let Some(badge) = badge_for(&first) {
        return Some(badge);
    }
    if !LAUNCHERS.contains(&first.as_str()) {
        return None;
    }
    for word in words.take(8) {
        if word.starts_with('-') || word.contains('=') {
            continue;
        }
        let name = program_name(word);
        if let Some(badge) = badge_for(&name).or_else(|| package_badge(word, &name)) {
            return Some(badge);
        }
        if !LAUNCHERS.contains(&name.as_str())
            && name != "exec"
            && name != "run"
            && name != "x"
            && name != "dlx"
        {
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_agents() {
        assert_eq!(detect_agent("claude"), Some("claude"));
        assert_eq!(detect_agent("/usr/local/bin/codex --full-auto"), Some("codex"));
        assert_eq!(detect_agent("node /x/opencode"), Some("opencode"));
        assert_eq!(detect_agent("zenpi"), Some("zenpi"));
        assert_eq!(
            detect_agent("node /opt/lib/node_modules/@anthropic-ai/claude-code/cli.js"),
            Some("claude")
        );
        assert_eq!(
            detect_agent("npx @anthropic-ai/claude-code@latest"),
            Some("claude")
        );
        assert_eq!(
            detect_agent("env FOO=1 node --no-warnings /x/codex.js"),
            Some("codex")
        );
        assert_eq!(detect_agent("pnpm dlx opencode"), Some("opencode"));
        assert_eq!(detect_agent("Claude"), Some("claude"));
        assert_eq!(detect_agent("omp"), Some("omp"));
        assert_eq!(detect_agent("bun /usr/local/lib/omp/cli.js"), Some("omp"));
    }

    #[test]
    fn ignores_non_agents() {
        assert_eq!(detect_agent("vim"), None);
        assert_eq!(detect_agent("vim claude.md"), None);
        assert_eq!(detect_agent("cat codex"), None);
        assert_eq!(detect_agent("node server.js codex"), None);
        assert_eq!(detect_agent(""), None);
        assert_eq!(detect_agent("claudette"), None);
    }
}
