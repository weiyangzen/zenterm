# frontend/app/store/focusManager.ts
- source_path: `frontend/app/store/focusManager.ts`
- source_hash: `22e8ff19da6384b7a237f449da9c7948ea3dfeb791ebd2d7e48b29d646a17935`
- disposition: replace_redesign → app:zenterm-desktop
- depth: how

## What
`FocusManager` singleton arbitrating keyboard focus between two zones: layout blocks (`node`) and the Wave AI panel (`waveai`). Exposes `focusType` atom, derived `blockFocusAtom` (focused block id, or null while AI has focus), setters (`setBlockFocus`, `setWaveAIFocused`, request variants without refocus), DOM-based "focus within" checks, and `refocusNode`, which restores DOM focus to the right element. Block headers use `blockFocusAtom` to decide focused styling.

## How
- Focus is a two-state zone flag; block focus is derived from the layout model's focused node and suppressed while AI is focused — evidence: `frontend/app/store/focusManager.ts:21`
- Setters are idempotent unless forced — evidence: `frontend/app/store/focusManager.ts:49`
- Refocus prefers the view model's `giveFocus`, falling back to a hidden per-block dummy input — evidence: `frontend/app/store/focusManager.ts:90`
- Logical focus (atoms) and DOM focus are kept separate; "request" methods change only the logical zone — evidence: `frontend/app/store/focusManager.ts:64`

## Zenterm mapping
- zenterm-layout's focus stack is the single logical source; GPUI `FocusHandle`s replace DOM dummy inputs. The focused pane drives the `1.5 px` accent ring and the brighter header path; all other panes dim headers to `60%` (zenterm-window-shell). No AI focus zone.
