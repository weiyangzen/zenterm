# pkg/util/syncbuf/syncbuf.go
- source_path: `pkg/util/syncbuf/syncbuf.go`
- source_hash: `822477e2ef08e986f2fd0337aab3e0cd7a514528cafa7d58f3b9439226e6d8a4`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A mutex-protected in-memory byte buffer implementing `io.Writer` plus a `String()` snapshot, safe for concurrent writer/reader
goroutines. A convenience constructor spawns a background goroutine copying an `io.Reader` (e.g. a child process's stderr) into it.
Used to capture subprocess output while another goroutine inspects it. Risk: unbounded growth; the copy goroutine is fire-and-forget.

## How
- Every write and snapshot takes the same mutex, so reads never observe a torn buffer — evidence: `pkg/util/syncbuf/syncbuf.go:32`
- Reader-backed constructor starts an untracked copy goroutine; copy errors are discarded and there is no completion signal — evidence: `pkg/util/syncbuf/syncbuf.go:27`
- Snapshot returns a full string copy each time (O(n) per call) — evidence: `pkg/util/syncbuf/syncbuf.go:40`
- No size limit: buffer grows with all input — evidence: `pkg/util/syncbuf/syncbuf.go:34`

## Zenterm mapping
- Disappears into `Arc<Mutex<Vec<u8>>>` or a bounded ring buffer fed by a tokio task with a `JoinHandle` (completion + error observable) in `zenterm-core`; cap captured stderr size and redact before logging.
