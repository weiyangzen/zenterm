# zenterm-srv rationale (LRN-005 transform)

## What

The headless daemon runtime: ordered startup, store, broker, cwd bus, RPC server, and a redacted 0600 log. It absorbs `cmd/server`, `pkg/service/*` dispatch, `pkg/panichandler`, `pkg/wshrpc/wshserver`, and the srv side of migrations and window identity.

Traceability footprint: 30 rows in `blueprints/learn/traceability_index.tsv` name this crate (16 as primary owner).
Modes: `generated_support` 2, `many_to_one` 3, `one_to_many` 24, `one_to_one` 1. Dispositions: `clean_port` 2, `harden_port` 9, `port_p0` 2, `redesign_clean` 8, `replace_redesign` 9.
Main upstream areas (rows): `frontend/app/store` (4), `emain` (3), `cmd/wsh/cmd` (2), `frontend/layout/lib` (2), `pkg/wshrpc/wshremote` (2), `pkg/wshrpc/wshserver` (2), `cmd/server` (1), `db/migrations-wstore` (1).

## How

- Behavior parity: ordered startup (dirs, lock, store, keys, router, watchers), a single-instance lock and a bounded shutdown flush — evidence: `blueprints/learn/files/cmd/server/main-server.go_learn.md`
- Target idioms: reflection-based HTTP services become typed RPC methods with a `CallCtx` that carries the peer uid — evidence: `blueprints/learn/files/pkg/wshrpc/wshserver/wshserver.go_learn.md`
- Security hardening: zero listening TCP ports, proven by lsof in the parity gate — evidence: `.b3/platform_contract.md:11`
- Security hardening: the log file is 0600 and secrets are redacted — evidence: `.b3/platform_contract.md:274`
- Robustness: panics are isolated at task boundaries — evidence: `blueprints/learn/files/pkg/panichandler/panichandler.go_learn.md`
- Test parity: the daemon parity gate requires the LRN-006 manifest — evidence: `verify/gates/gate_plt_daemon_parity.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (30 rows)

## Why

### In-process daemon for the desktop, headless binary for tests and remote
- driver: upstream runs a separate Go server process talking HTTP and WS to Electron
- alternatives: always a separate process, which is worse because of IPC latency and startup cost against the 100 ms cold-start target
- tradeoff: two entry modes to maintain
- significance: meets the cold-start and RSS targets
- level: V (`blueprints/learn/files/emain/emain.ts_learn.md` mapping: no child backend)

### Sender is always server-stamped
- driver: upstream handlers default the sender only when it is empty
- alternatives: trust the client, which is worse because routes can impersonate each other
- tradeoff: none significant
- significance: audit trails and pub/sub identity are trustworthy
- level: V (`blueprints/learn/files/pkg/wps/wps.go_learn.md` Why: route id as subscriber identity)
