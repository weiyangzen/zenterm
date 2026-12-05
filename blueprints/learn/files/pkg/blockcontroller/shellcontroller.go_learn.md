# pkg/blockcontroller/shellcontroller.go
- source_path: `pkg/blockcontroller/shellcontroller.go`
- source_hash: `761e72e6a239e1e04abbb959cd96ba1d7b8f3ad90d68f29a9b3b350ec7a63454`
- disposition: harden_port → term:zenterm-pty
- depth: why

## What
The non-durable PTY controller for `shell` and `cmd` blocks: local, SSH and WSL. `Start` spawns `run()` in a goroutine. `run` honours `cmd:runonce`, `cmd:runonstart` and `cmd:clearonstart`, then calls `DoRunShellCommand`, which runs `setupAndStartShellProcess` followed by `manageRunningShellProcess`.
Setup creates the circular term blockfile, resolves a `ConnUnion` (connection type, wsh enabled, shell path and type, home dir), builds `CommandOptsType` (login and interactive for shells, cmd string for cmd blocks), and mints a swap token. Remote/WSL with wsh enabled also gets a JWT tied to an `RpcContext` (proc route, socket name, block id). It then calls the matching `shellexec.Start*ShellProc`. Remote start errors are not fatal: it falls back to a no-wsh session.
Manage runs three goroutines: PTY read → blockfile, input channel → PTY write/resize, and wait → exit status, terminal reset, muted "[shell terminated]" line, optional close-on-exit.
Also here: env resolution (connections.json, then the block env file, then block meta, then per-connection meta override, with a delete sentinel), the init-script cascade per shell type (inline or file, ≤50 KiB, no binary), local shell path selection (block meta, `local:gitbash`, settings, detect), and term size persistence.
Risks: `run()` ignores its context, and there is a TODO about double starts. The init script can be read from any path in meta. The JWT goes into the child env.

## How
- Single-run guard: an atomic CAS `RunLock` makes concurrent `run()` calls no-ops. The lock is released only when the spawned shell goroutine ends, or right away if nothing was started. evidence: `pkg/blockcontroller/shellcontroller.go:246`, `pkg/blockcontroller/shellcontroller.go:262`
- Graceful stop: under the lock it calls `ShellProc.Close`, then drops the lock while waiting on `DoneCh`, so the wait goroutine can take the lock to publish the final status without deadlocking. evidence: `pkg/blockcontroller/shellcontroller.go:109`
- Input loop binds to the local channel variable, not the field. On PTY EOF the field is nulled first, so no new input arrives, then the channel is closed 100 ms later. Late `SendInput` returns "no shell input chan" instead of panicking. evidence: `pkg/blockcontroller/shellcontroller.go:537`, `pkg/blockcontroller/shellcontroller.go:572`
- The input channel is bounded to 32 entries, so a stalled PTY write backpressures `SendInput` callers. evidence: `pkg/blockcontroller/shellcontroller.go:526`
- wsh-first with degrade: if a wsh-enabled remote start fails, it records the wsh error, flips `WshEnabled=false` on the connection, and retries as a plain SSH or WSL PTY. evidence: `pkg/blockcontroller/shellcontroller.go:481`, `pkg/blockcontroller/shellcontroller.go:448`
- On exit it appends `GetTerminalResetSeq`, which undoes mouse modes, bracketed paste and alt screen, then a dim exit message with the signal or exit code. A crashed TUI therefore cannot leave the next session in a broken mode. evidence: `pkg/blockcontroller/shellcontroller.go:604`, `pkg/blockcontroller/shellcontroller.go:199`
- Env precedence, last writer wins: connection keywords, then the block `env` file, then `cmd:env` meta, then per-connection override. A delete sentinel removes a key. evidence: `pkg/blockcontroller/shellcontroller.go:759`
- Init-script guardrails: a per-shell key cascade, path-vs-inline detection, home expansion, a 50 KiB cap and a binary-data reject. On failure an `echo` line runs instead, so the shell still starts. evidence: `pkg/blockcontroller/shellcontroller.go:801`, `pkg/blockcontroller/shellcontroller.go:837`
- Resize writes the new size to block `RuntimeOpts` in the DB as well as the PTY, so a restarted shell begins at the last known size. evidence: `pkg/blockcontroller/shellcontroller.go:882`

## Why
### Three goroutines (read / input / wait) per PTY
- driver: PTY read, PTY write and process wait each block independently. Go gives cheap goroutines and no portable non-blocking PTY API.
- alternatives: a single select loop with non-blocking fds. Worse because creack/pty and ssh sessions expose blocking `io.Reader`s, so a single loop would need its own poller.
- tradeoff: three teardown paths need careful ordering (null channel, sleep, close) and the 100 ms sleep is a heuristic.
- significance: whatever the language, the PTY master read must never block input or exit handling. If you merge them, a busy shell starves resize and input.
- level: I (likely because of the comments "handles regular output from the pty" / "handles input from the shellInputCh" `pkg/blockcontroller/shellcontroller.go:530`, `pkg/blockcontroller/shellcontroller.go:571`)

### Prefer wsh-integrated shells but degrade to plain PTY
- driver: wsh gives shell integration, rc injection and RPC, but installing it on arbitrary remotes fails (arch, noexec home, policy).
- alternatives: hard-fail when wsh is missing. Worse because the user loses a terminal over an optional feature.
- tradeoff: a silent downgrade hides the failure (only `SetWshError` records it), and the connection-wide `WshEnabled=false` affects later blocks too.
- significance: terminal availability matters more than integration richness. That is why `shell:hascurcwd` can be false and polling or other cwd fallbacks are needed.
- level: I (likely because of the log text "attempting install without wsh" at `pkg/blockcontroller/shellcontroller.go:486`)

### Env and init script delivered through a swap token rather than argv/env
- driver: per-block env and scripts can be large or secret. Putting them on a remote command line exposes them in `ps` and in SSH logs, and quoting across four shells is fragile.
- alternatives: inline `export` statements in the start command. Worse because of size limits, quoting bugs and visibility in the process list.
- tradeoff: it needs a redeem round-trip (`wsh token`) at rc time, and fails silently when wsh is absent.
- significance: only an opaque reference crosses the process boundary, and the payload is fetched over the authenticated channel. That idea is worth keeping even without wsh.
- level: I (likely because `makeSwapToken` puts env and ScriptText in the token at `pkg/blockcontroller/blockcontroller.go:459` and only the packed token is placed in the env by shellexec)

## Zenterm mapping
- `zenterm-pty` keeps the three-task model as tokio tasks over an audited `openpty`/`forkpty` shim (the only `unsafe`, with `// SAFETY:` comments). Teardown uses a `CancellationToken` and a `JoinSet` instead of sleeps.
- The degrade path stays, but it is visible: a missing `zenterm-sh` (`zt`) helper shows as a pane badge, and `zenterm-cwd` then uses the OS process-cwd fallback (`proc_pidinfo` / `/proc/<fg_pid>/cwd`) until OSC 7 arrives.
- Init scripts may only be read from canonicalised paths inside the user config dir (`zenterm-fs` containment). No JWT goes into the child env: local IPC authenticates by 0600 UDS + PEERCRED, and remote IPC by the russh channel.
