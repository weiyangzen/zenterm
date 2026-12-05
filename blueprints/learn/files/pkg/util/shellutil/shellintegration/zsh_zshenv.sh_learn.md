# pkg/util/shellutil/shellintegration/zsh_zshenv.sh
- source_path: `pkg/util/shellutil/shellintegration/zsh_zshenv.sh`
- source_hash: `f47233f03692cae0302570775048ee842fad95c424a27b2f3689c8596948a66b`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The first file zsh reads under the wave `ZDOTDIR`. It records the wave ZDOTDIR in `WAVETERM_ZDOTDIR`, then sources the user's `~/.zshenv`. If the user's zshenv changed `ZDOTDIR` (a common pattern, for example `ZDOTDIR=~/.config/zsh`), zsh would now look for `.zshrc` in the user's dir and skip the wave integration. To prevent that, it sources the wave `.zshrc` from the remembered dir right away.
It is part of the four-file ZDOTDIR chain (zshenv, zprofile, zshrc, zlogin) that makes integration transparent.

## How
- Captures the injected ZDOTDIR before any user code runs, so later files can detect whether the user redirected it. evidence: `pkg/util/shellutil/shellintegration/zsh_zshenv.sh:2`
- Chains to the user's original `~/.zshenv`, so env setup stays authoritative. evidence: `pkg/util/shellutil/shellintegration/zsh_zshenv.sh:5`
- ZDOTDIR-hijack recovery: if ZDOTDIR changed, it sources the wave `.zshrc` from the saved path, so OSC 7 and OSC 16162 still install. evidence: `pkg/util/shellutil/shellintegration/zsh_zshenv.sh:8`

## Zenterm mapping
- `zenterm-shell-integration` keeps the ZDOTDIR save, chain and recover pattern exactly (it is the only non-invasive zsh injection), with clean-room wording and a `ZENTERM_ZDOTDIR` variable.
