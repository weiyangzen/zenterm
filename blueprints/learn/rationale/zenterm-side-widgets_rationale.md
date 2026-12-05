# zenterm-side-widgets rationale (LRN-005 transform)

## What

Lightweight native side widgets: sysinfo (CPU and RAM sparklines over a fixed ring) and processes (table plus signal with confirmation). They absorb the sysinfo and processviewer views and the remote sysinfo stream.

Traceability footprint: 5 rows in `blueprints/learn/traceability_index.tsv` name this crate (4 as primary owner).
Modes: `generated_support` 1, `many_to_one` 1, `one_to_many` 3. Dispositions: `harden_port` 1, `port_p1` 2, `replace_redesign` 2.
Main upstream areas (rows): `frontend/app/view` (2), `frontend/app/element` (1), `frontend/types` (1), `pkg/wshrpc/wshremote` (1).

## How

- Behavior parity: connection-scoped streams, history backfill on open, resync after a gap over 2 s, and the plot type persisted per block — evidence: `blueprints/learn/files/frontend/app/view/sysinfo/sysinfo.tsx_learn.md`
- Target idioms: SVG plots in a JS heap become native GPUI paths over a fixed-capacity ring — evidence: `blueprints/learn/files/frontend/app/view/sysinfo/sysinfo.tsx_learn.md`
- Robustness: the remote stream is published only while a subscriber exists — evidence: `blueprints/learn/files/pkg/wshrpc/wshremote/sysinfo.go_learn.md`
- Security hardening: process signals need confirmation and a pid-reuse check — evidence: `.b3/leaf_contract.md:202`
- Traceability: the progress bar element row is shared with the window shell — evidence: `blueprints/learn/files/frontend/app/element/progressbar.tsx_learn.md`
- Test parity: the files view gate covers the widget factories — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (5 rows)

## Why

### Subscriber-gated sampling
- driver: upstream samples continuously even with no viewer
- alternatives: always sample, which is worse because it wastes CPU and SSH bandwidth
- tradeoff: the first open shows a short gap before backfill
- significance: idle cost is zero
- level: V (`blueprints/learn/files/pkg/wshrpc/wshremote/sysinfo.go_learn.md` mapping: subscription-count-gated)

### pid-reuse check before signaling
- driver: the process table can be stale
- alternatives: signal by pid only, which is worse because it can kill an unrelated process
- tradeoff: an extra start-time lookup
- significance: safe destructive action
- level: I (inferred from the processviewer note and the FIL-003 contract)
