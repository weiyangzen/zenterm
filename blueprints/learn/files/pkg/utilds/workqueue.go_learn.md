# pkg/utilds/workqueue.go
- source_path: `pkg/utilds/workqueue.go`
- source_hash: `258b438790b7fa0fc4b3704f783640ea50222b3ab38746540222e71dfa118a25`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A generic unbounded FIFO served by exactly one worker goroutine, started on demand, that calls a fixed work function for each item. The stream broker uses it to process sends and receives one at a time per stream (`pkg/streamclient/streambroker.go:49`). API: enqueue (returns false once closed), close (graceful drain or immediate discard), and wait (join the worker).

## How
- The worker goroutine starts on the first enqueue rather than at construction, so idle queues cost nothing — evidence: `pkg/utilds/workqueue.go:29`
- Mutex plus condition variable: enqueue appends and signals; the worker waits while the queue is empty and not closed — evidence: `pkg/utilds/workqueue.go:35`, `pkg/utilds/workqueue.go:43`
- Strict ordering, one item at a time: the single worker pops the head and runs the work function outside the lock, so producers never block on slow work — evidence: `pkg/utilds/workqueue.go:52`, `pkg/utilds/workqueue.go:56`
- Close(false) drains the remaining items before exiting; Close(true) drops the backlog. Both broadcast to wake the worker — evidence: `pkg/utilds/workqueue.go:62`, `pkg/utilds/workqueue.go:66`
- Enqueue after close returns false instead of panicking — evidence: `pkg/utilds/workqueue.go:26`
- Risk: the slice is unbounded and there is no backpressure, so a stuck work function lets memory grow without limit — evidence: `pkg/utilds/workqueue.go:34`

## Zenterm mapping
- In Rust this is a dedicated task draining an `mpsc` channel. Zenterm should use a BOUNDED channel (backpressure) for RPC stream send/recv in `zenterm-rpc`, matching the bounded-frame policy of PLT-003.
- Keep the drain-versus-abort close semantics explicit (`close_graceful` / `abort`).
