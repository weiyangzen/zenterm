# pkg/secretstore/secretstore.go
- source_path: `pkg/secretstore/secretstore.go`
- source_hash: `9ba00aa19bd5fc7e76a0b1244ac9d3937bbc4e386150b7107b1925c92072b096`
- disposition: harden_port → plt:zenterm-secrets
- depth: why

## What
Process-wide named-secret store for wavesrv. Secrets live as a plain `map[string]string` in memory guarded by one mutex; persistence is a single blob file `secrets.enc` in the config dir. The Go side never encrypts: it round-trips the JSON-serialised map over wsh RPC to the Electron main process (route `electron`), which calls Electron `safeStorage` (Keychain-derived key on macOS, DPAPI on Windows, libsecret/kwallet or `basic_text` on Linux) and returns base64 ciphertext. Entry points: `SetSecret`, `DeleteSecret`, `GetSecret`, `GetSecretNames`, `CountSecrets`, `GetLinuxStorageBackend`. Consumers: wshserver `GetSecrets/SetSecrets` RPCs (return plaintext to any RPC caller), SSH password lookup by `ssh:passwordsecretname`, AI token lookup by `ai:apitokensecretname`. Side effects: lazy init on first access, background debounced writer goroutine, file write at mode 0600. Risks: plaintext secrets readable by every authenticated RPC route; non-atomic overwrite of the only copy; Linux `basic_text` backend silently means a hardcoded key; Go strings are never zeroised.

## How
- Lazy init with retry throttle: first accessor decrypts the file; failures are cached and retried at most once per `InitRetryMs` (1s) so a missing Electron peer does not cause an RPC storm — evidence: `pkg/secretstore/secretstore.go:133`
- Missing file is not an error: returns an empty map and probes the Linux backend with a dummy encrypt of a constant string — evidence: `pkg/secretstore/secretstore.go:87`
- Decryption delegated across a process boundary via RPC to `wshutil.ElectronRoute` with a 5s timeout; the local context timeout is checked only after the call returns, so it never actually cancels anything (dead check) — evidence: `pkg/secretstore/secretstore.go:105`
- Writes are coalesced: `requestWrite` does a non-blocking send on a 1-slot channel and the writer loop re-arms a 1s `AfterFunc` timer, so bursts of `SetSecret` produce one encrypt+write — evidence: `pkg/secretstore/secretstore.go:155`
- Snapshot-then-encrypt: the map is copied under the lock, a `wave:writets` timestamp key is injected (so ciphertext changes every write), and encryption runs outside the lock — evidence: `pkg/secretstore/secretstore.go:173`
- Persistence is a direct `os.WriteFile(..., 0600)` overwrite, not temp-file + rename; a crash mid-write truncates the only copy — evidence: `pkg/secretstore/secretstore.go:205`
- Name validation by regex (letter first, then alnum/underscore) on set only; values are right-trimmed of CR/LF to tolerate pasted input — evidence: `pkg/secretstore/secretstore.go:232`
- Internal bookkeeping key is hidden from `GetSecret`, `GetSecretNames`, and `CountSecrets` — evidence: `pkg/secretstore/secretstore.go:253`

## Why
### Delegate crypto to Electron safeStorage over RPC
- driver: Go has no portable Keychain/DPAPI/libsecret binding without CGO; Electron already ships `safeStorage` on all three OSes (see `emain/emain-wsh.ts:67`, the `handle_electronencrypt` handler).
- alternatives: a native Go keychain library (CGO or per-OS shims) — worse for upstream because it complicates cross-compiling wavesrv for six targets.
- tradeoff: the secret store only works while an Electron peer is attached; headless wavesrv or a dead renderer route leaves secrets unreadable, and plaintext crosses the internal RPC channel twice per read/write.
- significance: secret confidentiality depends on RPC routing integrity — any process able to impersonate the `electron` route could capture plaintext. zenterm has no Electron, so it must call the OS keystore in-process (`security-framework` / `secret-service` / DPAPI) and never send plaintext over IPC.
- level: I (likely because the Go server is cross-compiled without CGO and `safeStorage` was already available in the Electron host)

### One encrypted blob instead of per-secret keychain items
- driver: one encrypt call per write, simple enumeration of names, and a single file to back up.
- alternatives: one Keychain item per secret — worse for upstream because `safeStorage` only offers encrypt/decrypt of strings, not item storage.
- tradeoff: whole map decrypted into process memory for its lifetime; one corrupted write loses every secret; no per-secret access control.
- significance: blast radius of any memory disclosure or crash is the full secret set. zenterm stores each secret as its own Keychain item, loads on demand, and wraps values in `secrecy::SecretString` (zeroised on drop, redacted `Debug`).
- level: I (likely because `safeStorage` exposes only `encryptString`/`decryptString`)

### Debounced background writer
- driver: `SetSecrets` RPC can carry many names; each write costs an RPC round-trip to Electron plus a possible OS keyring prompt.
- alternatives: synchronous write in `SetSecret` — worse because callers block on Electron and N updates mean N prompts.
- tradeoff: a 1s window where acknowledged writes exist only in memory; a crash loses them silently and errors are only logged.
- significance: acknowledgement does not mean durability. zenterm writes synchronously to the keystore (per-item writes are cheap) and returns the real error to the caller.
- level: I (likely because of the `WriteDebounceMs` constant and coalescing channel)

### Secrets referenced by name from config
- driver: keep plaintext out of `settings.json` / `connections.json`, which are written 0644 and broadcast to the frontend.
- alternatives: inline `ai:apitoken` (still supported in config) — worse because it leaks via config files, the config event, and backups.
- tradeoff: two places to manage, and the referenced value is still handed to any RPC caller by `GetSecretsCommand`.
- significance: indirection is only a win if retrieval is authorised. zenterm keeps name references (`ssh:passwordsecretname`) but exposes no "get plaintext" RPC; only in-process consumers (SSH auth) resolve values.
- level: I (likely because `ssh:passwordsecretname` and `ai:apitokensecretname` exist alongside plaintext keys in `pkg/wconfig/settingsconfig.go:409`)

## Zenterm mapping
- `zenterm-secrets` absorbs: name regex, hidden bookkeeping keys dropped, lazy access; replaces Electron RPC with in-process OS Keychain (`security-framework` macOS, `secret-service` Linux, refuse plaintext `basic_text` fallback with an explicit error).
- Values typed as `secrecy::SecretString` end to end; `Debug`/`Display` redact; log and tracing layers never see values; no IPC command returns plaintext (drops upstream `GetSecretsCommand` semantics).
- Any residual file artifact written via temp file + `rename` at 0600 inside a 0700 dir; errors surfaced synchronously.
- Adversarial fixture (`LRN-006`): grep daemon logs for secret values after set/get/ssh-connect must find zero hits.
