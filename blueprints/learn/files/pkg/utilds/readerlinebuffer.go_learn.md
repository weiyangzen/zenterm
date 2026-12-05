# pkg/utilds/readerlinebuffer.go
- source_path: `pkg/utilds/readerlinebuffer.go`
- source_hash: `8fdcfcd46aeaa391fe2c6f81ef7f5cc42cb304155fe41ccc975a8d9416852199`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Wraps one `io.Reader` in a line scanner and keeps a bounded tail (the last N lines) of everything read, plus a total line count and an optional per-line callback. It is pull-style: callers read line by line, or call ReadAll to consume to EOF. It predates the multi-reader variant. In this snapshot no non-test caller uses it (grep finds only its own constructor), so it is effectively legacy.

## How
- Capacity defaults to 1000 lines when a non-positive max is passed — evidence: `pkg/utilds/readerlinebuffer.go:21`
- Ring-like tail retention: once full, it drops the oldest slice element, while the total count keeps growing separately — evidence: `pkg/utilds/readerlinebuffer.go:80`, `pkg/utilds/readerlinebuffer.go:82`
- A done flag latches on EOF or a scanner error, and every later read returns EOF immediately — evidence: `pkg/utilds/readerlinebuffer.go:56`, `pkg/utilds/readerlinebuffer.go:67`
- Scanning happens outside the mutex because a single consumer is assumed; only updates to shared state are locked — evidence: `pkg/utilds/readerlinebuffer.go:60`, `pkg/utilds/readerlinebuffer.go:77`
- Snapshots return copies, so callers cannot mutate the internal tail — evidence: `pkg/utilds/readerlinebuffer.go:93`
- Limits: with the default scanner token limit, a very long line ends reading with an error. ReadAll also reads the callback field without taking the lock — evidence: `pkg/utilds/readerlinebuffer.go:30`, `pkg/utilds/readerlinebuffer.go:118`

## Zenterm mapping
- Merge into a single `LineTail` type in `zenterm-core` (see multireaderlinebuffer), backed by a `VecDeque<String>` with O(1) eviction. A separate single-reader variant is not needed.
- Use a byte-capped line reader that truncates over-long lines instead of failing on them.
