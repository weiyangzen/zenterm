# pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh
- source_path: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh`
- source_hash: `79b1ac1b42e1bf6c331907730942e4e9aad1f9e0c280433c11c15ee2671b4451`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The PowerShell integration, run with `-ExecutionPolicy Bypass -NoExit -File wavepwsh.ps1` (the `.sh` extension is only the embed name). It prepends the wsh bin dir to `$env:PATH`, redeems the swap token, runs its output with `Invoke-Expression`, removes the token env var, and loads wsh completions with `Invoke-Expression`.
On PowerShell < 7 it stops there and sets up no OSC. On 7+ it patches the default blue-background directory colour and wraps the existing `prompt` function so each prompt first emits OSC 7 (`file://localhost/` plus the `EscapeDataString`-encoded path). The first prompt also sends OSC 16162 `M` with `integration:false`. It sends no A/C/D marks, so pwsh panes get cwd tracking but no prompt or command status.
Risks: `Invoke-Expression` on wsh output, and `-ExecutionPolicy Bypass` for the session.

## How
- OSC 7 emission point: the wrapped `prompt` function, on every prompt, before the user's original prompt runs. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:41`, `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:57`
- OSC 7 encoding: `[Uri]::EscapeDataString` on the raw path, which handles drive letters and UNC paths. It also escapes `/` and `\`, so the frontend must decode. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:35`, `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:38`
- Honest capability flag: `M` reports `integration:false`, so the UI does not expect prompt or exit marks. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:47`
- Version gate: no OSC at all on Windows PowerShell 5.x, because it lacks the backtick-e escape. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:15`
- Prompt wrapping preserves a custom prompt, or synthesizes the default `PS path>` prompt. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:55`, `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:62`
- The token env var is removed after redemption. evidence: `pkg/util/shellutil/shellintegration/pwsh_wavepwsh.sh:10`

## Zenterm mapping
- pwsh is Tier-2 in zenterm. `zenterm-shell-integration` ships an OSC 7 prompt wrapper and adds OSC 133 marks via `PSReadLine` hooks where available. Scope stays per process (`-ExecutionPolicy Bypass` applies only to the session) and the script is signed when distributed on Windows.
