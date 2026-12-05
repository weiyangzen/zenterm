# pkg/trimquotes (folder)
- folder: `pkg/trimquotes`
- depth: how

## What
A one-file leaf package (`trimquotes.go`) for removing and restoring quotes on strings. It exists as its own package so the SSH config reader in `pkg/remote` can normalize quoted `~/.ssh/config` values (User, HostName, Port, IdentityFile, auth toggles) without pulling in a larger utility package. It depends only on `strconv`.

## How
- One layer of Go-literal unquoting happens only for strings longer than 2 bytes that start with a double quote; everything else passes through — evidence: `pkg/trimquotes/trimquotes.go:11`
- Fail-soft: malformed quoting returns the original value instead of an error — evidence: `pkg/trimquotes/trimquotes.go:13`
- Consumers use the best-effort variant on each ssh_config keyword they read — evidence: `pkg/remote/sshclient.go:979`, `pkg/remote/sshclient.go:1044`
- Re-quoting, gated on a flag, lets a caller keep the original quoting when writing a value back — evidence: `pkg/trimquotes/trimquotes.go:26`

## Zenterm mapping
- Absorbed into `zenterm-config` / the ssh_config parser in `zenterm-conn` as a private helper rather than a separate crate (Occam: one consumer). It follows OpenSSH quoting rules, not Go escapes, and runs strict validation on hostnames and usernames after unquoting.
