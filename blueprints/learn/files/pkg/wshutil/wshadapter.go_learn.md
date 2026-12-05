# pkg/wshutil/wshadapter.go
- source_path: `pkg/wshutil/wshadapter.go`
- source_hash: `0c78c3d7ccd6689fcad9c3977e7b54e3fa88c1a34b9011924e985581c335b3b3`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
A reflection-based dispatcher that connects a wire command name to a Go method on a `ServerImpl` struct. `serverImplAdapter` returns a handler closure. The closure looks up the command declaration in the global `WshCommandDeclMap` (generated from the `wshrpc` interface) and finds a method named `<Command>Command` by case-insensitive match. It re-decodes the generic JSON `data` into the declared argument types (one argument, or a `MultiArg` array). It then calls the method with the handler context, and turns the results into a single response (call type) or a goroutine that pumps a typed channel (response-stream type). Unknown or unimplemented commands get an error response.

## How
- Only commands in the declaration map can be dispatched. Unknown names are rejected before any method lookup, which limits the attack surface to the declared API — evidence: `pkg/wshutil/wshadapter.go:86`, `pkg/wshutil/wshadapter.go:88`
- Method resolution lowercases the method name and compares it to the command name plus "command". This is a linear scan of the method set on every call — evidence: `pkg/wshutil/wshadapter.go:21`, `pkg/wshutil/wshadapter.go:24`
- Arguments are decoded twice (generic JSON value → typed struct through `ReUnmarshal`). Multi-arg calls must match the declared arity exactly — evidence: `pkg/wshutil/wshadapter.go:67`, `pkg/wshutil/wshadapter.go:122`
- Calls with a return value: the last return value is treated as the error, and the response is sent once with done=true — evidence: `pkg/wshutil/wshadapter.go:31`, `pkg/wshutil/wshadapter.go:142`
- Response streams: the returned channel is read reflectively. The first `Error` field ends the stream, and a nil channel produces an immediate empty completion. A panic-guarded goroutine does the pumping, and the handler reports async (false) so the caller defers finalize — evidence: `pkg/wshutil/wshadapter.go:147`, `pkg/wshutil/wshadapter.go:162`, `pkg/wshutil/wshadapter.go:171`
- A fire-and-forget command with no implementation also sends an out-of-band `message` to help debugging, except for `message` itself, to avoid loops — evidence: `pkg/wshutil/wshadapter.go:93`

## Zenterm mapping
- `zenterm-rpc` replaces reflection with a statically generated `match` over a typed `Command` enum (serde-tagged), so dispatch is checked at compile time and allocation-light. The rule "only declared commands are reachable" becomes a type invariant.
- Per-command authorization (which route kinds may call which commands) is added at this dispatch point. Upstream has no such check.
