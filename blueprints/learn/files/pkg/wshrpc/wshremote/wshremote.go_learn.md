# pkg/wshrpc/wshremote/wshremote.go
- source_path: `pkg/wshrpc/wshremote/wshremote.go`
- source_hash: `43091aa94e4146c1daa73342f3b514cc2c11898ad9777bb9cf564bdcc5e8ea7b`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Core of the "connserver" RPC implementation that runs inside `wsh` on a remote host (or locally). `ServerImpl` holds the log writer, router, RPC client, local/remote flag, initial env, socket name, and a map of job-manager connections. Simple handlers here: `MessageCommand` (log), `StreamTestCommand` (emits 0..999), `RemoteGetInfoCommand`, `RemoteInstallRcFilesCommand`, suggestion fetch/dispose, `ConnServerInitCommand` (creates `~/.waveterm/client/<clientId>/waveterm.sock` symlink to the live socket), wsh binary path resolution, and `BadgeWatchPidCommand` (polls a pid every second and publishes a badge-clear event when it exits).
File, job and process handlers live in sibling files on the same receiver.
Risks: `clientId` is interpolated into a filesystem path; badge watchers are unbounded goroutines.

## How
- Handlers are methods on one `ServerImpl` value implementing the generated server interface; the marker method `WshServerImpl` tags it for reflection-based dispatch — evidence: `pkg/wshrpc/wshremote/wshremote.go:58`
- Persistent reconnect path: a per-client symlink under the user's home points at the current (ephemeral) socket so a reconnecting client finds the live connserver; the directory is created `0700` — evidence: `pkg/wshrpc/wshremote/wshremote.go:113`, `pkg/wshrpc/wshremote/wshremote.go:119`
- `clientId` is only checked non-empty and formatted into the path; home-prefix traversal check in `ExpandHomeDir` keeps it inside `$HOME` but not inside `~/.waveterm/client` — evidence: `pkg/wshrpc/wshremote/wshremote.go:107`, `pkg/wavebase/wavebase.go:188`, `pkg/wavebase/wavebase.go:160`
- Symlink replacement is remove-then-create (non-atomic), tolerating a stale link — evidence: `pkg/wshrpc/wshremote/wshremote.go:122`
- Badge watch spawns one panic-guarded polling goroutine per request with no dedupe or cap, publishing via the event bus on exit — evidence: `pkg/wshrpc/wshremote/wshremote.go:151`, `pkg/wshrpc/wshremote/wshremote.go:169`
- Remote wsh binary location is fixed under `~/.waveterm/bin/wsh` (local: data dir) — evidence: `pkg/wshrpc/wshremote/wshremote.go:130`

## Zenterm mapping
- Zenterm's remote side is SFTP/`russh` driven (`PLT-006`); if a remote helper exists, its socket lives in a `0700` dir with `0600` perms and peer-UID check, and client ids are validated as UUIDs before touching paths.
- Pid watchers deduplicated per (pid, badge) and bounded.
- Socket rename is atomic (`rename(2)` of a temp symlink).
