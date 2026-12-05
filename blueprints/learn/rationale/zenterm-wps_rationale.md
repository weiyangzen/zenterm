# zenterm-wps rationale (LRN-005 transform)

## What

A wildcard-scoped pub/sub broker with a bounded history ring and bounded per-subscriber queues. It absorbs `pkg/wps`, `pkg/eventbus`, frontend `wps.ts` and the event-type catalog.

Traceability footprint: 21 rows in `blueprints/learn/traceability_index.tsv` name this crate (8 as primary owner).
Modes: `generated_support` 1, `many_to_one` 2, `one_to_many` 17, `one_to_one` 1. Dispositions: `clean_port` 3, `harden_port` 8, `port_p1` 2, `redesign_clean` 5, `replace_redesign` 3.
Main upstream areas (rows): `cmd/wsh/cmd` (3), `frontend/app/store` (2), `pkg/utilds` (2), `pkg/wcore` (2), `pkg/wps` (2), `pkg/wshutil` (2), `frontend/types` (1), `pkg/eventbus` (1).

## How

- Behavior parity: colon-segment scopes, `*` matching one segment, `**` matching the tail, replace-not-merge subscribe and dedup fan-out are kept — evidence: `blueprints/learn/files/pkg/wps/wps.go_learn.md`
- Target idioms: string event names become a closed serde-tagged enum, rejected at decode if unknown — evidence: `blueprints/learn/files/pkg/wps/wpstypes.go_learn.md`
- Security hardening: the slice-trim history becomes a true fixed ring, a slow subscriber drops its oldest event, and drops are counted — evidence: `.b3/platform_contract.md:76`
- Traceability: frontend event-bus and wps client rows collapse here as `many_to_one` — evidence: `blueprints/learn/mapping_policy.tsv row pkg/eventbus/*`
- Test parity: matching grammar and drop counting are asserted black-box — evidence: `verify/gates/gate_plt_rpc_config.sh`
- Incremental verifiability: the broker has no socket code, so it can be fuzzed in isolation — evidence: `blueprints/learn/files/pkg/wps/wps.go_learn.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (21 rows)

## Why

### Bounded per-subscriber queues with drop-oldest
- driver: upstream delivers inline in the publisher's call (after releasing the lock), so a slow sink still delays the publisher
- alternatives: unbounded queues, which grow memory without limit; blocking send, which stalls the daemon
- tradeoff: a slow view can miss events and must resync from state
- significance: the GPUI frame loop can never be stalled by the bus
- level: V (`.b3/platform_contract.md:76` slow subscriber drops OLDEST and counts drops)

### Server-stamped sender and authorized subscriptions
- driver: the upstream publish sender is only defaulted, so it is spoofable, and any route may subscribe to all scopes
- alternatives: trust the client-supplied fields, which is worse because pub/sub becomes an information-disclosure channel
- tradeoff: an extra identity lookup on every publish
- significance: pub/sub identity equals transport identity
- level: V (`blueprints/learn/files/pkg/wps/wps.go_learn.md` Why: route id as subscriber identity)
