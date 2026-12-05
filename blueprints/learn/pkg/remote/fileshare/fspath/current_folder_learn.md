# pkg/remote/fileshare/fspath
- folder: `pkg/remote/fileshare/fspath`
- depth: why

## What
Host-OS-independent forward-slash path helpers. `fspath.go` provides `Separator`, `Dir`, `Base`, `Join`, `FirstLevelDir` and `ToSlash`. `fspath_test.go` checks `Base` across Windows and POSIX inputs. Consumers include fsutil, wshremote file code and web handlers.

## How
- Backslashes are normalized to `/` before any stdlib `path` call. evidence: `pkg/remote/fileshare/fspath/fspath.go:35`
- `Join` cleans the result lexically through `path.Join`. evidence: `pkg/remote/fileshare/fspath/fspath.go:22`
- The test pins equivalence between Windows and POSIX inputs. evidence: `pkg/remote/fileshare/fspath/fspath_test.go:10`

## Why
### Use `path` (always `/`), not `path/filepath` (host separator)
- driver: remote paths are POSIX even when the client runs on Windows, and `filepath` would apply Windows rules to remote Linux paths.
- alternatives: `filepath`. Worse because a Windows client would mangle remote paths.
- tradeoff: rewriting backslashes is lossy for POSIX filenames that contain `\`.
- significance: path semantics must follow the target filesystem, not the client OS. Zenterm encodes this in a typed `RemotePath`.
- level: I (likely because every helper wraps `pathpkg` after `ToSlash`, `pkg/remote/fileshare/fspath/fspath.go:13`)

### A dependency-free leaf package
- driver: needed by both connserver and the server, with no import cycles.
- alternatives: put the helpers in fsutil. Worse because fsutil depends on wshrpc and connparse.
- tradeoff: a tiny package.
- significance: the lowest layer of the fileshare chain.
- level: I (likely because its imports are stdlib only, `pkg/remote/fileshare/fspath/fspath.go:3`)

## Zenterm mapping
- `zenterm-fs::path::RemotePath` (POSIX byte paths) and `PathBuf` for local. Conversion is explicit at the boundary, there is no lexical `..` resolution, and containment is checked after realpath.
