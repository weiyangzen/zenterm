# pkg/blockcontroller/blockcontroller.go
- source_path: `pkg/blockcontroller/blockcontroller.go`
- source_hash: `c9cb274dba7c4757d959c393436a505b6c7f8a08381c7d6158c6f56643176ebf`
- disposition: harden_port → term:zenterm-pty
- depth: why

## What
The process-wide registry and lifecycle dispatcher for per-block "controllers", the server-side objects that own a running process for a block. It defines the `Controller` interface (Start/Stop/GetRuntimeStatus/GetConnName/SendInput), the runtime status record broadcast to the UI, and the public entry points `ResyncController`, `DestroyBlockController`, `SendInput`, `StopAllBlockControllersForShutdown`.
`ResyncController` is the reconciliation function: it reads block meta (`controller`, `connection`) from wstore, then decides whether to keep, replace or create a `ShellController`, `DurableShellController` or `TsunamiController`, and starts it if it is still in `init`.
It also holds shared helpers: appending PTY bytes to the block's circular term file and publishing `blockfile` events (`HandleAppendBlockFile`), truncation, connection-status gating (`CheckConnStatus`), and `makeSwapToken`, which builds the one-shot env and init-script bundle injected into new shells.
Dependencies: wstore, filestore, wps broker, conncontroller/wslconn, jobcontroller (durability decision), shellutil (token swap). Side effects: DB reads and rtinfo deletes, filestore writes, event publishes, goroutines.
Risks: the 100 ms sleeps after destroy are timing-based rather than proper handshakes. The swap token puts block, tab, workspace and client IDs plus user env into the child environment.

## How
- Per-block serialization: every resync takes a per-block mutex from a sync map, so concurrent resync calls for one block cannot interleave create and destroy. evidence: `pkg/blockcontroller/blockcontroller.go:156`
- Reconcile order: (1) a connection change always destroys the controller, (2) an empty controller name destroys it, (3) a type change (shell/cmd vs durable vs tsunami) replaces it, (4) `force` restarts it, (5) a controller in `done` state is destroyed before restart, (6) otherwise the existing controller is reused. evidence: `pkg/blockcontroller/blockcontroller.go:171`, `pkg/blockcontroller/blockcontroller.go:193`, `pkg/blockcontroller/blockcontroller.go:229`
- Durability is decided per block when the controller is created: a shell becomes durable only if `jobcontroller.IsBlockIdTermDurable` says so. evidence: `pkg/blockcontroller/blockcontroller.go:191`
- Registering a controller replaces any previous one outside the registry lock and stops the old one with destroy=true, so a block never has two live controllers. evidence: `pkg/blockcontroller/blockcontroller.go:97`
- Remote shells only start after checking the connection: a non-local connection must report `connected`, otherwise start fails fast instead of hanging. evidence: `pkg/blockcontroller/blockcontroller.go:269`, `pkg/blockcontroller/blockcontroller.go:426`
- Output fan-out: every PTY chunk is appended to the filestore with a 2 s timeout, then published as a base64 `blockfile` append event scoped to the block ORef. The term file is the replay source of truth. evidence: `pkg/blockcontroller/blockcontroller.go:369`
- Input also pings the SSH connection monitor (`NotifyInput`), so typing doubles as a liveness probe for stalled-connection detection. evidence: `pkg/blockcontroller/blockcontroller.go:305`
- The swap token carries a uuid, a 5-minute expiry, `TERM_PROGRAM`/`WAVETERM_*` IDs, the resolved env map and the custom init script. evidence: `pkg/blockcontroller/blockcontroller.go:459`

## Why
### Declarative reconcile instead of imperative start/stop RPCs
- driver: block meta (controller, connection, durable flag) can be changed by the UI, by `wsh setmeta`, or by a connection switch. One idempotent "make reality match meta" function covers all of these triggers.
- alternatives: separate start/stop/switch commands called by each feature. Worse because every caller would have to know the current controller type and the destroy-before-create rules, and races between callers would multiply.
- tradeoff: each resync re-reads the DB and may destroy a live shell, for example on a connection change. The fixed 100 ms sleeps add latency and are not a real barrier.
- significance: the block's persisted meta is the authority and the process is derived state. If you drop the conn-change check, a shell keeps running on the old host while the UI shows the new one.
- level: I (likely because of the comment "Check for connection change FIRST - always destroy on conn change" `pkg/blockcontroller/blockcontroller.go:171` plus the ordering of the checks)

### One interface, three controller kinds chosen at create time
- driver: plain PTY shells, durable remote jobs and tsunami app processes have different lifetimes, but the UI only needs status, input and a connection name.
- alternatives: one controller with mode flags (the pre-split design, as the `.old` ignore and placeholder comments suggest). Worse because the durable path has no local `ShellProc` at all and talks through jobcontroller.
- tradeoff: switching kind requires destroy-and-recreate, and the type switch in resync must be kept in sync with every new kind.
- significance: the PTY transport is behind an interface, so detach/reattach can be swapped in without touching UI plumbing.
- level: I (likely because of the type switch at `pkg/blockcontroller/blockcontroller.go:197` and the interface comment at `pkg/blockcontroller/blockcontroller.go:68`)

### Persist PTY output into a circular block file before broadcasting
- driver: the frontend can reload, or open a block late, and must be able to replay the scrollback.
- alternatives: stream straight to the UI over websocket. Worse because a reload loses all history and there is no catch-up point.
- tradeoff: every PTY read costs a DB/filestore write and a base64 copy. The cap is 2 MiB circular (`DefaultTermMaxFileSize`).
- significance: the event (append and publish) is what keeps durable replay consistent. If you reorder it (publish first), a racing late subscriber can lose bytes.
- level: I (likely because of `HandleAppendBlockFile` at `pkg/blockcontroller/blockcontroller.go:369` and the 2 MiB constant at `pkg/blockcontroller/blockcontroller.go:45`)

## Zenterm mapping
- `zenterm-pty` absorbs the registry, the reconcile algorithm and the destroy-on-conn-change rule as a typed `BlockProcessSupervisor` with one `tokio::Mutex` per block. The sleeps become explicit "stopped" acknowledgements from the child task.
- Output goes into an SPSC ring (`zenterm-vt`) plus a bounded on-disk scrollback in `zenterm-store` (0600 WAL), not base64 JSON events. The UI subscribes in-process (GPUI), and no websocket exists.
- The swap token is reduced to the minimum: no client, workspace or tab IDs leak into the child env unless needed. The token is single-use and expires fast, and it is never logged (see `shellexec` note).
