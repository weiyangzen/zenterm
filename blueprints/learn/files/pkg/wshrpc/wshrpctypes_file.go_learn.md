# pkg/wshrpc/wshrpctypes_file.go
- source_path: `pkg/wshrpc/wshrpctypes_file.go`
- source_hash: `a265146a386f3a493170a7f8ab8dcab4e7b588b2bf839be128487b5ed4185856`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
File-operation slice of the RPC surface. `WshRpcFileInterface` holds URI-addressed operations implemented by wavesrv (mkdir, create, delete, append, write, read, move, copy, info, list, join, list-stream, stream). `WshRpcRemoteFileInterface` holds path-addressed operations executed by the wsh server on a specific connection (remote stream, copy, list entries, info, multi-info, touch, move, delete, write, join, mkdir). Data types: `FileData` (info + base64 body + optional offset window), `FileInfo` (path, dir, size, mode, mtime, mime, readonly), `FileOpts` (max size, circular, ijson, truncate, append), copy options (overwrite, recursive, merge, timeout), and stream request types with byte ranges and flow-control `StreamMeta`. Dangerous ops: write, delete (recursive), move, copy with overwrite/merge.

## How
- Two-tier design: wavesrv-level commands take URIs and fan out; remote-level commands take plain paths and run on the target host — evidence: `pkg/wshrpc/wshrpctypes_file.go:14`
- Remote write takes a full `FileData` body in one message, so file size is bounded only by frame size — evidence: `pkg/wshrpc/wshrpctypes_file.go:39`
- Offset-window `At` turns read/write into ReadAt/WriteAt; `Size` is only honoured for reads — evidence: `pkg/wshrpc/wshrpctypes_file.go:53`
- Paths may contain `~` and are "cleaned" but there is no root/jail field, so containment is entirely the implementer's job — evidence: `pkg/wshrpc/wshrpctypes_file.go:57`
- Delete carries a recursive flag from the caller with no confirmation token — evidence: `pkg/wshrpc/wshrpctypes_file.go:112`
- Large transfers use stream commands with explicit `StreamMeta` receive window rather than one big payload — evidence: `pkg/wshrpc/wshrpctypes_file.go:136`
- Listing is paginated with offset/limit options — evidence: `pkg/wshrpc/wshrpctypes_file.go:92`

## Zenterm mapping
- `zenterm-rpc` file commands carry a VFS root handle (from `zenterm-cwd`/VFS) plus a relative path; the VFS rejects `..` and symlink escapes (`openat`/`O_NOFOLLOW` style) before touching disk.
- Writes go through chunked streams with a per-request byte cap; single-frame writes limited to the frame max.
- Recursive delete/overwrite require an explicit capability tag and are never reachable from untrusted (non-UID-matched) peers.
