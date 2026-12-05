# pkg/secretstore
- folder: `pkg/secretstore`
- depth: why

## What
Single-file package (`secretstore.go`) that owns named user secrets (SSH passwords, AI tokens, app-bound secrets) for wavesrv. It holds the decrypted map in memory and persists it as one `secrets.enc` blob in the config dir, with encryption performed by the Electron host (`safeStorage`) over wsh RPC. Depends downward on `wavebase` (paths), `wshrpc`/`wshclient`/`wshutil` (RPC to the electron route); consumed by `wshserver` (secret RPCs), `remote` (SSH password), `aiusechat`, `waveappstore`, and `main-server` (telemetry count).

## How
- Encryption is outsourced across a process boundary: every load and save is an RPC to the electron route — evidence: `pkg/secretstore/secretstore.go:57`
- State is package-global (map, init flag, writer channel) behind one mutex; init is lazy and retry-throttled — evidence: `pkg/secretstore/secretstore.go:126`
- Writes are debounced into one background encrypt+write — evidence: `pkg/secretstore/secretstore.go:153`
- On-disk artifact is written 0600 but non-atomically — evidence: `pkg/secretstore/secretstore.go:205`
- The server RPC layer returns plaintext values to any caller that asks by name — evidence: `pkg/wshrpc/wshserver/wshserver.go:1467`

## Why
### Separate package below the RPC server
- driver: several unrelated consumers (SSH, AI, apps, RPC) need the same store; putting it in `wshserver` would create import cycles with `remote`.
- alternatives: keep secrets inside `wconfig` (a comment in `cmd/wsh/cmd/wshcmd-secret.go:17` still references `pkg/wconfig/secretstore.go`, suggesting it once lived there) — worse because config is broadcast and hot-reloaded, secrets must not be.
- tradeoff: the package still imports RPC client code, so it is not a pure leaf; it cannot be used without a live router.
- significance: secrets must be a separate trust domain from config. zenterm keeps `zenterm-secrets` as its own crate with no dependency on `zenterm-rpc`.
- level: I (likely because of the stale reference in `cmd/wsh/cmd/wshcmd-secret.go:17` and the cycle-free dependency direction)

### Store depends on the Electron peer for crypto
- driver: no CGO keychain binding in the cross-compiled Go server; Electron already exposes `safeStorage`.
- alternatives: native keychain calls in Go — worse for upstream build matrix; plaintext file — unacceptable.
- tradeoff: availability coupled to the UI process; plaintext traverses internal RPC.
- significance: in zenterm there is one Rust process, so the dependency inverts: the secrets crate calls the OS keystore directly and nothing crosses IPC.
- level: I (likely because `getLinuxStorageBackend` and all encrypt/decrypt calls go through `wshutil.ElectronRoute`)

### Global singleton instead of an injected service
- driver: simplest API for scattered callers (`secretstore.GetSecret(name)`).
- alternatives: a store handle passed through constructors — worse ergonomics in Go code that already uses globals.
- tradeoff: hard to test, no per-caller authorization, lifetime tied to the process.
- significance: zenterm passes a `SecretStore` handle explicitly so only components given the handle (SSH auth) can resolve secrets; RPC surfaces never receive it.
- level: I (likely because the package matches the global-state style of other wavesrv packages)

## Zenterm mapping
- `zenterm-secrets`: per-item OS Keychain (`security-framework` / `secret-service`), `secrecy::SecretString` values, explicit handle injection, synchronous durable writes, no plaintext-returning IPC; `unsafe` only in an allowlisted OS shim with `// SAFETY:` comments.
- Log-redaction fixture: zero secret strings in daemon logs after set/get/ssh-connect (`PLT-007`).
