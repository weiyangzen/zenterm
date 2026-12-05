# zenterm-conn rationale (LRN-005 transform)

## What

A hardened `russh` SSH connection manager with strict known_hosts, a TOFU prompt, agent forwarding off by default, and an exec/shell/sftp API. It absorbs `pkg/remote/*`, `pkg/genconn`, `pkg/userinput`, `pkg/wsl*` lessons and the connection verbs of `zt`.

Traceability footprint: 53 rows in `blueprints/learn/traceability_index.tsv` name this crate (25 as primary owner).
Modes: `generated_support` 5, `many_to_one` 9, `one_to_many` 39. Dispositions: `clean_port` 15, `harden_port` 25, `port_p1` 2, `redesign_clean` 2, `replace_redesign` 9.
Main upstream areas (rows): `cmd/wsh/cmd` (14), `pkg/remote` (6), `pkg/remote/fileshare` (4), `frontend/app/block` (3), `pkg/genconn` (3), `frontend/app/modals` (2), `frontend/util` (2), `pkg/remote/conncontroller` (2).

## How

- Behavior parity: one actor per host owning the session handle, a published state enum and a sticky error cause — evidence: `blueprints/learn/files/pkg/remote/conncontroller/conncontroller.go_learn.md`
- Security hardening: the host key is checked against known_hosts (hashed hosts, @revoked, @cert-authority) by SHA-256, and a Mismatch or Revoked key fails before auth — evidence: `.b3/platform_contract.md:228`
- Security hardening: agent forwarding is never requested unless explicitly enabled — evidence: `.b3/platform_contract.md:235`
- Target idioms: user prompts become the `HostKeyPrompt` trait, not RPC round-trips to a UI — evidence: `blueprints/learn/files/pkg/service/userinputservice/userinputservice.go_learn.md`
- Test parity: the target-parser and known_hosts tests are authored independently, with T-06 bad-host-key fixtures — evidence: `blueprints/learn/files/cmd/wsh/cmd/wshcmd-ssh_test.go_learn.md`
- Traceability: WSL rows are kept only as connection-abstraction lessons, since WSL is tier-2 — evidence: `blueprints/learn/mapping_policy.tsv row pkg/wsl/*`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (53 rows)

## Why

### Fail closed on host-key mismatch before authentication (parity with upstream, plus @revoked and hashed hosts)
- driver: upstream already fails hard on mismatch (review R-06); zenterm keeps that parity and adds `@revoked` handling and the guarantee that no credential is sent before verification
- alternatives: warn and continue, which is worse because the user clicks through and credentials leak
- tradeoff: a legitimate host-key rotation needs a manual known_hosts edit
- significance: removes T-06 MITM
- level: V (`blueprints/learn/canon/zenterm_security_threat_model.md:18` T-06)

### Actor per host instead of shared locks
- driver: upstream guards connection state with paired mutexes that are easy to misorder
- alternatives: a global mutex map, which is worse because of deadlock risk under reconnect storms
- tradeoff: every operation is a message round-trip to the actor
- significance: reconnect is race-free
- level: I (inferred from the conncontroller note: no lock pairs)
