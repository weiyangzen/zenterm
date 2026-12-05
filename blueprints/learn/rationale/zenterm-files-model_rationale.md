# zenterm-files-model rationale (LRN-005 transform)

## What

A headless files controller that follows the hot CWD, with the Following, AutoPinnedFile and ManualPinned states, history, filter/sort, suggestions, and `cd_hot_term_here`. It absorbs the preview model and directory logic and `pkg/suggestion`.

Traceability footprint: 12 rows in `blueprints/learn/traceability_index.tsv` name this crate (9 as primary owner).
Modes: `generated_support` 1, `many_to_one` 1, `one_to_many` 10. Dispositions: `port_p1` 2, `replace_redesign` 10.
Main upstream areas (rows): `frontend/app/view` (6), `pkg/suggestion` (2), `frontend/app/shadcn` (1), `frontend/app/suggestion` (1), `frontend/app/workspace` (1), `frontend/util` (1).

## How

- Behavior parity: path and connection ownership, size-capped PreviewKind routing and the history stack are kept — evidence: `blueprints/learn/files/frontend/app/view/preview/preview-model.tsx_learn.md`
- Behavior fix: the initial location is `bus.resolve()`, never `~` unless the resolved level is Home — evidence: `.b3/leaf_contract.md:160`
- Target idioms: string error matching becomes a typed error enum, and a manual refresh counter becomes incremental async read_dir — evidence: `blueprints/learn/files/frontend/app/view/preview/preview-directory.tsx_learn.md`
- Behavior parity: the suggestion query grammar, top-k selection and case-insensitive fuzzy scoring are kept over the Vfs — evidence: `blueprints/learn/files/pkg/suggestion/suggestion.go_learn.md`
- Security hardening: entry names are validated (single component, no NUL, no `/` or `..`), and all reads go through `zenterm-fs` — evidence: `blueprints/learn/files/frontend/app/view/preview/entry-manager.tsx_learn.md`
- Test parity: `hot_cwd/` fixtures and T-08 — evidence: `verify/gates/gate_lrn_diff_fixtures.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (12 rows)

## Why

### Follow/Pin state machine
- driver: following the terminal must never yank a file the user is reading
- alternatives: always follow, which is worse because preview is lost; never follow, which is worse because the files view is stale
- tradeoff: three states to explain in the UI
- significance: Mandate 1 with zero surprise
- level: V (`blueprints/ARCHITECTURE_SPEC.md:148` follow/pin state machine)

### Model separate from view
- driver: upstream mixes the model with React components
- alternatives: a combined view, which is worse because it cannot be gated headless
- tradeoff: one more crate
- significance: hot-CWD behavior is testable without GPUI
- level: I (inferred from the leaf contract split FIL-001 and FIL-003)
