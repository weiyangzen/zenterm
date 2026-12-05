# pkg/util/shellutil/shellintegration/fish_wavefish.sh
- source_path: `pkg/util/shellutil/shellintegration/fish_wavefish.sh`
- source_hash: `a1463a91c422a9c90197339324bdb9a76bd70ebb42ca7913e3ae9aed90a6fa90`
- disposition: harden_port → term:zenterm-shell-integration
- depth: how

## What
The fish integration, sourced with `fish -C "source wave.fish"`. Fish has already read the user's `config.fish` by then, so no chaining is needed. It prepends the wsh bin dir to PATH, redeems the swap token (`wsh token … fish | source`), erases the token variable, and loads wsh completions.
It registers event handlers:
- `fish_prompt`: emits OSC 16162 `M` on the first prompt (with OSC 7) and `D;{exitcode}` afterwards, then `A`.
- `fish_preexec`: emits `C;{cmd64}`, base64 with an 8 KiB cap.
- `--on-variable PWD`: emits OSC 7 on every directory change.
Risks: the same command-text exposure. The OSC 7 host is `localhost`.

## How
- OSC 7 emission points: a PWD variable watcher (every cd) plus the first prompt. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:60`, `pkg/util/shellutil/shellintegration/fish_wavefish.sh:34`
- OSC 7 encoding uses fish's built-in `string escape --style=url`, which is more complete than the hand-rolled bash and zsh encoders. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:23`, `pkg/util/shellutil/shellintegration/fish_wavefish.sh:24`
- OSC 16162 prompt lifecycle: `$status` is captured first, then `M` (first prompt) or `D`, then `A`. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:28`, `pkg/util/shellutil/shellintegration/fish_wavefish.sh:36`, `pkg/util/shellutil/shellintegration/fish_wavefish.sh:38`
- Command start from the `fish_preexec` event, with argv joined, base64-encoded and capped at 8192 bytes. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:42`, `pkg/util/shellutil/shellintegration/fish_wavefish.sh:46`
- The token is erased right after redemption. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:7`
- Multiplexer guard uses fish-native checks. evidence: `pkg/util/shellutil/shellintegration/fish_wavefish.sh:17`

## Zenterm mapping
- `zenterm-shell-integration` ships a clean-room fish script with the same event hooks, plus OSC 133. PWD-watcher OSC 7 gives the lowest-latency cwd (< 5 ms) for `zenterm-cwd`.
