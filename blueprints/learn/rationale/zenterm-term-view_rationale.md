# zenterm-term-view rationale (LRN-005 transform)

## What

The 120 Hz GPUI terminal pane: cell grid, glyphs, cursor, selection, IME, search pill, link tooltip, prompt gutter and paste confirmation. It absorbs the view halves of `frontend/app/view/term/*`, the search widget and font utilities.

Traceability footprint: 27 rows in `blueprints/learn/traceability_index.tsv` name this crate (13 as primary owner).
Modes: `generated_support` 7, `many_to_one` 2, `one_to_many` 18. Dispositions: `harden_port` 1, `port_p0` 17, `redesign_clean` 1, `replace_redesign` 8.
Main upstream areas (rows): `frontend/app/view` (17), `frontend/app/element` (4), `frontend/util` (2), `frontend/app/block` (1), `frontend/app` (1), `pkg/service/blockservice` (1), `pkg/wshutil` (1).

## How

- Behavior parity: the pane model owns the PTY handle, status, focus and key policy (Cmd-arrow navigation, Shift-Enter, Cmd-K) — evidence: `blueprints/learn/files/frontend/app/view/term/term-model.ts_learn.md`
- Target idioms: the xterm.js WebGL renderer becomes native GPUI with a CoreText or FreeType atlas — evidence: `blueprints/learn/files/frontend/app/view/term/termwrap.ts_learn.md`
- Security hardening: paste goes through `sanitize_paste` with a confirmation toast, and OSC 8 Cmd-click follows `link_verdict` — evidence: `.b3/leaf_contract.md:99`
- Security hardening: `CdTo` is accepted only when the shell is Ready, otherwise `TerminalBusy` — evidence: `.b3/leaf_contract.md:99`
- Behavior parity: the search pill moves from a generic widget to a terminal-owned Cmd+F pill — evidence: `blueprints/learn/files/frontend/app/element/search.tsx_learn.md`
- Test parity: goldens plus T-05, T-13 and T-14 cases, the 100 MB flood and key-to-photon checks — evidence: `blueprints/learn/validation_policy.md`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (27 rows)

## Why

### Native renderer instead of an embedded web terminal
- driver: the latency target (4 ms or less key-to-photon) and the memory target (45 MB or less) rule out a JS heap
- alternatives: xterm.js in a webview, which is worse because it reintroduces a browser runtime and its attack surface
- tradeoff: IME, font shaping and selection must be built natively
- significance: meets the performance pillar
- level: V (`blueprints/ARCHITECTURE_SPEC.md:102` key-to-photon target)

### Busy-shell gating of cd
- driver: injecting `cd` into vim or an agent CLI corrupts the user's work
- alternatives: always inject, which is worse because of T-13
- tradeoff: the user must open a split terminal when the shell is busy
- significance: files can never act on a busy PTY
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:25` T-13)
