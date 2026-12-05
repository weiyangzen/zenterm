# pkg/wavejwt/wavejwt.go
- source_path: `pkg/wavejwt/wavejwt.go`
- source_hash: `2c86c3385c7fc12a2bf2679c5b3a322e81ea17f70e0613213548ecb6c4956e9a`
- disposition: harden_port → plt:zenterm-rpc
- depth: how

## What
Ed25519 JWT signing/verification used to authenticate RPC peers that are NOT on loopback HTTP: `wsh` processes in shells, remote connservers, and job managers. Process-global key pair guarded by a mutex; `Sign` fills issuer `waveterm`, `iat`, and a 1-year `exp` by default; `ValidateAndExtract` pins the algorithm to EdDSA and returns custom claims (`sock`, `routeid`, `procroute`, `blockid`, `jobid`, `conn`, `router`, `mainserver`). Keys are generated once by wavesrv (`pkg/wcore/wcore.go:183`) and persisted base64 in the SQLite `MainServer` object (plaintext private key in the DB); the public key is shipped to remotes/job managers which can verify but not sign. Tokens are passed to shells via the `WAVETERM_JWT` env var.
Risks: 1-year expiry with no revocation list; private key at rest in the object DB without Keychain protection; claims are capabilities (routeid/blockid) so token theft from a shell env = impersonation of that block route.

## How
- Ed25519 keypair from `crypto/rand` — evidence: `pkg/wavejwt/wavejwt.go:45`
- Key setters validate exact key length before installing under the global lock — evidence: `pkg/wavejwt/wavejwt.go:57`
- Verification rejects any non-Ed25519 signing method (blocks `alg=none`/HMAC confusion) — evidence: `pkg/wavejwt/wavejwt.go:100`
- Verify-only peers: missing public key fails closed; missing private key makes `Sign` fail — evidence: `pkg/wavejwt/wavejwt.go:95`
- Default claims: issuer, issued-at, and expiry one year out when caller leaves them empty — evidence: `pkg/wavejwt/wavejwt.go:132`
- Lock held only to snapshot the key, not across crypto — evidence: `pkg/wavejwt/wavejwt.go:91`

## Zenterm mapping
- `zenterm-rpc` local path drops JWT: identity of a local `wsh` client is the kernel PEERCRED UID plus a short-lived per-block capability bound to the connection, not a year-long bearer in env.
- If a signed token remains for remote connservers (`russh` channel), use Ed25519 with a pinned alg, short TTL (minutes) with refresh, private key in OS Keychain (`zenterm-secrets`), never in SQLite, never logged.
