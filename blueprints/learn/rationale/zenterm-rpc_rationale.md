# zenterm-rpc rationale (LRN-005 transform)

## What

Length-prefixed JSON frames over a `0600` UDS with a kernel peer-uid check, a method router and a client used by `zt`. It absorbs `pkg/wshrpc`, `pkg/wshutil`, `pkg/web` (dropped HTTP), `pkg/authkey`, `pkg/wavejwt`, `pkg/streamclient` and the frontend ws/wsh client layers.

Traceability footprint: 69 rows in `blueprints/learn/traceability_index.tsv` name this crate (48 as primary owner).
Modes: `generated_support` 9, `many_to_one` 24, `one_to_many` 34, `one_to_one` 2. Dispositions: `clean_port` 7, `harden_port` 44, `port_p1` 1, `redesign_clean` 7, `replace_redesign` 10.
Main upstream areas (rows): `pkg/wshutil` (10), `cmd/wsh/cmd` (7), `frontend/app/store` (7), `pkg/wshrpc` (6), `pkg/streamclient` (5), `pkg/wshrpc/wshremote` (5), `pkg/web` (4), `pkg/wshrpc/wshclient` (3).

## How

- Behavior parity: switch-style routing, route-id grammar and source stamping are kept — evidence: `blueprints/learn/files/pkg/wshutil/wshrouter.go_learn.md`
- Target idioms: reflection-based command dispatch becomes a closed serde command set split by capability — evidence: `blueprints/learn/files/pkg/wshrpc/wshrpctypes.go_learn.md`
- Security hardening: the shared auth key and JWT are replaced by UID equality from getpeereid/SO_PEERCRED on accept — evidence: `.b3/platform_contract.md:110`
- Security hardening: the HTTP and WS server is dropped entirely (zero TCP); service routes become typed RPC methods — evidence: `blueprints/learn/files/pkg/web/web.go_learn.md`
- Security hardening: frames are capped at 8 MiB, and an oversize frame closes the connection — evidence: `.b3/platform_contract.md:85`
- Test parity: wrong-uid rejection and oversize frames are asserted black-box, and T-01 fixtures cover CSRF and rebinding — evidence: `verify/gates/gate_plt_rpc_config.sh`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (69 rows)

## Why

### UDS plus PEERCRED instead of localhost HTTP/WS plus an auth key
- driver: upstream exposes a local TCP port guarded by a shared key, which is reachable by browsers (DNS rebinding) and by other users
- alternatives: TLS on localhost or a stronger token, which is worse because the port stays reachable and the token can leak through env and logs
- tradeoff: no remote or browser clients, and the socket path length is limited
- significance: removes threat T-01 by construction
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:13` T-01 control)

### PTY bytes are a push-only channel, never a request/response RPC channel
- driver: upstream defines an in-band OSC RPC reader/writer (unwired at the pin, review R-02); zenterm keeps one deliberate in-band channel (`OSC 16162 ; zt`) for remote `zt`, so its scope must be bounded explicitly
- alternatives: full in-band RPC with validation, which is worse because any program printing to the terminal could forge data-reading requests
- tradeoff: remote `zt` gets only push verbs (view/edit/notify/badge/focus) that never return data; everything else needs the UDS or the SSH mux
- significance: output bytes can at most trigger user-visible push actions, never read or exfiltrate data
- level: V (`.b3/leaf_contract.md` zenterm-sh section: in-band fallback limited to push verbs; corrected after non-author review R-02)
