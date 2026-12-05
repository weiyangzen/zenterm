# pkg/remote/fileshare/fsutil/fsutil.go
- source_path: `pkg/remote/fileshare/fsutil/fsutil.go`
- source_hash: `3797cdc33e1d2dff248df09389790f82e886c8e0a9bd08c690655e6fe218b315`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
Shared helpers for file-share backends:
- `GetParentPath` / `GetParentPathString`: string-level parent computation on a `host/path`.
- `CleanPathPrefix`: normalizes keys for prefix (directory-less) stores.
- `ReadFileStream`: consumes the streamed `FileData` RPC protocol. The first packet carries the FileInfo; after that come either directory-entry batches or base64 data chunks.
- `ReadStreamToFileData`: buffers a whole stream into a single `FileData`.

Depends on connparse, fspath and wshrpc. Risk: `ReadStreamToFileData` holds the whole file in memory.

## How
- Parent of `""` or `/` is empty. One trailing slash is stripped, and the result keeps the trailing slash. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:22`, `pkg/remote/fileshare/fsutil/fsutil.go:36`
- Prefix keys: a leading `~`/`.`/`..` is rejected, then `..` is collapsed but never above root and `.` is dropped. The plain `.` prefix check also rejects keys such as `.env`. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:47`, `pkg/remote/fileshare/fsutil/fsutil.go:51`
- Strict stream protocol: the first packet must carry Info, or it is a protocol error. Directory packets must not carry data. Empty packets are skipped. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:90`, `pkg/remote/fileshare/fsutil/fsutil.go:104`
- Channel hygiene: on any early return (error or ctx cancel) the deferred `DrainChannelSafe` empties the producer channel so the sender does not block. Drain is skipped only on a clean close. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:68`, `pkg/remote/fileshare/fsutil/fsutil.go:80`
- Data chunks are decoded through a streaming base64 decoder and passed to the callback as an `io.Reader`. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:114`

## Zenterm mapping
- `zenterm-fs` streams raw bytes through async readers (SFTP read with a bounded window), with no base64 framing. Directory listing is a typed `Stream<DirEntry>`. Dropping the stream cancels the producer, which replaces the manual drain.
- Path safety is canonical, not lexical: realpath, then a root-prefix check, then O_NOFOLLOW opens. There are no prefix-store helpers, since zenterm has no S3-like backends.
