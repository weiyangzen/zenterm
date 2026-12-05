# pkg/wshutil/wshproxy.go
- source_path: `pkg/wshutil/wshproxy.go`
- source_hash: `9be0c787e72d0551e264aabd72d9e24a71f53e0846f7a7fed4d7514c4b2dd3cb`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
`WshRpcProxy` is a passive `AbstractRpcClient`: two channels (to-remote and from-remote) plus a peer-info label. The router registers it as a link for a transport-owned peer (domain-socket connection, stdio connserver, websocket). Router → peer frames go into `ToRemoteCh`, which a transport goroutine writes to the wire. Frames from the wire go into `FromRemoteCh`, which the router's link loop reads. The proxy itself does not parse frames.

## How
- `SendRpcMessage` is a non-blocking try-send that reports failure, and the router answers a failure by backlogging the frame. A recover guard turns a send on a closed channel (link torn down concurrently) into a logged panic rather than a crash — evidence: `pkg/wshutil/wshproxy.go:47`, `pkg/wshutil/wshproxy.go:54`
- Channel capacities default to 32 frames in each direction, so the proxy holds a bounded number of frames, not bytes — evidence: `pkg/wshutil/wshproxy.go:24`, `pkg/wshutil/wshproxy.go:30`
- `RecvRpcMessage` blocks and reports channel close as end of stream, and the router uses that signal to end the link — evidence: `pkg/wshutil/wshproxy.go:62`
- The peer-info label can change at runtime under a mutex (through the control `setpeerinfo`), but `GetPeerInfo` reads it without the lock — evidence: `pkg/wshutil/wshproxy.go:36`, `pkg/wshutil/wshproxy.go:41`

## Zenterm mapping
- `zenterm-rpc::link` uses a bounded `tokio::mpsc` pair per link, where `try_send` failure means backpressure. Closing is explicit through drop, so no panic recovery is needed. The peer label is the kernel-verified UID/PID from PEERCRED and cannot be changed by the peer.
