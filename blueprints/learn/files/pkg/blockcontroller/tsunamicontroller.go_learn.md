# pkg/blockcontroller/tsunamicontroller.go
- source_path: `pkg/blockcontroller/tsunamicontroller.go`
- source_hash: `1584901fbf07f176121c07d561005ab60f7eb7c9e3abb482fd6d3e98a9173582`
- disposition: harden_port → term:zenterm-pty
- depth: how

## What
The controller for "tsunami" blocks: user Go web apps that WaveTerm builds (with a scaffold, an SDK version and the Electron node path) into a cached binary, runs locally, and embeds by HTTP port.
`Start` resolves the app path (from `tsunami:appid` via the app store, or an absolute `tsunami:apppath`), rebuilds if the cache is stale or `force` is set, checks that the cache is executable, and runs it. It then scrapes stdout/stderr lines until a "listening on port" line appears. The port goes into the runtime status (`TsunamiPort`) for the frontend iframe.
A monitor goroutine resets status, port and exit code when the process exits and clears schemas.
Side effects: compiles code (Go toolchain), spawns a child with the full parent env plus `TSUNAMI_*` vars, and opens a localhost HTTP listener inside the child.
Risks: it runs code from arbitrary paths and exposes a localhost TCP port. CORS is relaxed in dev mode.

## How
- Build-on-demand: when the cache check fails or `force` is set, `build.TsunamiBuild` runs with the scaffold, SDK replace path and node path. Build errors abort Start. evidence: `pkg/blockcontroller/tsunamicontroller.go:163`, `pkg/blockcontroller/tsunamicontroller.go:187`
- Path hygiene: an explicit app path is home-expanded and must be absolute, and on unix the cached binary must have an exec bit. evidence: `pkg/blockcontroller/tsunamicontroller.go:146`, `pkg/blockcontroller/tsunamicontroller.go:203`
- Readiness by log scraping: a line callback parses the port once and sends it on a 1-buffered channel. Start blocks until the port arrives, the process dies first (error), or ctx times out, and kills the process on both failure paths. evidence: `pkg/blockcontroller/tsunamicontroller.go:332`, `pkg/blockcontroller/tsunamicontroller.go:395`
- Stdin lifetime coupling: `TSUNAMI_CLOSEONSTDIN=1` makes the child exit when its stdin pipe closes, so the app dies if WaveTerm dies. evidence: `pkg/blockcontroller/tsunamicontroller.go:297`
- Stale-exit guard: the exit monitor only clears state if `c.tsunamiProc` is still the same process, so a restarted process is not marked done by its predecessor's exit. evidence: `pkg/blockcontroller/tsunamicontroller.go:223`

## Zenterm mapping
- Dropped from `zenterm-pty`. Zenterm has zero localhost TCP/HTTP listeners and zero-JS preview (DEC-02), so building and serving user web apps on a local port is out of scope.
- Two patterns carry over to `zenterm-pty` child supervision: the stale-exit identity check (compare a generation counter before clearing state) and stdin-close lifetime coupling for helper processes.
