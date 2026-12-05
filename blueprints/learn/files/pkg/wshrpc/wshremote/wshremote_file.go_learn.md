# pkg/wshrpc/wshremote/wshremote_file.go
- source_path: `pkg/wshrpc/wshremote/wshremote_file.go`
- source_hash: `0fb814dd23f6d8819e3e942d2b17b6056e07f136109032b37412dbafafb2d9cc`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Filesystem RPC handlers executed by wsh on the target host: copy (same-host or pulled from another connection via a stream), list entries (chunked, streaming response), file info / multi-info / join, touch, move (same host only), mkdir, write (base64 payload with truncate/append/offset), stream-read (with byte range, via `streamclient.Writer`), and delete (optionally recursive). Helpers convert `fs.FileInfo` to `wshrpc.FileInfo` (mime detection, `~`-relative paths) and probe writability by creating a temp file.
Inputs are connection URIs or paths from the RPC peer; there is no root/jail — any path the wsh user can reach is in scope.
Risks: symlinks are followed everywhere; size cap applies to copy only; the "Safe" home-expansion helper turns traversal errors into the empty path (process cwd).

## How
- Path normalization is `~` expansion + `filepath.Clean`; `ExpandHomeDir` rejects `~/..` escapes but passes absolute paths through untouched, so it is not a confinement boundary — evidence: `pkg/wavebase/wavebase.go:151`, `pkg/wavebase/wavebase.go:160`
- `ExpandHomeDirSafe` discards that error and returns "", which `Clean` maps to "."; touch/mkdir/move/copy/info use the Safe variant, while write/stream/delete/list use the checked one — evidence: `pkg/wavebase/wavebase.go:166`, `pkg/wshrpc/wshremote/wshremote_file.go:419`, `pkg/wshrpc/wshremote/wshremote_file.go:640`
- All stat/open calls follow symlinks (`os.Stat`, `os.OpenFile` without no-follow); destination-exists checks and the subsequent open are separate syscalls (TOCTOU) — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:41`, `pkg/wshrpc/wshremote/wshremote_file.go:165`
- Copy enforces `RemoteFileTransferSizeLimit` (32 MiB) from the source's stat/reported size, but the streamed pull path then `io.Copy`s without a byte cap, trusting the remote's size claim — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:31`, `pkg/wshrpc/wshremote/wshremote_file.go:156`, `pkg/wshrpc/wshremote/wshremote_file.go:189`
- Cross-host copy pulls through a stream reader with a 256 KiB window; a goroutine closes the reader on timeout so the copy unblocks — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:175`, `pkg/wshrpc/wshremote/wshremote_file.go:178`
- Write decodes the full base64 payload into memory with no size limit and accepts a caller-supplied create mode; offset beyond EOF is rejected — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:501`, `pkg/wshrpc/wshremote/wshremote_file.go:504`, `pkg/wshrpc/wshremote/wshremote_file.go:521`
- Recursive listing is globally disabled by a flag; flat listing reads the whole directory then streams `DirChunkSize` (128) entries per response, so `MaxDirSize` only bounds the disabled walk path — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:33`, `pkg/wshrpc/wshremote/wshremote_file.go:248`, `pkg/wshrpc/wshremote/wshremote_file.go:267`
- Delete with `Recursive` is an unconditional `RemoveAll` on the cleaned path; a non-recursive failure on a directory returns a sentinel asking for recursion — evidence: `pkg/wshrpc/wshremote/wshremote_file.go:647`, `pkg/wshrpc/wshremote/wshremote_file.go:658`

## Zenterm mapping
- Zenterm's unified VFS (`PLT-006`) resolves every path against an explicit root using `openat2(RESOLVE_BENEATH|RESOLVE_NO_SYMLINKS)` on Linux / component-wise `O_NOFOLLOW` walk on macOS; `../` and symlink escapes are rejected, not normalized.
- Traversal errors are hard errors (no "safe" fallback to cwd); create modes clamped (`0600`/`0644` max, no setuid).
- Byte caps enforced on the stream itself (counting reader), not on the peer's claimed size; write payloads bounded by the frame limit and chunked.
- Recursive delete requires an explicit confirm token and refuses `$HOME`, `/`, and the VFS root.
