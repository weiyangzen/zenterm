# pkg/util/pamparse/pamparse.go
- source_path: `pkg/util/pamparse/pamparse.go`
- source_hash: `87b04a8930c07c57b97bace173d3457c09f845a7aeca4f3984486bad67c6258c`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Parsers for PAM-style environment files so a locally spawned shell can approximate a login environment: `/etc/environment` format
(`KEY=VALUE`, optional `export`) and `pam_env.conf` / `~/.pam_environment` format (`KEY DEFAULT=... [OVERRIDE=...]`), with
`@{HOME}`/`@{SHELL}` substitution from the current user's `/etc/passwd` entry. Returns maps of variables; used by `shellexec` when
building local shell environments. Side effects: reads system files. Risks: lenient quoting/comment rules, `$USER`-based passwd lookup.

## How
- `/etc/environment` lines match one regex: optional `export`, uppercase-led key, `=`, rest of line; non-matching lines (comments, blanks) are skipped — evidence: `pkg/util/pamparse/pamparse.go:122`
- Conf-format lines capture DEFAULT and optional OVERRIDE; when both exist the value becomes `override:default` (colon-joined, PATH-style); unmatched lines fall back to the simple `KEY=VALUE` parser — evidence: `pkg/util/pamparse/pamparse.go:141`
- Value sanitizing trims one leading quote (and a trailing quote if present, either kind) then cuts at the first `#`, even inside quotes — evidence: `pkg/util/pamparse/pamparse.go:151`
- `@{HOME}`/`@{SHELL}` placeholders are literal string replacements (doc cites the Arch wiki guidance); no `${VAR}` expansion is performed — evidence: `pkg/util/pamparse/pamparse.go:114`
- Passwd lookup scans `/etc/passwd` for a line prefixed by `$USER:` (env-derived, not uid-derived) and takes fields 6/7; "not found" returns nil opts with nil error — evidence: `pkg/util/pamparse/pamparse.go:81`
- With nil opts, the conf parser calls the passwd lookup; a not-found result leaves opts nil and would nil-dereference on first substitution (latent bug) — evidence: `pkg/util/pamparse/pamparse.go:49`

## Zenterm mapping
- Absorbed into `zenterm-core`'s local-shell env builder: resolve home/shell via `getpwuid_r` on the real uid (`nix`/`uzers`, no unsafe in core) rather than `$USER`, return `Option` explicitly, and parse with a small hand-written tokenizer.
- Hardening: values may contain secrets — never log parsed values; treat files as untrusted input with a line-length cap.
