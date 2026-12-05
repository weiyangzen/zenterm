# pkg/remote/connparse/connparse.go
- source_path: `pkg/remote/connparse/connparse.go`
- source_hash: `86dce48b4f7450bda2fc2bd8d99ed0e8f175ac22831536d951815e5f1aef5137`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
Parses file-location URIs into `Connection{Scheme, Host, Path}`. Accepted forms:
- `wsh://host/path`
- the `//host/path` shorthand
- bare paths, which become `wsh://current/...`
- `/~...`, which means the local home
- `wsl://distro` hosts nested inside the wsh scheme
- other schemes such as `s3://bucket/key`

Helpers: `GetType`, `GetPathWithHost`, `GetFullURI`, `GetSchemeAndHost`. `ParseURIAndReplaceCurrentHost` swaps the `current` host for the connection name of the calling RPC context (empty means local). The package does no I/O, apart from reading the RPC handler from ctx. Consumers include wshfs, fsutil and the remote file RPC server.

## How
- Defaults: no scheme means `wsh`. A bare path gets host `current`, which is later resolved from the RPC context's `Conn`. Empty becomes `local`. evidence: `pkg/remote/connparse/connparse.go:134`, `pkg/remote/connparse/connparse.go:70`
- WSL host capture: a regex takes `wsl://<distro>` as the whole host, so the nested scheme separator does not split host from path. evidence: `pkg/remote/connparse/connparse.go:24`, `pkg/remote/connparse/connparse.go:124`
- A trailing slash is kept as path `/`, so directory intent survives parsing. evidence: `pkg/remote/connparse/connparse.go:116`
- Path fixups for wsh: `/~` is reduced to `~` (home-relative). A leading `/` is added unless the path is a Windows drive, relative (`./`, `../`, `.\`), `~`, or `..`. evidence: `pkg/remote/connparse/connparse.go:156`, `pkg/remote/connparse/connparse.go:158`
- Purely lexical: no `..` cleaning and no containment. The path is passed verbatim to the remote handler, which owns all safety checks. evidence: `pkg/remote/connparse/connparse.go:163`

## Zenterm mapping
- `zenterm-fs` parses a `VfsUri` into a typed enum `{Local, Ssh(HostSpec), Wsl(Distro)}` plus a `RemotePath`. Unknown schemes (S3 etc.) are rejected. A "current" host is resolved from the authenticated session, never from a string.
- Containment is enforced at the provider: canonicalize, check the root prefix, use O_NOFOLLOW and symlink-loop guards. The parser stays lexical but rejects NUL bytes and control characters.
