# cmd/wsh/cmd/wshcmd-secret.go
- source_path: `cmd/wsh/cmd/wshcmd-secret.go`
- source_hash: `49325c04cac7fa690f6e98691744491427a5f3ab98be2db40185190d9314d38a`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh secret` group backed by the server's secret store (OS keychain or libsecret). The verbs are `get <name>` (prints the plaintext value), `set <name>=<value>` (refused when the Linux backend is `basic_text` or `unknown`, i.e. no real secret manager), `list` (names only), `delete <name>` (a set with a nil value) and `ui` (opens a `waveconfig` block on `secrets`). Names must match the same pattern as the server (letter first, then letters, digits and underscores).
Security findings: `get` returns plaintext secrets to **any** process holding the JWT, including shells on remote SSH hosts, whose RPCs are relayed back. `set` takes the value on argv, so it lands in shell history and `ps`. `set` does not apply the name regex, only a non-empty check.

## How
- Client and server validation are kept in sync by a comment contract with the server-side regex — evidence: `cmd/wsh/cmd/wshcmd-secret.go:17`
- The storage backend is checked before writing, refusing to store secrets in plaintext — evidence: `cmd/wsh/cmd/wshcmd-secret.go:124`
- Delete is expressed as setting a nil pointer (a tombstone in the same RPC) — evidence: `cmd/wsh/cmd/wshcmd-secret.go:164`
- The plaintext value is written to stdout without any caller-scope check in the client — evidence: `cmd/wsh/cmd/wshcmd-secret.go:98`
- The value is taken from the positional argument (argv exposure) — evidence: `cmd/wsh/cmd/wshcmd-secret.go:107`
- Asymmetric validation: `get` and `delete` check the regex but `set` does not — evidence: `cmd/wsh/cmd/wshcmd-secret.go:115`

## Zenterm mapping
- `zenterm-secrets` (OS Keychain) is reachable from `zt` **only over the local `0600` UDS with a PEERCRED uid match**. Remote `zt` sessions are always denied secret reads. `zt secret get` additionally requires the target secret's allowlist to include the block or command, or a GUI confirmation.
- `zt secret set <name>` reads the value from a TTY prompt (no echo) or stdin, never from argv. One shared name validator lives in `zenterm-secrets` and both sides call it.
