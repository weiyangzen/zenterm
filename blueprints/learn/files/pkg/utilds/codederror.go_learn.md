# pkg/utilds/codederror.go
- source_path: `pkg/utilds/codederror.go`
- source_hash: `edba76d08c809615bbc83f1721fbfc3480bc1713979462aea39022620d7182b7`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Defines a small error wrapper that attaches a machine-readable string code, plus an optional finer-grained sub-code, to any error without changing its message. Callers can build one from a code, from a code plus sub-code, or with a printf-style shortcut. Anything further up the stack can then recover the code from an error chain, however deeply it is wrapped. The main consumer is the SSH client (`pkg/remote/sshclient.go`). It tags dial and proxy-jump failures so connection status and telemetry can sort them without string-matching the messages. This is a pure value type with no side effects and no locking.

## How
- Transparent wrapper: the error message is the inner error's message verbatim, and the wrapper exposes the standard unwrap hook, so `errors.Is`/`As` keep working through it — evidence: `pkg/utilds/codederror.go:20`, `pkg/utilds/codederror.go:24`
- Two-level taxonomy (Code + SubCode) instead of one enum. A coarse category such as dial failure can carry a precise reason without blowing up the code list — evidence: `pkg/utilds/codederror.go:14`
- Code extraction walks the whole chain via `errors.As`, so wrapping with `%w` at any later layer keeps the classification — evidence: `pkg/utilds/codederror.go:45`
- Nil-safe getters return an empty string for nil or uncoded errors, so callers branch on "" instead of doing a type check — evidence: `pkg/utilds/codederror.go:41`, `pkg/utilds/codederror.go:58`
- A convenience constructor formats and codes in one call; most coded sites use it — evidence: `pkg/utilds/codederror.go:66`
- Consumer pattern: the SSH client reads the code to decide how to report a connection error — evidence: `pkg/remote/sshclient.go:144`

## Zenterm mapping
- `zenterm-core` gets an idiomatic equivalent: a `thiserror` enum with stable `code()`/`sub_code()` accessors (`&'static str`) instead of free-form strings. This lets `zenterm-conn` classify `HostKeyMismatch`, `Dial`, `ProxyJumpDial` and `AuthFailed` deterministically.
- Hardening: a coded error that crosses the UDS RPC boundary carries only the code and a redacted message, never secrets or key paths, to satisfy the zero-secret-log audit gate.
