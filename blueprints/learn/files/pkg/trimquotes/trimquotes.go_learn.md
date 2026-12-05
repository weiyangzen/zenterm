# pkg/trimquotes/trimquotes.go
- source_path: `pkg/trimquotes/trimquotes.go`
- source_hash: `2e8a504276963d9b09f0dd103f2702666fd8ba19f5b67906a4b3e4c4b71b7e67`
- disposition: port_p1 → plt:zenterm-config
- depth: how

## What
Three tiny string helpers:
- strip one layer of Go-syntax double quotes and unescape (reporting whether it did)
- a best-effort form that just returns the result
- conditionally re-quote

The only production consumer is the SSH config resolver (`pkg/remote/sshclient.go:979` onward). It normalizes values from `~/.ssh/config` such as User, HostName, Port, IdentityFile, BatchMode and PreferredAuthentications, which may be written with quotes. Pure functions: no state, no I/O.

## How
- It unquotes only when the string is longer than 2 bytes and starts with a double quote, so empty strings, a bare `""` and unquoted values pass through unchanged — evidence: `pkg/trimquotes/trimquotes.go:11`
- It uses Go string-literal unquoting, so backslash escapes inside the quotes are interpreted (Go syntax, not shell or ssh_config syntax) — evidence: `pkg/trimquotes/trimquotes.go:12`
- Fail-soft: if unquoting fails (for example an unbalanced quote or a bad escape), it returns the original string with a false flag instead of an error — evidence: `pkg/trimquotes/trimquotes.go:13`
- The best-effort helper discards the flag; the SSH resolver uses this form everywhere — evidence: `pkg/trimquotes/trimquotes.go:21`, `pkg/remote/sshclient.go:994`
- Re-quoting is the inverse, gated on a caller flag, so a value that came in quoted can be written back quoted — evidence: `pkg/trimquotes/trimquotes.go:26`

## Zenterm mapping
- `zenterm-config` (and the ssh_config reader in `zenterm-conn`) needs quote normalization for ssh_config values. Implement it according to OpenSSH tokenization rules (quotes delimit an argument; there are no Go-style escape sequences), not Go literal rules, so a path like `C:\keys\id` is not mangled by escape processing.
- Hardening: normalize before validating. Hostnames and usernames must pass strict character checks after unquoting, so an embedded control character cannot reach `russh` or a log line.
