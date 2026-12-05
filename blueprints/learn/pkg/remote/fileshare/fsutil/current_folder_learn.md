# pkg/remote/fileshare/fsutil
- folder: `pkg/remote/fileshare/fsutil`
- depth: why

## What
Shared file-share helpers in a single file, `fsutil.go`:
- string parent-path computation;
- `CleanPathPrefix` for prefix (directory-less) stores;
- `ReadFileStream`, which consumes the streamed FileData protocol (info first, then entries or base64 chunks);
- `ReadStreamToFileData`, which buffers a whole stream.

It is the middle layer between fspath and the consumers (wshremote and the web handlers).

## How
- The first packet must carry the file info, and directory packets must not carry data; anything else is a protocol error. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:90`, `pkg/remote/fileshare/fsutil/fsutil.go:104`
- On early exit the producer channel is drained so senders never block. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:68`
- Prefix-key cleaning rejects `~`/`.`/`..` prefixes and collapses `..` without going above root. evidence: `pkg/remote/fileshare/fsutil/fsutil.go:47`

## Why
### Protocol-consumption helpers live apart from the RPC facade
- driver: the same stream protocol is read by several consumers (web download, the remote copy paths), not only wshfs.
- alternatives: put them in wshfs. Worse because consumers on the connserver side would link the client facade.
- tradeoff: there is a callback-heavy API (three callbacks).
- significance: protocol invariants (info first, no data in directory packets) are enforced in one place.
- level: I (likely because `ReadFileStream` validates packet ordering for any caller, `pkg/remote/fileshare/fsutil/fsutil.go:63`)

### Lexical path cleaning, not canonical
- driver: prefix stores such as S3 have no real directories or symlinks, so only lexical safety is possible.
- alternatives: realpath-based checks, which are impossible for object stores.
- tradeoff: the rules would be insufficient for real filesystems if reused there, and the `.` prefix rule also rejects dotfiles.
- significance: zenterm containment must be canonical (realpath plus O_NOFOLLOW), since all its providers are real filesystems.
- level: V (`pkg/remote/fileshare/fsutil/fsutil.go:39` "corrects paths for prefix filesystems (i.e. ones that don't have directories)")

## Zenterm mapping
- `zenterm-fs` streams with async readers and a typed directory stream, where drop means cancel. There is no base64 framing, and canonical containment is enforced in each provider.
