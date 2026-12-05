# zenterm-layout rationale (LRN-005 transform)

## What

A pure-data binary split tiling tree with MRU focus stack, magnify, ephemeral slot and drop targets. It absorbs `frontend/layout/lib/*` (layoutTree, layoutModel, layoutAtom) and the layout persistence half of `pkg/wcore/layout.go`.

Traceability footprint: 26 rows in `blueprints/learn/traceability_index.tsv` name this crate (13 as primary owner).
Modes: `generated_support` 6, `many_to_one` 2, `one_to_many` 18. Dispositions: `port_p0` 14, `redesign_clean` 4, `replace_redesign` 8.
Main upstream areas (rows): `frontend/layout/lib` (9), `frontend/layout/tests` (4), `frontend/app/store` (3), `frontend/app/asset` (2), `db/migrations-wstore` (1), `emain` (1), `frontend/app/tab` (1), `frontend/layout` (1).

## How

- Behavior parity: the focus-stack purge/pop/push rules, magnify auto-clear at one leaf, ephemeral promotion and min-size clamps are kept — evidence: `blueprints/learn/files/frontend/layout/lib/layoutModel.ts_learn.md`
- Target idioms: each tree operation becomes an atomic `apply(&mut LayoutState, LayoutAction)` returning `Result`, so invalid input is an error and not a console warning — evidence: `blueprints/learn/files/frontend/layout/lib/layoutTree.ts_learn.md`
- Behavior parity plus a simplification: an n-ary flex tree becomes a binary split tree with ratio clamped to 0.1..0.9; rects tile bounds exactly — evidence: `.b3/platform_contract.md:190`
- Test parity: upstream layout tests are audit-only, and LRN-006 `layout/` action-replay traces drive `replay()` — evidence: `blueprints/learn/mapping_policy.tsv row frontend/layout/tests/*`
- Incremental verifiability: no gpui dependency and deterministic output, gated before the shell exists — evidence: `verify/gates/gate_plt_layout.sh`
- Performance: `compute_rects` and `focused` do not allocate beyond the output — evidence: `.b3/platform_contract.md:190`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (26 rows)

## Why

### Atomic apply: on error the state is unchanged
- driver: upstream mutates the tree in place and logs warnings on invalid actions, leaving partial state
- alternatives: best-effort mutation, which is worse because persisted layouts can become corrupt
- tradeoff: every action must validate before mutating, which costs a clone or a two-phase check
- significance: layouts in the store are always valid
- level: V (`.b3/platform_contract.md:180` atomic: on Err state is unchanged)

### Layout split from DOM measurement
- driver: upstream mixes tree logic with DOM refs and drag overlays
- alternatives: port the combined model, which is worse because it cannot be tested headless
- tradeoff: the shell must map rects to GPUI elements
- significance: layout correctness is gateable without a window
- level: I (inferred from the nodeRefMap and layoutModel notes)
