# pkg/remote/sshagent_windows_test.go
- source_path: `pkg/remote/sshagent_windows_test.go`
- source_hash: `53026a7dd99850ba1969b1ea79001c455cb55da6ba07d60f8228fad39915d5e5`
- disposition: harden_port → plt:zenterm-conn
- depth: what

## What
A single Windows-only test, `TestDialIdentityAgentWindowsTimeout`. It dials a pipe name that does not exist and expects an error within a 3s window, which checks that the 500ms dial timeout keeps connection setup bounded. If the pipe unexpectedly exists, the test is skipped.

## Zenterm mapping
- A `zenterm-conn` Windows named-pipe agent test asserts that the bounded-timeout failure happens on a missing pipe. It runs only on Windows CI targets.
