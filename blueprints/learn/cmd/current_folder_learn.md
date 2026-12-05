# cmd
- folder: `cmd`
- depth: why

## What
`cmd/` holds every Go `main` package in WaveTerm. Each subfolder is one executable, and all real logic lives in `pkg/`. There are four families:
- **`cmd/server`** (`main-server.go`, about 600 lines): `wavesrv`, the backend daemon the Electron main process spawns. It owns the store, the root RPC router, block controllers, connections, and the web/websocket and Unix-socket listeners. Disposition `harden_port` to `plt:zenterm-srv` (note owned by another chunk).
- **`cmd/wsh`**: the `wsh` helper CLI, which runs inside shells and also acts as the remote agent (`connserver`) and the durable-job host (`jobmanager`). Disposition `clean_port` to `term:zenterm-sh` (`zt`).
- **Codegen and packaging tools** (`generatego`, `generatets`, `generateschema`, `packfiles`): build-time programs that generate the Go RPC client stubs and meta constants, the TypeScript type declarations and the JSON schemas for config files, or collect files for packaging. Dropped (`drop_out_of_scope`): zenterm is all Rust, so serde/typed enums replace generated stubs.
- **Manual test harnesses** (`test`, `test-conn`, `test-streammanager`, `testai`, `testopenai`, `testsummarize`): developer programs for SSH connect flows, stream-manager delivery and AI providers. `cmd/test` is an empty `main`. Dropped: upstream tests are audit-only (LRN-006 authors its fixtures independently), and AI is cut by DEC-03.

Only `cmd/server` and `cmd/wsh` ship to users, and only their notes carry invariants into zenterm.

## How
- Thin mains over a fat `pkg/`: `wsh`'s main only injects the version and dispatches, so behavior is testable and shareable across both binaries — evidence: `cmd/wsh/main-wsh.go:18`
- The server is the root of the RPC topology: it creates the root router and registers itself and the `conn:local` agent as trusted leaves — evidence: `cmd/server/main-server.go:465`
- The server serves `wsh` over a Unix-domain listener, while the GUI uses TCP web/websocket listeners on loopback — evidence: `cmd/server/main-server.go:613`
- Single-instance guard via a lock file before any state is touched — evidence: `cmd/server/main-server.go:504`
- The server consumes and then scrubs its own bootstrap env (auth key, `WAVETERM_JWT`, block/tab ids), so it cannot leak them to children or confuse a nested dev instance — evidence: `cmd/server/main-server.go:413`
- The server writes the `wsh` binary and shell-integration files at startup (off the main path, panic-guarded), so local shells always find a matching helper — evidence: `cmd/server/main-server.go:533`
- Codegen emits the `wsh` client stubs from the server's RPC interface, so the client surface cannot drift from the server — evidence: `cmd/generatego/main-generatego.go:19`
- The TS declarations generated for the frontend come from the same Go types — evidence: `cmd/generatets/main-generatets.go:21`

## Why
### Two shipped binaries: a daemon and a separate in-shell helper
- driver: shells (local and remote) need a tiny, dependency-free way to call into the app, while the backend is a heavy long-lived process with a store, router and listeners. Putting the helper in the server binary would make every remote upload carry the whole backend.
- alternatives: a single multi-call binary (`wavesrv` with a `wsh` mode) — worse because the remote artifact would include sqlite, the web server and every controller, which bloats uploads and widens the attack surface on remote hosts. Pure OSC escape sequences with no helper — worse because they are one-way, cannot return data (`getmeta`, `file cat`) and cannot carry auth.
- tradeoff: two release artifacts and a version-skew problem (solved by an embedded version and `conn ensure/reinstall`) in exchange for a small, cross-compiled, cgo-free helper that runs on any SSH host.
- significance: the split defines zenterm's `zenterm-srv` versus `zenterm-sh` boundary. Merging them would break the `<= 6 MB` remote budget, and dropping the helper would lose the bidirectional shell-to-app API.
- level: I (likely because the build file compiles `wsh` alone with `CGO_ENABLED=0` for eight OS/arch targets, unlike the server: `Taskfile.yml:376`)

