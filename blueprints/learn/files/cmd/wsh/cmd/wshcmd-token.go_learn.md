# cmd/wsh/cmd/wshcmd-token.go
- source_path: `cmd/wsh/cmd/wshcmd-token.go`
- source_hash: `6d8cbfac88792f577c5e516a896de6cc9d9218c100d06f9ffc88ecea9a2d90dd`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
Hidden `wsh token <token> <shell-type>` bootstrap command. The shell rc integration runs it at startup. It unpacks a one-time "swap token", connects to the socket named inside it, exchanges the token via `authenticatetoken`, and prints shell code to stdout: env-var exports (encoded for the given shell) followed by the server-supplied init script. The rc file `eval`s that output.
Why it matters: this is how a new shell (local or remote) receives `WAVETERM_JWT` and the other env vars without them being pasted into the command line.
Risk: the output contains credentials and gets eval'd. Shell-escaping correctness of `EncodeEnvVarsForShell` is security-critical.

## How
- Strict arity: exactly two non-empty arguments. Otherwise it shows help and errors — evidence: `cmd/wsh/cmd/wshcmd-token.go:25`
- The token is exchanged, not trusted. `setupRpcClientWithToken` authenticates it server-side and gets back the env plus the init script — evidence: `cmd/wsh/cmd/wshcmd-token.go:34`
- Env vars are rendered per shell dialect (bash/zsh/fish/pwsh quoting) by a shared encoder — evidence: `cmd/wsh/cmd/wshcmd-token.go:38`
- Output order is env first, then init script, so the script can rely on those variables — evidence: `cmd/wsh/cmd/wshcmd-token.go:42`

## Zenterm mapping
- Locally there is no token. The shell spawned by `zenterm-pty` inherits `ZENTERM_BLOCK` and the UDS path, and the server authenticates `zt` by PEERCRED. Remotely, `zenterm-conn` injects the channel id as an env var through the `russh` session `env` request, so no token exchange is needed.
- If a swap step survives for durable reattach, the token is single-use, expires in `<= 30 s`, and is bound to the connection. Shell quoting is done by a tested encoder that has fuzz cases for `'`, `$`, newlines and NUL.
