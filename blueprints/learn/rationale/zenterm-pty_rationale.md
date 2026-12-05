# zenterm-pty rationale (LRN-005 transform)

## What

A thin audited PTY wrapper (spawn, resize, wait, foreground pid, name and cwd), the only leaf crate allowed `unsafe`. It absorbs `pkg/blockcontroller` process supervision, `pkg/shellexec`, `pkg/util/procinfo` and the PTY half of `pkg/jobmanager`.

Traceability footprint: 19 rows in `blueprints/learn/traceability_index.tsv` name this crate (13 as primary owner).
Modes: `generated_support` 1, `many_to_one` 5, `one_to_many` 13. Dispositions: `clean_port` 1, `harden_port` 17, `replace_redesign` 1.
Main upstream areas (rows): `pkg/blockcontroller` (5), `pkg/util/procinfo` (4), `pkg/jobmanager` (3), `pkg/shellexec` (2), `cmd/wsh/cmd` (1), `frontend/app/store` (1), `pkg/blocklogger` (1), `pkg/wshrpc/wshremote` (1).

## How

- Behavior parity: the reader, writer and waiter task model is kept, with cancellation instead of sleeps for teardown — evidence: `blueprints/learn/files/pkg/blockcontroller/shellcontroller.go_learn.md`
- Behavior parity: the registry and reconcile algorithm, including destroy on connection change, become a typed supervisor — evidence: `blueprints/learn/files/pkg/blockcontroller/blockcontroller.go_learn.md`
- Target idioms: libproc and procfs bindings replace dlopen, and the foreground cwd comes from tcgetpgrp then proc info — evidence: `blueprints/learn/files/pkg/util/procinfo/procinfo.go_learn.md`
- Security hardening: every unsafe block carries `// SAFETY:`, with safe crates preferred (nix, rustix) — evidence: `.b3/leaf_contract.md:3`
- Traceability: the tsunami controller row is a drop that keeps the zero-localhost-listener lesson — evidence: `blueprints/learn/files/pkg/blockcontroller/tsunamicontroller.go_learn.md`
- Test parity: spawn, resize and foreground-name behavior is checked by the term pty gate — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (19 rows)

## Why

### Cancellation tokens instead of sleep-based teardown
- driver: upstream waits fixed intervals for child tasks to stop
- alternatives: keep sleeps, which is worse because of flaky shutdown and lost output under load
- tradeoff: every task must observe the token
- significance: deterministic teardown that tests can assert
- level: V (`blueprints/learn/files/pkg/blockcontroller/shellcontroller.go_learn.md` mapping: CancellationToken and JoinSet instead of sleeps)

### Allowlisted unsafe confined to one crate
- driver: PTY setup needs OS calls (openpty, setsid, tcgetpgrp)
- alternatives: unsafe spread across crates, which is worse because it cannot be audited
- tradeoff: some convenience lost by routing all FFI through one API
- significance: memory-safety review stays tractable (T-12)
- level: V (`blueprints/ARCHITECTURE_SPEC.md:84` unsafe only in allowlisted shims)
