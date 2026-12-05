# zenterm-file-preview rationale (LRN-005 transform)

## What

A zero-script preview and quick-edit engine: classify, markdown (no HTML), tree-sitter highlight, CSV, images, SVG without fetches, hex, and `EditBuffer`. It absorbs the markdown, codeeditor, monaco and preview renderers.

Traceability footprint: 18 rows in `blueprints/learn/traceability_index.tsv` name this crate (13 as primary owner).
Modes: `generated_support` 3, `many_to_one` 9, `one_to_many` 6. Dispositions: `replace_redesign` 18.
Main upstream areas (rows): `frontend/app/view` (9), `frontend/app/element` (4), `frontend/app/monaco` (3), `frontend` (2).

## How

- Behavior redesign: the markdown renderer is pure Rust, with raw HTML dropped or shown as literal text and no Mermaid execution — evidence: `blueprints/learn/files/frontend/app/element/markdown.tsx_learn.md`
- Target idioms: Monaco and web workers are replaced by native quick-edit and tree-sitter grammars — evidence: `blueprints/learn/files/frontend/app/monaco/monaco-react.tsx_learn.md`
- Behavior parity: the size caps are kept (10 MiB, CSV streams the first 1 MiB) — evidence: `.b3/leaf_contract.md:180`
- Security hardening: `javascript:` and `data:` links are disallowed, and SVG never fetches external resources — evidence: `.b3/leaf_contract.md:184`
- Robustness: save is atomic with an expected mtime and returns Conflict on an external change — evidence: `.b3/leaf_contract.md:198`
- Test parity: T-09 `<script` fixtures and preview goldens — evidence: `verify/gates/gate_lrn_diff_fixtures.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (18 rows)

## Why

### Zero-HTML markdown
- driver: upstream renders markdown into the DOM, which is an XSS surface
- alternatives: sanitize HTML, which is worse because sanitizer bypasses are routine
- tradeoff: HTML-heavy READMEs render plainly
- significance: removes T-09
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:21` T-09)

### Native quick-edit instead of an embedded editor
- driver: Monaco needs a JS runtime and workers
- alternatives: embed an editor webview, which is worse because a browser runtime returns
- tradeoff: fewer editor features
- significance: keeps the pure-Rust rule
- level: V (`blueprints/learn/files/frontend/app/monaco/monaco-env.ts_learn.md` mapping: no browser editor)
