# pkg/remote/sshagent_unix_test.go
- source_path: `pkg/remote/sshagent_unix_test.go`
- source_hash: `0cea2ebda660f852b5e973db598a8d7e307ff9ea26c107c49d7cb839a1e6dfe8`
- disposition: harden_port → plt:zenterm-conn
- depth: what

## What
A single non-Windows test, `TestDialIdentityAgentUnix`. It listens on a Unix socket in `t.TempDir()`, accepts one connection in a goroutine, and checks that `dialIdentityAgent` connects successfully. It covers only the happy path: no agent protocol, no missing-socket case, no permission case.

## Zenterm mapping
- The `zenterm-conn` agent-dial tests keep the tempdir-socket happy path. They add negative cases: a socket owned by another uid is refused, a missing socket fails fast, and the connect-timeout bound holds. They also assert that forwarding stays disabled unless configured.
