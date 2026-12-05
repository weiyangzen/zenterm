# zenterm-cwd rationale (LRN-005 transform)

## What

The hot terminal CWD and connection bus with 5-level resolution, debounce, and OSC 7 parsing. It receives secondary rows from OSC handlers, shell integration, preview and files, widgets, the term model and `zt term`.

Traceability footprint: 27 rows in `blueprints/learn/traceability_index.tsv` name this crate (1 as primary owner).
Modes: `generated_support` 1, `one_to_many` 26. Dispositions: `clean_port` 1, `harden_port` 11, `port_p0` 3, `port_p1` 1, `redesign_clean` 2, `replace_redesign` 9.
Main upstream areas (rows): `frontend/app/view` (4), `pkg/util/shellutil` (4), `frontend/app/store` (2), `cmd/wsh/cmd` (1), `frontend/app/block` (1), `frontend/app/modals` (1), `frontend/app/workspace` (1), `frontend/layout/lib` (1).

## How

- Behavior parity: OSC 7 `file://host/path` with percent-decoding is the primary cwd signal, and control characters and relative paths are rejected — evidence: `blueprints/learn/files/frontend/app/view/term/osc-handlers.ts_learn.md`
- New behavior from the canon: the 5-level resolution goes focused term, then MRU term, then tab root, then workspace root, then home — evidence: `.b3/platform_contract.md:210`
- Behavior fix: a focused non-terminal block never steals the hot terminal (zero focus steal) — evidence: `.b3/platform_contract.md:210`
- Target idioms: a debounced crossbeam channel emits only on a change to (block, connection, cwd, level, shell_state) — evidence: `.b3/platform_contract.md:192`
- Traceability: the shell-integration rc rows name zenterm-cwd for the cwd signal — evidence: `blueprints/learn/mapping_policy.tsv row pkg/util/shellutil/shellintegration/*`
- Test parity: LRN-006 `hot_cwd/` fixtures must reach every level — evidence: `verify/gates/gate_plt_hot_cwd.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (27 rows)

## Why

### Dedicated hot-CWD bus instead of per-view cwd lookups
- driver: upstream files views read a static path from block meta, so they start at `~` and never follow the terminal
- alternatives: have files query the focused terminal, which is worse because focus moves to files itself and the target is lost
- tradeoff: one more platform crate and a debounce latency budget (100 ms or less locally)
- significance: enables Mandate 1 with zero focus steal
- level: V (`blueprints/ARCHITECTURE_SPEC.md:161` resolution precedence)

### OSC 7 first, process cwd as fallback
- driver: OSC 7 is immediate and works over SSH, while process inspection works only locally
- alternatives: poll `/proc` or `proc_pidinfo` only, which is worse because it costs CPU and is wrong for remote shells
- tradeoff: shells without integration fall back to coarser signals
- significance: sync in 100 ms or less locally and 250 ms or less over SSH
- level: V (`blueprints/ARCHITECTURE_SPEC.md:168` multi-signal acquisition)
