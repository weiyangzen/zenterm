# pkg/remote/fileshare
- folder: `pkg/remote/fileshare`
- depth: why

## What
A grouping folder with no direct files. It holds three subpackages that together form the remote file-access stack:
- `fspath`: forward-slash path helpers, stdlib only.
- `fsutil`: parent-path, prefix-key cleaning and streamed-FileData consumption helpers; depends on connparse and fspath.
- `wshfs`: the client-side file-system facade that turns each operation into a wsh RPC routed to `conn:<host>`.

Consumers: the main server (initializes `wshfs.RpcClient`), the wsh connserver, wshserver RPCs, web file handlers, and the remote file implementation in wshremote.

## How
- `fspath` is the leaf: it imports only `path` and `strings`. evidence: `pkg/remote/fileshare/fspath/fspath.go:3`
- `fsutil` sits in the middle: it depends on connparse and fspath but not on wshfs. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:11`, `pkg/remote/fileshare/fsutil/fsutil.go:12`
- `wshfs` is the top: it depends on connparse and wshclient and owns the global RPC client injected by the process. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:15`, `pkg/remote/fileshare/wshfs/wshfs.go:31`
- Path parsing and routing are shared by all operations through connparse. evidence: `pkg/remote/fileshare/wshfs/wshfs.go:36`

## Why
### Layered leaf → helper → facade split
- driver: the remote connserver needs path and stream helpers without the client facade, and the facade needs a single place to route RPCs.
- alternatives: one `fileshare` package. Worse because connserver would link the client RPC wiring, and the code would risk import cycles with wshremote.
- tradeoff: three tiny packages, and the folder itself is empty.
- significance: dependencies point one way (`wshfs` → `fsutil` → `fspath`), so the lower layers are reusable on both ends of the wire.
- level: I (likely because the import lists at the cited lines form a strict chain with no back-edges)

### Remnant of a multi-backend design
- driver: fileshare once fronted several backends (S3, wavefile, wsh). Only the wsh facade remains.
- alternatives: collapse into wshfs. That would be cleaner now, but it means churn across consumers.
- tradeoff: some helpers exist only for backends that are gone (`CleanPathPrefix` for directory-less stores), and connparse still tests `s3://`.
- significance: zenterm starts from a single provider trait and does not carry speculative backends.
- level: I (likely because `CleanPathPrefix` documents "prefix filesystems (i.e. ones that don't have directories)" at `pkg/remote/fileshare/fsutil/fsutil.go:39` and S3 parse tests remain at `pkg/remote/connparse/connparse_test.go:419`)

## Zenterm mapping
- `zenterm-fs`: a `VfsProvider` trait (`stat`, `read_dir`, `read_file`, `write_file`, `rename`, `remove`, `mkdir`, `watch`, `realpath`) with Local, Sftp and Wsl providers.
- Every provider enforces canonical-path containment, O_NOFOLLOW and symlink-loop guards, atomic temp+fsync+rename writes and trash-first remove. There is no remote helper binary and no TCP.
