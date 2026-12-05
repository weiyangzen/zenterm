# pkg/remote/fileshare/fspath/fspath.go
- source_path: `pkg/remote/fileshare/fspath/fspath.go`
- source_hash: `b2163c73cf8f79cdced9e39c340082801f23102fcbaf6562a7a20ddd4d2d33d4`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
Forward-slash path helpers for remote/URI paths, independent of the host OS: `Separator`, `Dir`, `Base`, `Join`, `FirstLevelDir` and `ToSlash`. It is a leaf package (stdlib only). fsutil, wshremote and the web handlers use it so that a Windows-hosted client still handles POSIX-style remote paths consistently.

## How
- Normalize first: every backslash is rewritten to `/` before `path.Dir`/`path.Base`, so `D:\a\b.tar` and `D:/a/b.tar` behave the same. evidence: `pkg/remote/fileshare/fspath/fspath.go:35`, `pkg/remote/fileshare/fspath/fspath.go:13`
- `Join` uses `path.Join`, which also lexically cleans `.` and `..`, then re-normalizes the slashes. evidence: `pkg/remote/fileshare/fspath/fspath.go:21`
- `FirstLevelDir` splits on the first `/` and reports whether the path has more than one level (used for prefix-style listings). evidence: `pkg/remote/fileshare/fspath/fspath.go:27`
- Lossy on POSIX: a backslash is a legal filename character on Unix remotes, but here it is treated as a separator. evidence: `pkg/remote/fileshare/fspath/fspath.go:36`

## Zenterm mapping
- `zenterm-fs` uses a typed `RemotePath` (POSIX bytes, no backslash rewrite) for ssh/wsl, and `PathBuf` for local. Conversion happens only at the Windows-host boundary. Joins never resolve `..` lexically; containment is checked after canonicalization.
