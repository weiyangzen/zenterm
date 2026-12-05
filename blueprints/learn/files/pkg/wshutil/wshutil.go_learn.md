# pkg/wshutil/wshutil.go
- source_path: `pkg/wshutil/wshutil.go`
- source_hash: `8b7cc072f2b4c5a537251b20ab5f5804c03a63ecffaddb30a9aa765285efa2b0`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
The glue between `WshRpc` and the router on one side and concrete transports and identities on the other. It holds:
- wire constants: OSC 23198 (program → terminal) and OSC 23199 (terminal → program), and the encoder that wraps a JSON frame in a terminal OSC sequence.
- client setups: a packet-line client over stdin/stdout, a connection client over `net.Conn`, and a "domain socket" client that tries TCP first and falls back to unix.
- server setups: an accept loop that registers each socket connection as an untrusted router link, and a stdio handler that registers its peer as a trusted router.
- JWT helpers: build a client token from an RpcContext, validate one into an RpcContext, and parse one unverified (client side only).
- misc: process shutdown, remote info (`GetInfo`), rc-file install.
Side effects: `os.Exit` on shutdown, log lines, and filesystem writes for rc files.

## How
- OSC framing: a frame with no control bytes is copied verbatim between the `ESC ] 23198 ;` prefix and BEL. Otherwise control bytes are rewritten as JSON unicode escapes, so no ESC, BEL or ST can terminate the sequence early. The encoder rejects payloads over 64 MiB — evidence: `pkg/wshutil/wshutil.go:78`, `pkg/wshutil/wshutil.go:89`, `pkg/wshutil/wshutil.go:103`
- Socket server: every accepted connection becomes a proxy registered as an untrusted link, so trust comes only from a later control-route authentication. No peer credential is checked at accept — evidence: `pkg/wshutil/wshutil.go:261`, `pkg/wshutil/wshutil.go:355`
- Stdio peers (for example a connserver launched over SSH) are registered as trusted routers outright, because the transport itself is taken as the proof — evidence: `pkg/wshutil/wshutil.go:282`
- Client dial tries TCP first, resolving the socket path string as a TCP address, then unix. The path must be absolute after home expansion and symlink resolution — evidence: `pkg/wshutil/wshutil.go:194`, `pkg/wshutil/wshutil.go:197`
- JWT claims mirror the RpcContext (sock, routeid, procroute, blockid, conn, router). Dev mode panics on a contradictory router/routeid combination. Server-side validation goes through `wavejwt.ValidateAndExtract`, and the unverified parse is restricted to client-side socket discovery — evidence: `pkg/wshutil/wshutil.go:219`, `pkg/wshutil/wshutil.go:250`, `pkg/wshutil/wshutil.go:359`
- Inbound line framing (via `utilfn.StreamToLines`) drops lines longer than 64 MiB, but the packet-line client path uses an unbounded `bufio.ReadBytes` — evidence: `pkg/wshutil/wshutil.go:142`, `pkg/wshutil/wshutil.go:174`
- Teardown order on socket EOF: close the conn, close both proxy channels, then unregister the link id, which was published through an atomic so the reader goroutine can see it — evidence: `pkg/wshutil/wshutil.go:344`

## Zenterm mapping
- `zenterm-rpc::transport` keeps the in-band terminal OSC channel (strict escaping, capped size). The TCP-first dial is dropped: there is zero TCP, so a UDS path is never parsed as host:port. The listener is a `0600` UDS in a `0700` directory, with `LOCAL_PEERCRED` / `SO_PEERCRED` UID checked at accept, before a link exists.
- All transports share one bounded, length-prefixed decoder with a small default frame cap (MiB scale, not 64 MiB). Large payloads go through the stream broker.
- Unverified JWT parsing is dropped. Stdio router trust is granted only after the russh channel's strict known_hosts check.
