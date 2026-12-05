# pkg/util/shellutil/shellintegration/zsh_zlogin.sh
- source_path: `pkg/util/shellutil/shellintegration/zsh_zlogin.sh`
- source_hash: `f89ef52a0168975d9a122e537c457fa5615e5cd4e242b9c1f14f933f4cba6df1`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The last file in the zsh login startup order. It sources the user's `~/.zlogin`, then unsets `ZDOTDIR` if it still equals the wave dir. Nested zsh processes started by the user (or by tools) then use the normal `~/.zsh*` files and do not re-enter wave integration with a stale token. If the user deliberately set ZDOTDIR, it is left alone.

## How
- Chains to the user's original `~/.zlogin`. evidence: `pkg/util/shellutil/shellintegration/zsh_zlogin.sh:2`
- Clean-up: unsets ZDOTDIR only if it is unchanged from the injected value, so subshells behave natively and user overrides are respected. evidence: `pkg/util/shellutil/shellintegration/zsh_zlogin.sh:5`

## Zenterm mapping
- `zenterm-shell-integration` keeps the "unset only if unchanged" rule. Non-login interactive zsh does not read `.zlogin`, so the zenterm zshrc also restores ZDOTDIR at its end to cover that case.
