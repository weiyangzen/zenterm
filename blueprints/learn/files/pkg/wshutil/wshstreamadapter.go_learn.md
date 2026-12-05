# pkg/wshutil/wshstreamadapter.go
- source_path: `pkg/wshutil/wshstreamadapter.go`
- source_hash: `8b18c579befada13810713ba69fc9decaeb875851e65f2760756bc8380771239`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
A tiny adapter that gives `streamclient.Broker` an outbound transport without importing `wshutil`, which avoids an import cycle. `WshRpcStreamClientAdapter` wraps a `WshRpc`. Its two methods send stream data and stream acks as fire-and-forget commands (`streamdata`, `streamdataack`) along the caller's route options. `MakeWshRpcWithChannels` builds one per endpoint for that endpoint's broker.

## How
- Both methods use `SendCommand` (no reqid, no response), so flow control lives entirely in the broker's seq/ack window, not in RPC responses — evidence: `pkg/wshutil/wshstreamadapter.go:14`, `pkg/wshutil/wshstreamadapter.go:18`
- The dependency is inverted: the broker depends on an interface, and wshutil supplies the implementation. The construction site is `pkg/wshutil/wshrpc.go:236` — evidence: `pkg/wshutil/wshstreamadapter.go:22`
- Inbound stream frames bypass the per-request goroutine fan-out in the endpoint loop, which preserves ordering per stream — evidence: `pkg/wshutil/wshrpc.go:424`

## Zenterm mapping
- `zenterm-rpc::stream` keeps the "data and ack are one-way frames, window in the broker" design behind a `StreamSink` trait. The window and the maximum chunk size are bounded and validated on receipt.
