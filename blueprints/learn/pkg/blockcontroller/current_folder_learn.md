# pkg/blockcontroller
- folder: `pkg/blockcontroller`

## What
The server-side owner of "what process is running behind each block".
- `blockcontroller.go`: the controller registry, the `Controller` interface, the `ResyncController` reconcile loop, output-to-blockfile fan-out, connection-status gating and swap-token minting.
- `shellcontroller.go`: plain PTY shells and commands (local, SSH, WSL) with read, input and wait goroutines, env and init-script resolution, and the wsh-to-plain fallback.
- `durableshellcontroller.go`: a thin adapter that maps the same interface onto a remote durable job (jobcontroller).
- `tsunamicontroller.go`: builds and runs local tsunami web apps.
- `.gitignore`: hides `*.old` refactor leftovers.
The UI (blockservice, wshserver) calls only the package-level functions. The controller kinds are internal.

## How
- One interface, three implementations, chosen by block meta plus the durability policy at resync time. evidence: `pkg/blockcontroller/blockcontroller.go:69`, `pkg/blockcontroller/blockcontroller.go:191`
- Package-level registry guarded by an RWMutex, plus a per-block resync mutex. evidence: `pkg/blockcontroller/blockcontroller.go:78`
- Every kind publishes the same `controllerstatus` event shape scoped to tab and block. evidence: `pkg/blockcontroller/shellcontroller.go:167`, `pkg/blockcontroller/durableshellcontroller.go:117`
- Spawning is delegated down to shellexec, and durable I/O down to jobcontroller. The folder itself never touches a PTY fd. evidence: `pkg/blockcontroller/shellcontroller.go:510`, `pkg/blockcontroller/durableshellcontroller.go:184`
- Init order: the server initialises blocklogger, then jobcontroller, then blockcontroller, in that dependency order. evidence: `cmd/server/main-server.go:575`

## Why
### Controller (policy) separated from shellexec (mechanism)
- driver: the decisions about when to start, restart or destroy, and which env and script to use, depend on wstore, wconfig and events. Spawning depends on PTY and SSH libraries. Mixing them would make spawning untestable and the policy transport-aware.
- alternatives: controllers call creack/pty and ssh directly. Worse because the five spawn variants would be copied into each controller kind.
- tradeoff: `ShellProc` and `CommandOptsType` must carry every option across the boundary (the swap token, ForceJwt).
- significance: dependencies point downward only (blockcontroller → shellexec → jobcontroller). Reversing them creates import cycles with conncontroller and the store.
- level: I (likely because of the import sets: blockcontroller imports shellexec and jobcontroller `pkg/blockcontroller/shellcontroller.go:24`, while shellexec imports neither wstore nor blockcontroller)

### Durable shells as a controller adapter, not a separate block type
- driver: users should not have to choose "durable terminal" as a different block. The same `term` view and `shell` controller just become durable for remote connections.
- alternatives: a new view or controller name for durable blocks. Worse because it splits UI code paths and complicates migrating existing blocks.
- tradeoff: the reconcile function must handle morphing between ShellController and DurableShellController when the policy changes.
- significance: durability is a transport property hidden behind the controller interface, and the frontend only checks `IsBlockTermDurable`, which mirrors a frontend atom.
- level: V (`pkg/jobcontroller/jobcontroller.go:1347` "must be kept up to date with getBlockTermDurableAtom in frontend")

## Zenterm mapping
- `zenterm-pty` hosts the `BlockProcessSupervisor` (reconcile, registry, status events on the in-process bus). Durable mode is a `PtyBackend::DurableJob` variant from `zenterm-durable-job`. The tsunami controller is dropped (zero localhost TCP, zero-JS).
- Dependency direction is kept as supervisor → spawner → durable-job, with no back edges. Every spawn path goes through the audited unsafe shim only.
