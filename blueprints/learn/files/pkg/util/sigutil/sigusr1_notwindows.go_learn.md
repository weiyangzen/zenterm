# pkg/util/sigutil/sigusr1_notwindows.go
- source_path: `pkg/util/sigutil/sigusr1_notwindows.go`
- source_hash: `fcdf9420c9ec701f056c6630899383876bd39efb998447087fa46e3f674c0de0`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Unix-only debug hook: on SIGUSR1 the process writes a dump of all goroutine stacks to a fixed file in `/tmp`, for diagnosing hangs in
the field. Built for every non-Windows target. Side effects: creates/truncates a file at a predictable world-writable-directory path.
Risk: fixed `/tmp` path is symlink-attack prone and the dump may reveal internal state.

## How
- Build constraint restricts this implementation to non-Windows targets — evidence: `pkg/util/sigutil/sigusr1_notwindows.go:1`
- Dump target is a hard-coded path under `/tmp` — evidence: `pkg/util/sigutil/sigusr1_notwindows.go:18`
- Each signal re-creates (truncates) the file via `os.Create` (follows symlinks, default perms) and writes all stacks; failures are logged and the loop continues — evidence: `pkg/util/sigutil/sigusr1_notwindows.go:28`
- Handler loop is long-lived (handles every SIGUSR1) and panic-guarded — evidence: `pkg/util/sigutil/sigusr1_notwindows.go:27`

## Zenterm mapping
- Optional in zenterm; if kept, a `tokio::signal::unix` SIGUSR1 task in `zenterm-core` dumps task/thread state to the per-user 0700 state dir with `O_EXCL|O_NOFOLLOW`-style creation (0600), never a fixed `/tmp` path.
