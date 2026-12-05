# pkg/util/shellutil/shellintegration/zsh_zprofile.sh
- source_path: `pkg/util/shellutil/shellintegration/zsh_zprofile.sh`
- source_hash: `207caf5dbbab9ec43b31d19d54e15ecf3574e489a423ca8951e7f047397350fd`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
A pass-through shim. Because ZDOTDIR points at the wave dir, zsh login shells read the wave `.zprofile` instead of the user's, so this file only sources `~/.zprofile` if it exists. Without it, login-time setup (Homebrew `shellenv`, PATH edits) would silently stop running in WaveTerm panes.

## How
- Conditional chain to the user's original login profile. evidence: `pkg/util/shellutil/shellintegration/zsh_zprofile.sh:2`

## Zenterm mapping
- The same shim is shipped by `zenterm-shell-integration`. Covered by an integration test that a `~/.zprofile` PATH entry is visible in a zenterm pane.
