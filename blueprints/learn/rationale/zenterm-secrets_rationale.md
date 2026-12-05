# zenterm-secrets rationale (LRN-005 transform)

## What

OS-keychain secret storage behind a `SecretStore` trait, plus redaction helpers. It absorbs `pkg/secretstore`, the Electron safeStorage bridge, and `zt secret`.

Traceability footprint: 12 rows in `blueprints/learn/traceability_index.tsv` name this crate (3 as primary owner).
Modes: `generated_support` 1, `many_to_one` 1, `one_to_many` 9, `one_to_one` 1. Dispositions: `clean_port` 1, `harden_port` 7, `redesign_clean` 2, `replace_redesign` 2.
Main upstream areas (rows): `pkg/wshrpc` (2), `cmd/wsh/cmd` (1), `db/migrations-wstore` (1), `emain` (1), `frontend/app/store` (1), `pkg/jobcontroller` (1), `pkg/remote` (1), `pkg/secretstore` (1).

## How

- Behavior parity: the name validation regex and lazy access are kept, and hidden bookkeeping keys are dropped — evidence: `blueprints/learn/files/pkg/secretstore/secretstore.go_learn.md`
- Target idioms: the Electron RPC round trip becomes an in-process keychain call with `SecretString` — evidence: `blueprints/learn/files/emain/emain-wsh.ts_learn.md`
- Security hardening: no plaintext fallback, and secrets never appear in Debug output, logs or the store — evidence: `.b3/platform_contract.md:133`
- Security hardening: `zt secret` is reachable only over the local UDS with a uid match, and remote sessions are denied — evidence: `blueprints/learn/files/cmd/wsh/cmd/wshcmd-secret.go_learn.md`
- Test parity: redaction and `Redacted<T>` Debug output are asserted, and T-07 fixtures cover secrets in logs — evidence: `blueprints/learn/validation_policy.md`
- Traceability: secret-related rows from RPC types and migrations name this crate as secondary — evidence: `blueprints/learn/traceability_index.tsv row pkg/wshrpc/wshrpctypes.go`
- Traceability: every absorbed, hardened or dropped invariant is a row with an `absorb:`/`harden:`/`redesign:`/`drop:`/`test-parity:` tag and a back-link to its 1:1 note — evidence: `blueprints/learn/traceability_index.tsv` (12 rows)

## Why

### Refuse plaintext fallback
- driver: upstream falls back to a basic-text encryption backend on Linux without a keyring
- alternatives: silent fallback, which is worse because users believe secrets are protected when they are not
- tradeoff: Linux users without secret-service get an explicit error
- significance: secret-at-rest guarantees are honest
- level: V (`blueprints/learn/files/pkg/secretstore/secretstore.go_learn.md` mapping: refuse plaintext basic_text fallback)

### Secrets never flow to remote zt
- driver: a compromised remote host could otherwise query local secrets over the tunnel
- alternatives: allow with confirmation, which is worse because the prompt can be spoofed and gives a false sense of safety
- tradeoff: remote scripts cannot fetch secrets
- significance: closes a secret-exfiltration path (T-07)
- level: I (inferred from the wshcmd-secret note and the T-07 row)
