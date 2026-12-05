# zenterm-files-view rationale (LRN-005 transform)

## What

The GPUI files table and preview pane factories: a virtualized list, Following and Pinned header pills, breadcrumbs, filter, git badges and context menus. It absorbs the preview, directory and treeview views, the suggestion UI and preview utilities.

Traceability footprint: 15 rows in `blueprints/learn/traceability_index.tsv` name this crate (8 as primary owner).
Modes: `generated_support` 3, `many_to_one` 2, `one_to_many` 10. Dispositions: `replace_redesign` 15.
Main upstream areas (rows): `frontend/app/view` (8), `frontend/app/treeview` (2), `frontend/util` (2), `frontend/app/block` (1), `frontend/app/monaco` (1), `frontend/app/suggestion` (1).

## How

- Behavior parity: the tree keeps its 5-state child model, dir-first sort and an entry cap with a 'showing first N' row — evidence: `blueprints/learn/files/frontend/app/treeview/treeview.tsx_learn.md`
- Target idioms: a string view table becomes an exhaustive match on `PreviewKind` — evidence: `blueprints/learn/files/frontend/app/view/preview/preview.tsx_learn.md`
- Behavior fix: the view never steals keyboard focus on hot-CWD updates — evidence: `.b3/leaf_contract.md:202`
- Security hardening: 'Open terminal here' asks the host through `ShellHostApi`, and destructive actions confirm and use trash first — evidence: `blueprints/learn/files/frontend/util/previewutil.ts_learn.md`
- Performance: `uniform_list` virtualization, so layout and draw scale with visible rows — evidence: `blueprints/ARCHITECTURE_SPEC.md:105`
- Test parity: treeview flatten tests are re-authored as Rust property tests — evidence: `blueprints/learn/files/frontend/app/treeview/treeview.test.ts_learn.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (15 rows)

## Why

### Virtualized fixed-row list
- driver: a 50k-entry directory must scroll at 60 fps or more
- alternatives: render all rows, which is worse because of O(n) layout
- tradeoff: fixed row heights
- significance: meets the large-directory target
- level: V (`blueprints/ARCHITECTURE_SPEC.md:105` large directory scroll)

### Host-mediated terminal actions
- driver: files must not import the term leaf
- alternatives: a direct call, which is worse because it breaks `leaf ↛ leaf`
- tradeoff: async round-trip through the host
- significance: boundary preserved
- level: V (`.b3/leaf_contract.md:4` cross-leaf only through zenterm-view-api)