### The helper also acts as the remote agent and job host (multi-role `wsh`)
- driver: every remote host needs a resident process to serve files, exec and streams, to multiplex `wsh` calls, and to keep durable jobs alive. Shipping a third binary per arch would double the upload and version management.
- alternatives: a separate `wsh-agent` binary — worse because it means two uploads and two version checks per host. Server-side SFTP or exec per operation — worse because there is no persistent multiplexing, no local socket for in-shell clients and no durable jobs across disconnects.
- tradeoff: the CLI binary carries hidden agent code paths (`connserver`, `jobmanager`) and their dependencies, which raises its size and makes the surface less obvious. In return there is one artifact per arch.
- significance: zenterm keeps this (`zt connserver`, `zt jobmanager` are in the TRM-003 scope) but must audit hidden verbs as security surface. If they were split out, `zenterm-conn` would need a second upload path.
- level: I (likely because `connserver` and `jobmanager` are registered as hidden subcommands of the same root: `cmd/wsh/cmd/wshcmd-connserver.go:35`)

### Authority on the server, the client trusts only for routing
- driver: the helper runs in places the app does not control (remote hosts, arbitrary shells), so it must not be trusted. It reads its token only to find the socket, and the server verifies everything.
- alternatives: client-side verification and authorization — worse because a compromised remote host controls the client binary anyway. Per-command passwords — worse UX, and the secrets would end up in shell history.
- tradeoff: every verb costs at least one round trip and the server must re-validate inputs, but the client can be swapped or tampered with without escalating.
- significance: zenterm keeps the principle and strengthens it. The server decides scope from **channel identity** (PEERCRED uid on the local UDS, connection id on a `russh` channel) rather than a bearer token from the env.
- level: V (`pkg/wshutil/wshutil.go:372` "only for use on client" on the unverified JWT decode; `cmd/wsh/cmd/wshcmd-connserver.go:291` "unverified - we're on the client side")

### Generated RPC stubs as the contract between binaries
- driver: about 175 RPC commands are shared by server, `wsh`, the remote agent and the TS frontend. Hand-written clients would drift.
- alternatives: hand-maintained client wrappers — worse because of silent signature drift across four consumers. A schema-first IDL (protobuf) — heavier toolchain and still needs TS bindings.
- tradeoff: a build step and generated-code churn, in exchange for compile-time agreement between Go peers and type-level agreement with TS.
- significance: zenterm replaces codegen with one Rust crate (`zenterm-rpc`) exporting serde request/response enums that both `zenterm-srv` and `zt` link against. Drift then becomes a compile error, and dropping `cmd/generate*` loses nothing.
- level: I (likely because the generator writes `pkg/wshrpc/wshclient/wshclient.go` that every `wsh` verb calls: `cmd/generatego/main-generatego.go:19`)

### Manual harnesses live in `cmd/`, not in Go tests
- driver: SSH connect flows, stream delivery and AI providers need real hosts, keys or API endpoints that CI tests cannot supply.
- alternatives: `go test` integration tests with build tags — would run in CI by accident or need secrets. External scripts — they lose access to internal packages.
- tradeoff: unversioned, unasserted developer tooling (`cmd/test` is an empty main) that clutters `cmd/`.
- significance: zenterm drops these and expresses the same coverage as gated integration tests (`verify/gates/*`) with explicit fixtures, so no hidden harness binaries reach the release.
- level: I (likely because `cmd/test-conn` prints a usage banner for manual SSH flow testing: `cmd/test-conn/main-test-conn.go:20`)

## Zenterm mapping
- `cmd/server` maps to the `zenterm-srv` binary (PLT). Its loopback TCP web/websocket listeners are **removed** (zero TCP), and GPUI talks in-process or over a `0600` UDS checked with PEERCRED.
- `cmd/wsh` maps to `zenterm-sh` (`zt`, TRM-003): a static `musl` binary `<= 6 MB`, local UDS plus PEERCRED, the remote `russh` mux, and the `connserver`/`jobmanager` roles kept and audited.
- `cmd/generate*`, `cmd/packfiles` and `cmd/test*` are dropped. Their roles move to the shared `zenterm-rpc` types, cargo packaging and `verify/gates/` integration tests respectively.
