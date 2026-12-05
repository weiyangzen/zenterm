# zenterm-config rationale (LRN-005 transform)

## What

Typed settings and widgets (`settings.toml`, `widgets.toml`), canonical paths, and a last-good-config watcher. It absorbs `pkg/wconfig` with its defaults and presets, `pkg/wavebase` dirs and lock, and frontend config and env helpers.

Traceability footprint: 34 rows in `blueprints/learn/traceability_index.tsv` name this crate (25 as primary owner).
Modes: `generated_support` 2, `many_to_one` 12, `one_to_many` 20. Dispositions: `clean_port` 3, `harden_port` 15, `port_p0` 1, `port_p1` 2, `replace_redesign` 13.
Main upstream areas (rows): `pkg/wconfig/defaultconfig` (9), `frontend/util` (4), `cmd/wsh/cmd` (3), `pkg/wavebase` (3), `pkg/wconfig` (3), `emain` (2), `frontend/app/monaco` (2), `frontend/app/store` (2).

## How

- Behavior parity: the two-layer default plus user merge with a per-file error list is kept — evidence: `blueprints/learn/files/pkg/wconfig/settingsconfig.go_learn.md`
- Target idioms: JSON default files become Rust `Default` impls, and an untyped meta bag becomes typed per-view config — evidence: `blueprints/learn/files/pkg/wconfig/defaultconfig/presets.json_learn.md`
- Behavior fix: the files widget defaults to `$HOT_CWD` and never `~`, eliminating the upstream start-at-home defect — evidence: `.b3/platform_contract.md:151`
- Security hardening: `deny_unknown_fields` closes the connections-config injection hole, and the OSC 52 policy has no Read variant — evidence: `blueprints/learn/files/pkg/wconfig/settingsconfig.go_learn.md`
- Security hardening: dirs are created 0700, with a single-instance flock in the data dir — evidence: `blueprints/learn/files/pkg/wavebase/wavebase-posix.go_learn.md`
- Test parity: env-rooted paths, the defaults and invalid-edit retention are asserted black-box — evidence: `verify/gates/gate_plt_rpc_config.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (34 rows)

## Why

### Typed TOML with deny_unknown_fields instead of open JSON maps
- driver: upstream accepts arbitrary keys, including init-script commands set through RPC
- alternatives: validate a schema at runtime, which is worse because the Rust type and the schema drift
- tradeoff: unknown keys from newer versions are rejected rather than ignored
- significance: config cannot smuggle commands
- level: V (`blueprints/learn/files/pkg/wconfig/settingsconfig.go_learn.md` mapping: closing the SetConnectionsConfigValue hole)

### Files widget bound to $HOT_CWD
- driver: the upstream default widget opens files at `~`, so Files never shows where the user is working
- alternatives: remember the last path, which is worse because it is stale whenever the terminal moves
- tradeoff: the default depends on the hot-CWD bus being wired
- significance: this is Mandate 1 of the product
- level: V (`.b3/platform_contract.md:151` NEVER "~")
