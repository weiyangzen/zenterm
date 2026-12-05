# cmd/wsh
- folder: `cmd/wsh`
- depth: how
- disposition: clean_port → term:zenterm-sh

## What
The `wsh` helper binary: a small Go CLI that runs **inside** Wave-managed shells (local, or remote over SSH) and lets those shells drive the app (open views and editors, spawn terminals and commands, edit metadata, move files across hosts, post badges and notifications). The same binary also runs as the remote-side agent (`connserver`) and as the durable-job host (`jobmanager`). Layout: `main-wsh.go` (a 19-line entry that injects the version and calls `cmd.Execute`) and the `cmd/` subpackage holding all verbs (see `cmd/wsh/cmd/current_folder_learn.md`). The binary is cross-compiled for every supported OS/arch, shipped inside the app bundle, and copied to remote hosts on demand.
The full lifecycle, as the files show it:
1. The app builds per-arch static binaries.
2. When a connection is established, the server checks the remote `wsh` version (`conn ensure`) and uploads or reinstalls it if needed.
3. It starts `wsh connserver` on the host, which installs the rc files.
4. The shell rc runs `wsh token`, which exchanges a swap token for env (including `WAVETERM_JWT`) and an init script.
5. Every later `wsh <verb>` reads the JWT, dials the socket named inside it, authenticates, and sends one RPC.

## How
- Static, cgo-free cross builds with symbols stripped and version/build time injected via linker flags, one artifact per `GOOS`/`GOARCH` named `wsh-<version>-<os>.<arch>` — evidence: `Taskfile.yml:376`
- Target matrix: darwin arm64/amd64, linux arm64/amd64/mips/mips64, windows amd64/arm64, so a matching binary exists for whatever host SSH lands on — evidence: `Taskfile.yml:333`
- Version identity is compiled in and published before dispatch. The remote-install logic compares it to decide whether to re-upload — evidence: `cmd/wsh/main-wsh.go:16`
- Discovery is env-only: `WAVETERM_JWT` carries the socket path (`sock` claim) and the rpc context, which the client decodes **unverified**, since only the server verifies the signature — evidence: `pkg/wshutil/wshutil.go:373`
- The env var names are centralized (`WAVETERM_JWT`, `WAVETERM_SWAPTOKEN`) and shared by server and client — evidence: `pkg/wavebase/wavebase.go:39`
- The remote agent listens on `~/.waveterm/wave-remote.sock`, so remote `wsh` verbs reach the host-local connserver, which relays them upstream over the single SSH-backed link — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:119`
- Bootstrap secrets never ride on argv: the swap token comes via env or rc, the connserver JWT via env or a stdin prompt, and the job token via stdin — evidence: `cmd/wsh/cmd/wshcmd-connserver.go:432`
- A single exit funnel (`Execute` → `DoShutdown`) recovers panics and propagates child or lookup exit codes — evidence: `cmd/wsh/cmd/wshcmd-root.go:250`

## Zenterm mapping
- `targets/term/crates/zenterm-sh` builds `zt` as a static `musl` binary for `x86_64` and `aarch64` Linux plus native macOS (`opt-level="z"`, `lto="fat"`, `codegen-units=1`, `panic="abort"`, `strip=true`) and must stay `<= 6 MB` (`gate_trm_wsh.sh`). No mips or Windows targets.
- Local transport: a `0600` UDS in a `0700` per-user runtime dir, authenticated by `SO_PEERCRED`/`getpeereid` uid match plus a per-block nonce. There is no JWT in env and no TCP. Remote transport: `zenterm-conn` keeps one `russh` session per host, uploads `zt` over SFTP after verifying its checksum (with strict `known_hosts` on connect), and runs `zt connserver` on an exec channel. Remote `zt` verbs reach it through a host-local `0600` socket checked with PEERCRED.
- The version handshake is explicit (`zt version --json` over the channel) and the binary is stored at a versioned path, so upgrades are atomic and a mismatched old agent is never silently reused.
