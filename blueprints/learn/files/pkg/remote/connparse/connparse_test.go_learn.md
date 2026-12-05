# pkg/remote/connparse/connparse_test.go
- source_path: `pkg/remote/connparse/connparse_test.go`
- source_hash: `c5397503f006669e5998d379a1b223c1c8f140f114fb2f97e7f85f6ab68f5ef1`
- disposition: harden_port → plt:zenterm-conn
- depth: what

## What
Table-style tests for `ParseURI`. Each case checks scheme, host, path and the round-tripped full URI. Coverage:
- `wsh://` with a remote host and a path
- the `//host` shorthand
- current-host bare paths, both Unix and Windows (`C:\…`)
- `/~` local-home shorthand
- `wsl://distro` nesting
- Windows absolute and relative paths
- `s3://bucket/key` and a bucket with no key

It pins the parser's lexical contract: when a leading slash is added, how trailing slashes are kept, and how home `~` is handled.

## Zenterm mapping
- The `zenterm-fs` `VfsUri` parser gets equivalent table tests for local, ssh and wsl forms plus trailing-slash handling. It drops the S3 cases (unsupported scheme, expected error) and adds negative cases for NUL bytes and control characters.
