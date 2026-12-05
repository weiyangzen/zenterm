# pkg/jobmanager/jobmanager_windows.go
- source_path: `pkg/jobmanager/jobmanager_windows.go`
- source_hash: `1a4dbd52f40afe4b068247b889f12ee8ee3e4bbcf0054c0ba6fdca053a128282`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
A Windows build stub. `daemonize` always returns "not supported on windows", so durable jobs cannot run on Windows remote hosts. It exists only so the package compiles for every target that `wsh` ships for. `SetupJobManager` already rejects anything other than linux/darwin before it gets here.

## How
- Build-tag split: the `windows` tag selects this stub, while `unix` builds the real setsid version. evidence: `pkg/jobmanager/jobmanager_windows.go:4`
- Fail closed: an explicit error rather than a fake detach that would die with the session. evidence: `pkg/jobmanager/jobmanager_windows.go:13`

## Zenterm mapping
- `zenterm-durable-job` keeps durable jobs unix-only (macOS/Linux Tier-1) and returns a typed `Unsupported` error on Windows targets. Windows (Tier-2) would need a ConPTY host service, which is deferred.
