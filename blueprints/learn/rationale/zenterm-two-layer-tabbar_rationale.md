# zenterm-two-layer-tabbar rationale (LRN-005 transform)

## What

The 64 px two-row top bar (34 px Layer 1 workspaces, 30 px Layer 2 tabs and worktrees) and the non-colliding keystroke router. It absorbs `frontend/app/tab/*` (tabbar, workspaceswitcher, vtab, badges) and the key utilities.

Traceability footprint: 21 rows in `blueprints/learn/traceability_index.tsv` name this crate (19 as primary owner).
Modes: `generated_support` 4, `many_to_one` 9, `one_to_many` 8. Dispositions: `replace_redesign` 21.
Main upstream areas (rows): `frontend/app/tab` (15), `frontend/util` (2), `frontend/app` (1), `frontend/app/asset` (1), `frontend/app/store` (1), `frontend/app/workspace` (1).

## How

- Behavior redesign: the single tab row plus hidden workspace popover becomes an always-visible Layer 1 strip — evidence: `blueprints/learn/files/frontend/app/tab/workspaceswitcher.tsx_learn.md`
- Behavior parity: grapheme-safe truncation and rename with revert on empty or Escape are kept for Layer-2 tabs — evidence: `blueprints/learn/files/frontend/app/tab/tab.tsx_learn.md`
- Target idioms: string key parsing becomes a precompiled typed chord table, and `route_keystroke` sends plain Ctrl to the terminal — evidence: `.b3/leaf_contract.md:140`
- Visual craft: geometry, OKLCH accent dots and tabular-nums badges come from tokens — evidence: `blueprints/learn/canon/zenterm_visual_craft_tokens.md:17`
- Traceability: the vertical tab mode is dropped and its reorder and overflow lessons go to Layer 2 — evidence: `blueprints/learn/files/frontend/app/tab/vtabbar.tsx_learn.md`
- Test parity: the zero-collision binding test and goldens — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (21 rows)

## Why

### Always-visible workspace layer instead of a popover
- driver: the upstream workspace switcher is hidden behind a popover, so users lose track of open projects
- alternatives: keep the popover, which is worse because workspaces stay invisible
- tradeoff: 34 px of vertical space
- significance: Mandate 2: zenpi two-layer model
- level: V (`blueprints/learn/canon/zenpi_two_layer_tabs.md:95` rendering of both rows)

### Terminal supremacy in key routing
- driver: upstream chords collide with terminal Ctrl keys
- alternatives: user-configurable chords only, which is worse because defaults still collide
- tradeoff: all chrome shortcuts need Cmd
- significance: plain Ctrl always reaches the PTY
- level: V (`blueprints/ARCHITECTURE_SPEC.md:174` terminal supremacy)
