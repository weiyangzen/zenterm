# pkg/util/unixutil/unixutil_unix.go
- source_path: `pkg/util/unixutil/unixutil_unix.go`
- source_hash: `13ee400544cd9e015da02a8ed9a00831918c160ccc48b11b4609095d6231f0c8`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Unix process/signal primitives: get a process group id, parse a signal from a name or number, map a signal back to its name, set
close-on-exec on an fd, send SIGTERM/SIGHUP, probe whether a pid exists, and send a signal by name. Used by the job manager, shell
exec connection interface and remote process viewer. Side effects: delivers signals to arbitrary pids the user can signal.

## How
- Build tag selects all Unix targets — evidence: `pkg/util/unixutil/unixutil_unix.go:4`
- Signal parsing normalizes case/whitespace, accepts positive numbers directly, and adds a missing `SIG` prefix before a name lookup; unknown or non-positive → nil — evidence: `pkg/util/unixutil/unixutil_unix.go:29`
- Name lookup falls back to the decimal number when the platform has no name — evidence: `pkg/util/unixutil/unixutil_unix.go:55`
- Liveness probe uses signal 0 and treats EPERM as "exists" (comment explains ESRCH vs EPERM) — evidence: `pkg/util/unixutil/unixutil_unix.go:77`
- Non-positive pids are rejected before probing, avoiding process-group/broadcast semantics of `kill(0|-1)` — evidence: `pkg/util/unixutil/unixutil_unix.go:73`
- Close-on-exec helper prevents fd leaks into spawned children — evidence: `pkg/util/unixutil/unixutil_unix.go:61`

## Zenterm mapping
- Absorbed into `zenterm-core` via `nix::sys::signal` (`Signal::from_str`, `kill(pid, None)` for liveness) and `nix::unistd::getpgid`; `#![forbid(unsafe_code)]` holds because `nix`/`rustix` wrap the syscalls. Std already sets `O_CLOEXEC` by default.
- Hardening: signal targets are restricted to pids zenterm spawned (tracked handles), with `pid > 0` enforced at the type level.
