# zenterm-durable-job rationale (LRN-005 transform)

## What

Durable reattachable shell jobs: a detached holder with a bounded output ring and a 0600 PEERCRED attach socket, with jobs recorded in the store. It absorbs `pkg/jobmanager`, `pkg/jobcontroller`, `pkg/blocklogger` and the durable shell controller.

Traceability footprint: 21 rows in `blueprints/learn/traceability_index.tsv` name this crate (16 as primary owner).
Modes: `generated_support` 1, `many_to_one` 2, `one_to_many` 18. Dispositions: `clean_port` 3, `harden_port` 11, `port_p0` 1, `port_p1` 2, `redesign_clean` 3, `replace_redesign` 1.
Main upstream areas (rows): `pkg/jobmanager` (8), `cmd/wsh/cmd` (3), `pkg/utilds` (2), `db/migrations-filestore` (1), `db/migrations-wstore` (1), `frontend/app/block` (1), `frontend/app/view` (1), `pkg/blockcontroller` (1).

## How

- Behavior parity: corked two-phase reconnect, (pid, start-time) identity and last-connector-wins become a pure state machine — evidence: `blueprints/learn/files/pkg/jobmanager/jobmanager.go_learn.md`
- Behavior parity: reattach-or-start is absorbed from the durable shell controller — evidence: `blueprints/learn/files/pkg/blockcontroller/durableshellcontroller.go_learn.md`
- Target idioms: the job supervisor states are persisted as `Job` rows — evidence: `blueprints/learn/files/pkg/jobcontroller/jobcontroller.go_learn.md`
- Security hardening: the attach socket is 0600 and peer-checked, and logs are 0600, redacted and size-capped — evidence: `.b3/leaf_contract.md:45`
- Bounded resources: the output ring defaults to 2 MiB and is replayed on reattach — evidence: `.b3/leaf_contract.md:45`
- Test parity: the reattach replay is asserted by the term pty gate — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (21 rows)

## Why

### Pure state machine for reconnect
- driver: upstream interleaves reconnect logic with I/O, which makes races hard to test
- alternatives: port the imperative flow, which is worse because it cannot be property-tested
- tradeoff: an extra layer between I/O and the logic
- significance: reattach correctness is testable without PTYs
- level: V (`blueprints/learn/files/pkg/jobmanager/jobmanager.go_learn.md` mapping: pure state machine)

### (pid, start-time) process identity
- driver: a pid alone can be reused after a job exits
- alternatives: pid only, which is worse because a client could attach to the wrong process
- tradeoff: needs a platform-specific start-time query
- significance: prevents cross-job confusion
- level: I (inferred from the jobmanager note)
