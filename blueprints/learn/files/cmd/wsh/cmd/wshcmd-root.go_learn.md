# cmd/wsh/cmd/wshcmd-root.go
- source_path: `cmd/wsh/cmd/wshcmd-root.go`
- source_hash: `891da2e84c63e02e078b57996489fc04f6042784878d555e5168053b34819c34`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Root of the `wsh` cobra tree and the shared runtime every subcommand relies on. It defines the root command and the global `--block/-b` flag, the process-wide RPC client and `RpcContext`, stdout/stderr wrappers, block-reference resolution, the activity counter, and `Execute` (the exit path).
Entry points: `Execute`, `preRunSetupRpcClient` (the `PreRunE` hook used by almost every subcommand), `setupRpcClient` (JWT path), `setupRpcClientWithToken` (swap-token path used by `wsh token`), `resolveBlockArg*`, `resolveSimpleId`.
Data flow: env `WAVETERM_JWT` → unverified decode of rpc context + socket name → dial the Unix domain socket → `authenticate` RPC on the control route → route id stored → optional `setpeerinfo` from `WAVETERM_BLOCKID`.
Risks: the JWT is decoded *unverified* on the client (only the server verifies it); the token sits in the environment, where child processes inherit it; activity telemetry is sent on every wrapped command.

## How
- Fail fast: with no `WAVETERM_JWT` in the env, the CLI refuses to run any RPC command and says it must run inside a Wave-managed session — evidence: `cmd/wsh/cmd/wshcmd-root.go:86`
- Discovery is self-describing: the socket path and the rpc context (block/tab/conn) are taken from the JWT claims without verification, so no extra env var is needed for the socket — evidence: `cmd/wsh/cmd/wshcmd-root.go:169`
- Auth is a single `authenticate` call on the control route. The server verifies the JWT and returns the route id this client is addressed by — evidence: `cmd/wsh/cmd/wshcmd-root.go:182`
- Second bootstrap path: a packed "swap token" carries the rpc context and socket name, and is exchanged via `authenticatetoken` for env vars plus the init script — evidence: `cmd/wsh/cmd/wshcmd-root.go:144`
- Short ids (`this`, block numbers, uuids) resolve via a server RPC with a 2 s timeout, using `WAVETERM_BLOCKID` as the anchor. Full `otype:oid` refs are parsed locally — evidence: `cmd/wsh/cmd/wshcmd-root.go:213`
- In "term wsh mode" (output written into a raw-mode terminal), a writer wrapper rewrites LF to CRLF so text renders correctly without the line discipline — evidence: `cmd/wsh/cmd/wshcmd-root.go:44`
- A single exit funnel: `Execute` recovers panics, prints the stack and calls `DoShutdown` with exit code 1, or with `WshExitCode`, so subcommands like `run` can propagate a child's exit status — evidence: `cmd/wsh/cmd/wshcmd-root.go:250`
- Activity telemetry sends only the command name and an `#error` suffix to the local client, best effort, and is skipped when there is no client — evidence: `cmd/wsh/cmd/wshcmd-root.go:236`

## Zenterm mapping
- `zenterm-sh` replaces JWT-in-env discovery. Locally `zt` dials a `0600` UDS under the per-user runtime dir and the server authenticates it by `SO_PEERCRED`/`getpeereid` uid match plus a per-block nonce (`ZENTERM_BLOCK`, `ZENTERM_NONCE`), so there is no bearer token that a child process could leak. Remotely `zt` talks to a channel on the `russh` mux that `zenterm-conn` forwards.
- Keep the patterns: a single exit funnel with child exit-code propagation, a `--block` global with server-side short-id resolution, and CRLF translation only when writing into a raw PTY.
- Drop `wshactivity` telemetry entirely (DEC-03). Never decode credentials client-side without verifying them. The rpc context comes back from the server after auth.
