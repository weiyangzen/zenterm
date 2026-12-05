# pkg/utilds (folder)
- folder: `pkg/utilds`
- depth: how

## What
A leaf package of generic, dependency-free concurrency and data-structure helpers ("util data structures"). It imports only the stdlib and `google/uuid`, and nothing in the repo is imported by it, so any layer can use it without risking import cycles. Files:
- `codederror.go`: errors tagged with a code and sub-code (SSH client).
- `idlist.go`: an id-keyed registry of handlers (SSE).
- `synccache.go`: a compute-once memo (Git Bash probe).
- `versionts.go`: monotonic ms version stamps (block and job controllers).
- `workqueue.go`: a single-worker FIFO (stream broker).
- `readerlinebuffer.go` / `multireaderlinebuffer.go`: bounded line tails of subprocess output (tsunami and builder controllers; the single-reader version is unused).
- `quickreorderqueue.go` (+ `_test.go`): a session-aware resequencer with a timeout (job-manager input).

## How
- Generics (Go 1.18+) let one implementation serve several payload types, for example a reorder queue for job input data and work queues for stream messages — evidence: `pkg/utilds/quickreorderqueue.go:32`, `pkg/streamclient/streambroker.go:49`
- Uniform locking style: one `sync.Mutex` per struct, public methods lock with defer, and helpers that assume the lock is held carry a `_withlock`/`_nolock` suffix — evidence: `pkg/utilds/quickreorderqueue.go:63`, `pkg/utilds/idlist.go:46`
- Readers get copies of internal slices, never aliases, so no lock is held while callers iterate — evidence: `pkg/utilds/idlist.go:59`, `pkg/utilds/multireaderlinebuffer.go:78`
- Bounded memory is applied unevenly. The line buffers cap at 1000 lines and the reorder queue rejects input at channel capacity, but the work queue is unbounded — evidence: `pkg/utilds/multireaderlinebuffer.go:19`, `pkg/utilds/quickreorderqueue.go:124`, `pkg/utilds/workqueue.go:34`
- Ordering primitives support the durable-job feature: version stamps let stale status updates be dropped, and the resequencer keeps keystroke input in order — evidence: `pkg/utilds/versionts.go:18`, `pkg/jobmanager/jobmanager.go:57`

## Zenterm mapping
- All of it maps into `zenterm-core` as small, `#![forbid(unsafe_code)]` primitives, written idiomatically rather than translated:
  - `CodedError` → a `thiserror` enum with stable codes
  - `VersionTs` → a lock-free `AtomicI64` clock
  - `WorkQueue` → a bounded tokio `mpsc` task
  - the line buffers → one `LineTail` (`VecDeque`)
  - `QuickReorderQueue` → a resequencer driven by a mock-clock-testable timer
  - `SyncCache` → `OnceLock`
- Zenterm fixes two weaknesses: the unbounded work queue (bounded channels everywhere, per the PLT-003 frame limits) and callbacks that run under a lock (fan-in through a channel instead).
