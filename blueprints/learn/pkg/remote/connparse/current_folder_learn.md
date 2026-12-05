# pkg/remote/connparse
- folder: `pkg/remote/connparse`
- depth: why

## What
A pure URI parser for file locations. `connparse.go` turns `wsh://host/path`, the `//host/path` shorthand, bare paths (meaning `current`), `/~` (local home), `wsl://distro`, and other schemes into `Connection{Scheme, Host, Path}`, and can resolve `current` from the RPC context. `connparse_test.go` holds the table tests that pin the lexical contract. Consumers: wshfs, fsutil, wshremote file handlers, web handlers.

## How
- Lexical only: there is no filesystem or network access. The only context use is reading the RPC handler's connection name. evidence: `pkg/remote/connparse/connparse.go:85`
- The default scheme is `wsh`, and a bare path means "the connection of the caller". evidence: `pkg/remote/connparse/connparse.go:134`, `pkg/remote/connparse/connparse.go:143`
- WSL is special-cased so that the nested `wsl://` stays inside the host. evidence: `pkg/remote/connparse/connparse.go:124`
- Tests cover wsh, shorthand, Windows, WSL and S3 forms. evidence: `pkg/remote/connparse/connparse_test.go:9`, `pkg/remote/connparse/connparse_test.go:419`

## Why
### A standalone parser package with minimal dependencies
- driver: both sides of the wire need it: the local server (wshfs, web) and the remote connserver (wshremote).
- alternatives: parse inside each consumer. Worse because it brings inconsistent edge cases (trailing slash, `~`, Windows drives).
- tradeoff: the package still imports wshrpc/wshutil for the `current` host resolution, so it is not entirely leaf.
- significance: one canonical grammar for resource names. In zenterm the typed `VfsUri` plays this role.
- level: I (likely because the importers listed above span main-server and connserver code paths)

### `current` as a late-bound host
- driver: `wsh` commands typed inside a remote shell should mean "this machine" without knowing the connection name.
- alternatives: require an explicit host. Worse for shell UX inside remote panes.
- tradeoff: the meaning depends on the RPC context, which is implicit authority.
- significance: resolution must come from authenticated session context, never from user input. Zenterm binds it to the PEERCRED-verified pane session.
- level: I (likely because `ParseURIAndReplaceCurrentHost` takes the host from the RPC handler, `pkg/remote/connparse/connparse.go:70`)

## Zenterm mapping
- `zenterm-fs::uri`: a typed enum `{Local, Ssh(HostSpec), Wsl(Distro)}` plus `RemotePath`. Unsupported schemes such as S3 are rejected, and NUL and control characters are rejected. Containment is enforced at the provider, not the parser.
