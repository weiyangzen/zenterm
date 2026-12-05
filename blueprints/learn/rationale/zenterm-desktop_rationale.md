# zenterm-desktop rationale (LRN-005 transform)

## What

The thin master binary that wires the in-process `zenterm-srv`, the chrome shell, and the term and files factories. It absorbs `emain/emain.ts` lifecycle, the global atoms and model, the ws and wshrpc wiring and the renderer bootstrap.

Traceability footprint: 22 rows in `blueprints/learn/traceability_index.tsv` name this crate (16 as primary owner).
Modes: `generated_support` 1, `many_to_one` 9, `one_to_many` 12. Dispositions: `replace_redesign` 22.
Main upstream areas (rows): `frontend/app/store` (10), `emain` (9), `frontend/app/block` (1), `frontend/app/waveenv` (1), `frontend` (1).

## How

- Behavior redesign: one native binary loads config in-process, opens the store, spawns the PTY on the first frame and restores workspaces in the background — evidence: `blueprints/learn/files/emain/emain.ts_learn.md`
- Target idioms: global atoms become a typed `AppState` built before any view, so an uninitialized global cannot exist — evidence: `blueprints/learn/files/frontend/app/store/global-atoms.ts_learn.md`
- Target idioms: the lifecycle is an explicit `AppPhase` enum, and telemetry pings are dropped — evidence: `blueprints/learn/files/emain/emain-activity.ts_learn.md`
- Security hardening: no IPC, no preload and no WebSocket; UI-to-core calls are Rust calls — evidence: `blueprints/learn/files/frontend/app/store/ws.ts_learn.md`
- Traceability: factory registration is the concrete side of the view-api registry contract — evidence: `blueprints/learn/files/frontend/app/waveenv/waveenvimpl.ts_learn.md`
- Test parity: the master E2E gate (cold start, RSS, zero TCP, exploits, goldens) — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (22 rows)

## Why

### Composition root owned by master
- driver: leaves must stay independent, so only one place may know all of them
- alternatives: the shell registers leaves itself, which is worse because chrome would import term and files
- tradeoff: the app crate must be updated for every new view kind
- significance: the boundary holds at the top
- level: V (`blueprints/00_Master_Blueprint.md:101` MST-004 thin app wiring)

### Updater deferred
- driver: an Electron auto-updater is not portable, and a signed native updater needs a key ceremony
- alternatives: ship an unsigned updater, which is worse because it is a supply-chain risk
- tradeoff: manual updates in v1
- significance: no unsigned code path
- level: V (`blueprints/learn/files/emain/updater.ts_learn.md` mapping: native signed updater if added)
