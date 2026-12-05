# pkg/util/shellutil/tokenswap.go
- source_path: `pkg/util/shellutil/tokenswap.go`
- source_hash: `fd924e00a42469b65ea038cb79125b6e07be73c48310ee25ef02ce98540992ac`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The in-memory swap-token registry. A `TokenSwapEntry` holds a uuid token, an optional `RpcContext` (route, socket and block info for wsh), an env map, an init script and an expiry. The controller registers an entry before spawning a shell. Only the packed token, base64 JSON of {token, rpccontext}, travels in `WAVETERM_SWAPTOKEN`.
When the shell's rc runs `wsh token <tok> <shell>`, the router redeems it with `GetAndRemoveTokenSwapEntry` (single use) and wsh prints shell-specific code: `export`/`set -x`/`$env:` lines from `EncodeEnvVarsForShell` plus the script text, which the rc then evals.
Risks: the packed token is unauthenticated (no MAC), and a token readable from another process's environment within its lifetime can be redeemed. Env var names are validated, but values are only quoted.

## How
- Single use: redeem deletes the entry under the lock, so replaying the token yields nothing. evidence: `pkg/util/shellutil/tokenswap.go:88`
- Expiry sweep runs lazily on every add and redeem (expired entries are removed first). Entries carry a 5-minute `Exp` set by the controller. evidence: `pkg/util/shellutil/tokenswap.go:63`, `pkg/util/shellutil/tokenswap.go:75`
- Duplicate tokens and empty tokens are rejected. evidence: `pkg/util/shellutil/tokenswap.go:76`, `pkg/util/shellutil/tokenswap.go:81`
- The client gets only {token, rpccontext}. The env and script stay server-side and are never on argv or in the env. evidence: `pkg/util/shellutil/tokenswap.go:55`
- Env injection safety: key names must match `^[A-Za-z_][A-Za-z0-9_]*$` and values are hard-quoted for the target shell, so a hostile value cannot break out of the assignment. evidence: `pkg/util/shellutil/tokenswap.go:103`, `pkg/util/shellutil/tokenswap.go:135`

## Zenterm mapping
- `zenterm-shell-integration::SwapTokenStore` keeps single-use, short TTL (lowered to 60 s), key validation and per-shell quoting. Tokens are 256-bit random `SecretString`s, compared in constant time, and never logged.
- Redemption happens only over the authenticated channel (local 0600 UDS + PEERCRED, or the russh mux), and the token is bound to the expected block id, so a token stolen from `/proc/<pid>/environ` is useless from another uid.
