# cmd/wsh/cmd
- folder: `cmd/wsh/cmd`
- depth: how
- disposition: clean_port → term:zenterm-sh

## What
The whole `wsh` command surface: one cobra command per file (`wshcmd-<verb>.go`), self-registering through `init()` on a shared `rootCmd`, plus shared helpers (`wshcmd-root.go` runtime, `wshcmd-file-util.go`, `csscolormap.go`) and four `_test.go` files. 49 files, about 6.8k lines. The verbs fall into seven groups:
- **Block creation and view**: `view|preview|open`, `edit`, `editor` (blocking `$EDITOR`), `term`, `run`, `web`, `launch`, `createblock`, `editconfig`, `secret ui`.
- **Block, tab and workspace control**: `blocks list`, `deleteblock`, `focusblock`, `tab list|move`, `workspace list`, `getmeta`/`setmeta`, `setbg`, `badge`, `tabindicator` (deprecated), `notify`, `termscrollback`, `readfile`.
- **State stores**: `getvar`/`setvar` (block or global KV), `setconfig`, `secret get|set|list|delete`.
- **Connections**: `ssh`, `wsl`, `conn status|connect|disconnect|disconnectall|ensure|reinstall`.
- **Files across hosts**: `file ls|cat|info|rm|write|append|cp|mv` on `wsh://<conn>/<path>` URIs.
- **Hidden plumbing** (the same binary acting as a remote agent or bootstrap tool): `connserver`, `jobmanager`, `token`, `rcfiles`, `shell`.
- **Developer and diagnostic**: `debug`, `debugterm`, `jobdebug`, `test`, `version`, `wavepath`, `ai`.

Almost every verb is a thin translator from argv/env to one typed RPC (`wshclient.*Command`). Authority stays with the server: the CLI resolves ids, formats output and propagates exit codes.

## How
- Uniform auth pre-hook: nearly every verb sets `PreRunE: preRunSetupRpcClient`, so the env JWT is decoded, the socket dialed and `authenticate` called before any verb logic runs. Offline verbs (`version` without flags, `rcfiles`, `shell`, `debugterm --stdin`) skip it — evidence: `cmd/wsh/cmd/wshcmd-root.go:85`
- Ambient addressing via env: `WAVETERM_TABID`, `WAVETERM_BLOCKID` and `WAVETERM_WORKSPACEID` give the implicit "here", and `--block/-b` overrides it through server-side `resolveids` — evidence: `cmd/wsh/cmd/wshcmd-root.go:209`
- Routed RPCs pick the peer that owns the state: the backend by default, `electron` for notifications and the bell, `tab:<id>` / frontend block routes for focus, scrollback and AI, and `conn:<name>` for remote file streams and pid watches — evidence: `cmd/wsh/cmd/wshcmd-termscrollback.go:79`
- Declarative control: switching connection or spawning commands is a meta write or a block def (`connection`, `controller`, `cmd:*`) that the block controller reconciles — evidence: `cmd/wsh/cmd/wshcmd-ssh.go:101`
- Connection inheritance: verbs that create blocks copy `RpcContext.Conn`, so commands run in a remote shell act on that remote host — evidence: `cmd/wsh/cmd/wshcmd-term.go:69`
- Shared typed-literal parser for `key=value` (null deletes, JSON, int, float, string), reused by `setmeta`, `setconfig` and `createblock` — evidence: `cmd/wsh/cmd/wshcmd-setmeta.go:62`
- Remote agent modes in the same binary: `connserver` multiplexes remote `wsh` clients over one upstream link and verifies their JWTs with an upstream-provided public key, and `jobmanager` hosts durable jobs with a token on stdin and readiness on fd 3 — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:163`
- Exit-status discipline is uneven: verbs using `RunE` propagate errors, while several `Run` verbs (`workspace list`, `readfile`, `rcfiles`) print to stderr and exit 0 — evidence: `cmd/wsh/cmd/wshcmd-workspace.go:33`
- Recurring security gaps to fix in the port: plaintext `secret get` for any token holder, including remote hosts; full-env capture into a stored blockfile in `run`; unescaped remote file names printed to the TTY; hand-built JSON — evidence: `cmd/wsh/cmd/wshcmd-secret.go:98`

## Zenterm mapping
- `zenterm-sh` (`zt`, `#![forbid(unsafe_code)]`, clap derive) keeps the TRM-003 verb set: `view`, `edit`, `run`, `term`, `ssh`, `file`, `blocks`, `meta`, `notify`, `badge`, `focus`, `connserver`, `jobmanager`, `rcfiles`, plus small `conn`, `tab`, `var` and `config` groups. Dropped: `ai`, `web`, `wsl`, `tabindicator`, `createblock`, `test`, telemetry, and the hidden debug trees (moved behind a cargo feature to protect the `<= 6 MB` budget).
- Every verb maps to a typed `zenterm-rpc` request enum (no free-form meta for security-relevant keys). Output goes through `serde_json` or a sanitizing printer, and every error gives a non-zero exit.
- Scoping is enforced server-side by channel identity: a local UDS peer (PEERCRED uid) gets full user scope, a remote `russh` channel peer gets its own connection only, with no secrets and no local config writes.
