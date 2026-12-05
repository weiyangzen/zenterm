# pkg/remote/fileshare/fspath/fspath_test.go
- source_path: `pkg/remote/fileshare/fspath/fspath_test.go`
- source_hash: `6d81db18994bf9f44d49515e8bb3292824c94f63206700dc98d8a68e754692f2`
- disposition: harden_port → plt:zenterm-conn
- depth: what

## What
A single table test, `TestBase`. It checks that `Base` returns the last element for a Windows backslash path, a Windows forward-slash path, a POSIX absolute path and a bare filename. It pins the backslash-to-slash normalization contract and nothing else: no Dir, Join or FirstLevelDir coverage.

## Zenterm mapping
- `zenterm-fs` `RemotePath` tests cover base/parent/join, plus the inverse case: a backslash inside a POSIX filename must be kept, not split.
