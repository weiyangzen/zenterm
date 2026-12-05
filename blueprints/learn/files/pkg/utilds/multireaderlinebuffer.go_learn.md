# pkg/utilds/multireaderlinebuffer.go
- source_path: `pkg/utilds/multireaderlinebuffer.go`
- source_hash: `6aa03466b2995bc3f9710d7ee0b2d93e1354b416dadfcca20406449453e4d75b`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
A bounded log buffer of the last N lines. Several readers can feed it at once (for example a child process's stdout and stderr), or callers can push lines directly with AddLine; a synchronous callback fires for each line. The tsunami and builder controllers use it to capture subprocess output for display (`pkg/blockcontroller/tsunamicontroller.go:328`, `pkg/buildercontroller/buildercontroller.go:172`). It does no I/O of its own beyond scanning the readers it is given.

## How
- Capacity defaults to 1000 lines and the oldest line is dropped on overflow; the total-lines counter survives eviction — evidence: `pkg/utilds/multireaderlinebuffer.go:19`, `pkg/utilds/multireaderlinebuffer.go:67`
- Each ReadAll call creates its own scanner, so several goroutines can each pump a different reader into the same buffer — evidence: `pkg/utilds/multireaderlinebuffer.go:38`
- Documented callback contract: synchronous, in order, and at most one running at a time, because it runs under the buffer lock — evidence: `pkg/utilds/multireaderlinebuffer.go:29`, `pkg/utilds/multireaderlinebuffer.go:48`
- Append and callback take the lock separately. Lines from two readers interleave line by line: no line is ever torn, but order across streams is best-effort — evidence: `pkg/utilds/multireaderlinebuffer.go:42`, `pkg/utilds/multireaderlinebuffer.go:43`
- Risk: the callback runs while the lock is held, so a callback that calls GetLines would deadlock, and a slow callback holds up the producers — evidence: `pkg/utilds/multireaderlinebuffer.go:51`
- The snapshot getters copy the tail — evidence: `pkg/utilds/multireaderlinebuffer.go:78`

## Zenterm mapping
- `zenterm-core::LineTail`: a `Mutex<VecDeque<String>>` plus a total counter. Per-stream reader tasks feed one consumer task through a channel, and the callback runs on that task outside the data lock, which removes the re-entrancy deadlock.
- Use it for diagnostics from durable jobs and helper processes (`zenterm-durable-job`), not for terminal scrollback, which `zenterm-vt` owns.
