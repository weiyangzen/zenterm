# frontend/app/view/term/osc-handlers.test.ts
- source_path: `frontend/app/view/term/osc-handlers.test.ts`
- source_hash: `e37286ba6efbc171159d5fd660945e0606f1c663ae43ddc74bb4e8cccf250caf`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: what

## What
Vitest suite for `isClaudeCodeCommand`: direct `claude` invocations (with flags) match; invocations prefixed with `env` or `VAR=value` assignments match; lookalikes (`claudes`, `echo claude`, paths containing claude, empty string) do not. It covers only command classification; the OSC 7/52/16162 handlers themselves have no unit tests upstream.

## Zenterm mapping
- Ported as table tests for the CLI agent badge classifier in `zenterm-vt` (`claude`/`codex`/`zenpi`/`opencode`), and extended with adversarial OSC fixtures (OSC 52 `?`, > 64 KiB, OSC 8 `javascript:`, `CSI 21 t`, `ESC[201~` spoof) from LRN-006.
