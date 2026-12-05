# zenterm-vt rationale (LRN-005 transform)

## What

A headless VT core with a streaming security sanitizer (OSC 52, OSC 8, CSI reports, paste), signal extraction (OSC 7, 133, 16162), search and key encoding. It absorbs `frontend/app/view/term/*` parsing and OSC handling and the term halves of `termwrap`.

Traceability footprint: 33 rows in `blueprints/learn/traceability_index.tsv` name this crate (12 as primary owner).
Modes: `generated_support` 6, `many_to_one` 3, `one_to_many` 24. Dispositions: `clean_port` 4, `harden_port` 5, `port_p0` 18, `port_p1` 1, `replace_redesign` 5.
Main upstream areas (rows): `frontend/app/view` (18), `cmd/wsh/cmd` (4), `emain` (2), `frontend/util` (2), `pkg/jobmanager` (2), `pkg/util/shellutil` (2), `frontend/app/element` (1), `pkg/blockcontroller` (1).

## How

- Behavior parity: OSC handlers become typed `TermSignal`s, and the cwd, prompt, shell-state and title signals are kept — evidence: `blueprints/learn/files/frontend/app/view/term/osc-handlers.ts_learn.md`
- Security hardening: OSC 52 `?` reads are blocked unconditionally, writes are capped at 64 KiB (stricter than upstream), and a focus-only policy is available — evidence: `.b3/leaf_contract.md:50`
- Security hardening: OSC 8 is allowlisted (https, http, mailto; file needs confirmation), CSI 21t and other reports are blocked, and paste markers and C0 are stripped — evidence: `.b3/leaf_contract.md:74`
- Target idioms: xterm.js is replaced by an alacritty_terminal core with an SPSC ring and a dirty-line bitset — evidence: `blueprints/learn/files/frontend/app/view/term/termwrap.ts_learn.md`
- Test parity: upstream OSC tests are audit-only, and `vt/` plus `security/` T-02..T-05 and T-14 fixtures drive the gate — evidence: `verify/gates/gate_trm_vt.sh`
- Incremental verifiability: there is no gpui dependency, and the sanitizer is fuzzable as a pure streaming function — evidence: `.b3/leaf_contract.md:67`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (33 rows)

## Why

### Sanitizer in the VT core, not in the view
- driver: every pane must be protected, including ones not focused or rendered
- alternatives: filter in the renderer, which is worse because background panes and logs bypass it
- tradeoff: the core carries a policy dependency
- significance: fail-closed coverage for T-02..T-05
- level: V (`blueprints/learn/files/frontend/app/view/term/osc-handlers.ts_learn.md` mapping: sanitizer in the VT core)

### Stricter OSC 52 cap than upstream
- driver: clipboard bombs can freeze the UI
- alternatives: the upstream 75 KiB cap (upstream already refuses `?` readback, review R-04), which is looser; zenterm keeps the read block and tightens the cap to 64 KiB decoded, enforced in the streaming sanitizer before the VT core
- tradeoff: very large legitimate copies are refused
- significance: bounded memory per sequence
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:14` T-02)
