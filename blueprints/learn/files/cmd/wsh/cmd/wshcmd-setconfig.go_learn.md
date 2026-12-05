# cmd/wsh/cmd/wshcmd-setconfig.go
- source_path: `cmd/wsh/cmd/wshcmd-setconfig.go`
- source_hash: `1c8e4668681e2f93d10bbfb2c9bc02a60f6e3e23ea90f35507e29e200f4bdb17`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh setconfig key=value ...` writes global settings (settings.json) through the server. It reuses the `parseMetaSets` parser from `setmeta` (typed values, `null` deletes), wraps the result in `MetaSettingsType`, and sends `setconfig` with a 2 s timeout. It prints "config set" on success. Side effect: persistent change to the user's config file, made by the server.

## How
- Takes at least one `key=value` argument, parsed with the same typed-literal rules as block metadata — evidence: `cmd/wsh/cmd/wshcmd-setconfig.go:32`
- The client never touches the config file. The server owns validation and the write — evidence: `cmd/wsh/cmd/wshcmd-setconfig.go:37`
- Activity is reported in a deferred hook, so failures are counted too — evidence: `cmd/wsh/cmd/wshcmd-setconfig.go:27`

## Zenterm mapping
- `zt config set` is routed to `zenterm-config` on the server, which validates each key against its typed schema before an atomic write. Unknown keys are rejected instead of being stored as free-form JSON.
- Allowed only over the local `0600` UDS with a PEERCRED uid match. Remote `zt` sessions get read-only config by default, so a compromised remote host cannot rewrite local settings.
