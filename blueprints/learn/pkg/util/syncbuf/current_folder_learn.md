# pkg/util/syncbuf
- folder: `pkg/util/syncbuf`
- depth: how

## What
Single-file package (`syncbuf.go`) providing a concurrency-safe growable byte buffer usable as an `io.Writer`, with an optional
background reader-copy constructor. Leaf package (stdlib only).

## How
- Mutex guards both writes and string snapshots — evidence: `pkg/util/syncbuf/syncbuf.go:13`
- Background `io.Copy` goroutine fills the buffer from a reader — evidence: `pkg/util/syncbuf/syncbuf.go:25`

## Zenterm mapping
- Replaced by `Arc<Mutex<Vec<u8>>>`/bounded ring buffer + tracked tokio task in `zenterm-core`.
