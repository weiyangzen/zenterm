# pkg/wshutil/wshrpc.go
- source_path: `pkg/wshutil/wshrpc.go`
- source_hash: `7f22da76991d87d02978a24eda4105a2bb819c756c61da6eae168fc9802c699a`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
The RPC endpoint engine. `WshRpc` is a duplex endpoint built on an input channel and an output channel of JSON frames. It is transport-agnostic: the adapters in `wshrpcio.go` / `wshutil.go` connect it to sockets, pty OSC, or stdio. It defines the wire envelope `RpcMessage` (command, reqid, resid, timeout, route, source, cont, cancel, error, datatype, data) and its validity rules. It also implements both sides of the protocol. The client side uses `SendCommand` (fire and forget), `SendRpcRequest` (one response) and `SendComplexRequest` (streaming), with an `RpcRequestHandler` per request. The server side dispatches each request to the reflective `ServerImpl` with an `RpcResponseHandler`. It also hosts the endpoint's `EventListener` and the `streamclient.Broker`, which handles `streamdata` / `streamdataack` in-line. `WshRpc` satisfies `AbstractRpcClient`, so the router can register it as a link. Context helpers expose the handler, source and ingress link to command implementations, and those values are what the control plane's authentication uses.

## How
- Each endpoint has one event loop (`runServer`) that selects on input frames and request-timeout notices. Responses are delivered in-loop to per-request channels. Each incoming request is handled in its own goroutine, and there is no limit on concurrent handlers — evidence: `pkg/wshutil/wshrpc.go:393`, `pkg/wshutil/wshrpc.go:434`
- Stream data and acks bypass the goroutine fan-out and go synchronously to the stream broker, because broker enqueue never blocks — evidence: `pkg/wshutil/wshrpc.go:422`
- Timeouts: the client side defaults to 5 s, uses a context deadline, and a watcher goroutine posts the reqid to `CtxDoneCh`, which fails the rpc with `EC-TIME`. The server side takes its handler deadline from the peer-supplied `Timeout`, with no upper limit — evidence: `pkg/wshutil/wshrpc.go:28`, `pkg/wshutil/wshrpc.go:334`, `pkg/wshutil/wshrpc.go:405`
- Slow-consumer policy on responses: try a non-blocking send to the 32-slot response channel, then wait up to 1 s with rate-limited logging, then fail the rpc instead of stalling the loop — evidence: `pkg/wshutil/wshrpc.go:852`, `pkg/wshutil/wshrpc.go:873`
- Cancellation is cooperative. A `cancel` frame only sets a flag on the response handler, and command implementations poll it through `GetIsCanceledFromContext` — evidence: `pkg/wshutil/wshrpc.go:415`, `pkg/wshutil/wshrpc.go:274`
- Exactly-once completion: an atomic `done` flag rejects further responses. `Finalize` always unregisters the handler, and an async handler is finalized only when its context ends — evidence: `pkg/wshutil/wshrpc.go:685`, `pkg/wshutil/wshrpc.go:747`, `pkg/wshutil/wshrpc.go:364`
- Shutdown: closing the input channel ends the loop, which closes the output channel, marks the server done, closes `CtxDoneCh`, and drains input. New requests are then refused — evidence: `pkg/wshutil/wshrpc.go:384`, `pkg/wshutil/wshrpc.go:817`
- Log redaction risk: with `Debug` set, every received frame is logged verbatim, including any secrets in `data` — evidence: `pkg/wshutil/wshrpc.go:399`

## Zenterm mapping
- `zenterm-rpc::endpoint` keeps the envelope semantics (reqid/resid/cont/cancel, exactly-once completion, a single-loop client side) as a typed Rust enum instead of a validated bag of optional fields, which makes the `Validate` invariants unrepresentable to break.
- Hardening: the server clamps peer-supplied timeouts to a maximum, concurrent handlers per link sit behind a semaphore, and frames are length-prefixed and capped at a fixed size before decode. Debug logging prints only command and route, and payloads that carry secrets use `secrecy::SecretString`, which never formats.
- Over a `0600` UDS with PEERCRED, the ingress link identity passed to handlers comes from the kernel credential, not from a JWT claim.
