# zenterm-core rationale (LRN-005 transform)

## What

Typed domain entities (Window, Workspace, Tab, LayoutRecord, Block, Job), `MetaMap`, id and time helpers, and the small-utility layer that replaces the upstream `pkg/util/*`, `pkg/utilds` and `pkg/waveobj` packages.

Traceability footprint: 61 rows in `blueprints/learn/traceability_index.tsv` name this crate (55 as primary owner).
Modes: `generated_support` 10, `many_to_one` 34, `one_to_many` 17. Dispositions: `port_p1` 46, `redesign_clean` 14, `replace_redesign` 1.
Main upstream areas (rows): `pkg/utilds` (9), `pkg/waveobj` (7), `pkg/util/utilfn` (6), `db/migrations-wstore` (5), `pkg/util/fileutil` (4), `pkg/util/ds` (3), `pkg/util/iochan` (3), `pkg/util/sigutil` (3).

## How

- Behavior parity: the closed entity set, per-entity version counter, ordered child lists and Block↔Job decoupling are preserved — evidence: `blueprints/learn/files/pkg/waveobj/wtype.go_learn.md`
- Target idioms: reflection-driven object and meta handling becomes serde structs plus a typed `MetaMap` merge; most utilities disappear into std or crates — evidence: `blueprints/learn/files/pkg/util/utilfn/utilfn.go_learn.md`
- Clean-room ids: `new_id(prefix)` uses native UUIDv7 instead of the upstream fake-v7 and timezone hacks — evidence: `.b3/platform_contract.md:17`
- Traceability: utility rows are `many_to_one` into this crate, with one row per upstream helper file — evidence: `blueprints/learn/mapping_policy.tsv row pkg/util/*`
- Test parity: serde round-trip and version-bump behavior are asserted black-box by the store gate — evidence: `verify/gates/gate_plt_store.sh`
- Security hardening: binary-detection and escape helpers become one bounds-checked tested function, with no ad-hoc decoding — evidence: `blueprints/learn/files/pkg/util/utilfn/utilfn.go_learn.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (61 rows)

## Why

### Closed typed entity set instead of an open object registry
- driver: upstream objects are looked up by string type through reflection, so a typo is a runtime error
- alternatives: keep a generic object table with string otype, which is worse because compile-time checking is lost and the schema drifts
- tradeoff: adding an entity kind needs a code change and a schema migration
- significance: the store schema and RPC payloads are type-checked end to end
- level: V (`blueprints/learn/files/pkg/waveobj/wtype.go_learn.md` closed EntityKind set)

### Shrink utilities to std and crates
- driver: the upstream util packages reimplement generics, iterators, channels and temp files
- alternatives: port each helper, which is worse because it carries unreviewed edge cases and hacks into Rust
- tradeoff: behavior of some helpers changes slightly, for example the dropped timezone hack
- significance: the core stays small and reviewable
- level: I (inferred from the utilfn and utilds notes listing std equivalents)
