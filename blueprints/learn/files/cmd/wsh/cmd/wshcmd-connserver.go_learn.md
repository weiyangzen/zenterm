# cmd/wsh/cmd/wshcmd-connserver.go
- source_path: `cmd/wsh/cmd/wshcmd-connserver.go`
- source_hash: `a6541cba0bc59e6b696fe1fe65e403aef20f26ed3578839660541f79c98c2324`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh connserver --conn <name> [--router | --router-domainsocket] [--dev]` turns the `wsh` binary into the **remote-side agent** of a connection. It is the process Wave starts on each SSH host after deploying `wsh`. It installs the rc files and then runs in one of three modes:
1. `--router`: speaks length-framed packets over stdio (the SSH exec channel) as its upstream.
2. `--router-domainsocket`: dials an SSH-forwarded Unix socket named in the JWT (read from env, or prompted for on stdin) and authenticates upstream with that JWT.
3. Normal (legacy): acts as a plain RPC client.

In both router modes it creates a local `WshRouter`, registers itself as the trusted leaf `conn:<name>`, which serves the remote file/exec/stream API (`wshremote`), fetches the JWT **public key** from upstream, and listens on `~/.waveterm/<sock>`, so `wsh` commands started in remote shells connect locally and get routed upstream. It also runs a sysinfo loop and hourly cleanup of job logs older than 48 h.

## How
- Two-tier routing: remote `wsh` commands talk to the local connserver socket, and the connserver multiplexes them over one upstream link, so there is one SSH channel per host instead of one per command — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:163`
- Local socket clients are registered as **untrusted** links and must authenticate with a JWT, which the connserver verifies with the upstream-provided public key — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:257`
- Socket hygiene: stale socket removed, listen, then `chmod 0700`. That leaves a window where the socket exists with umask permissions, and errors from remove/chmod are ignored — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:124`
- The stdio upstream uses a packet parser that separates framed RPC packets from raw bytes, and EOF on stdin shuts the agent down (its lifetime is tied to the SSH channel) — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:212`
- JWT bootstrap handshake: print a sentinel when the token is already in env, otherwise print a need-token sentinel and read one line from stdin, which keeps the token off argv — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:419`
- Every goroutine is wrapped in a panic handler, and losing the listener or upstream triggers a full shutdown (fail-stop rather than half-alive) — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:171`
- Remote job log retention: delayed first sweep, then hourly removal of `.log` files older than 48 h — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:104`
- The initial env is pruned and captured at start, so remote shells spawned later get a clean base env — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:440`

## Zenterm mapping
- `zt connserver` (TRM-003) is the remote agent spawned by `zenterm-conn` over one `russh` exec channel, using length-prefixed `zenterm-rpc` frames on stdio. It keeps the single-upstream multiplexing and fail-stop lifetime.
- The remote local socket is created with `umask(0o077)` before bind (no chmod race), in a `0700` `$XDG_RUNTIME_DIR/zenterm` (falling back to `~/.zenterm/run`). Local clients are authenticated by **PEERCRED uid match plus a per-shell nonce** issued by connserver itself, so no JWT or public-key fetch is needed.
- The dev log goes to a `0600` file under the runtime dir, never world-readable `/tmp` `0644`. Sysinfo streaming is optional (the side widget is P1).
