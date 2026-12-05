# pkg/wavejwt
- folder: `pkg/wavejwt`
- depth: why

## What
Single file `wavejwt.go`: Ed25519 JWT sign/verify with a process-global key pair and Wave-specific claims (route id, block id, conn, job id, router/procroute flags). wavesrv signs; `wsh` connservers and job managers receive only the public key and verify. Tokens authenticate RPC peers on the UDS and over SSH-forwarded sockets, where the HTTP auth key does not apply.

## How
- Asymmetric scheme: verifiers get the public key only, so remote hosts cannot mint tokens — evidence: `pkg/wavejwt/wavejwt.go:56`
- Algorithm pinned to EdDSA during parse — evidence: `pkg/wavejwt/wavejwt.go:100`
- Default 1-year expiry — evidence: `pkg/wavejwt/wavejwt.go:133`
- Keypair generated and persisted base64 in the SQLite main-server record — evidence: `pkg/wcore/wcore.go:183`

## Why
### Asymmetric signed tokens for out-of-process peers
- driver: remote connservers and job managers must verify that a caller was authorized by the main server without holding a signing secret themselves.
- alternatives: shared HMAC secret — every remote host could forge tokens; per-connection random secrets — no offline verification for job managers that outlive connections.
- tradeoff: long-lived bearer tokens in shell env (`WAVETERM_JWT`) with no revocation.
- significance: zenterm's local wsh uses PEERCRED; remote trust rides the `russh` channel (strict known_hosts) so a token is at most a short-lived capability.
- level: I (likely because only the main server calls `SetPrivateKey`, `pkg/wcore/wcore.go:208`, while remotes call `SetPublicKey`, `cmd/wsh/cmd/wshcmd-connserver.go:257`)

### Separate package from the RPC layer
- driver: `wshutil` (router), `jobmanager`, and `wcore` all need it; keeping crypto in a leaf avoids cycles and keeps the key handling auditable.
- alternatives: inline into `wshutil` — jobmanager would import the whole router.
- tradeoff: process-global mutable keys.
- significance: zenterm keeps signing keys in `zenterm-secrets` (OS Keychain), with `zenterm-rpc` receiving a handle, not raw bytes.
- level: I (likely because of the multiple importers listed via `pkg/wshutil/wshutil.go:236` and `pkg/jobmanager/mainserverconn.go:72`)

## Zenterm mapping
- `plt:zenterm-rpc` drops JWT for local peers. If remote capabilities need signatures: Ed25519, pinned alg, minutes-scale TTL, private key in OS Keychain via `plt:zenterm-secrets`, not plaintext in SQLite.
