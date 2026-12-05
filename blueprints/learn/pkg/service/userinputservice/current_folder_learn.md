# pkg/service/userinputservice
- folder: `pkg/service/userinputservice`
- depth: why

## What
Single file `userinputservice.go` (registered as `userinput`): one method that routes a frontend answer to the waiting backend prompt (passwords, host-key confirmations, yes/no) by request id.

## How
- Correlates by request id into a channel map owned by `pkg/userinput` — evidence: `pkg/service/userinputservice/userinputservice.go:15`
- Non-blocking send drops answers nobody is waiting for — evidence: `pkg/service/userinputservice/userinputservice.go:16`

## Why
### Prompt ownership stays with the requester; the service only delivers
- driver: backend code (SSH connect) blocks on a channel awaiting user input with its own timeout.
- alternatives: the service stores answers for later pickup — worse because stale answers (e.g. a password) would linger in memory.
- tradeoff: late or duplicate answers are silently lost.
- significance: for zenterm's TOFU/known_hosts flow, a lost answer must fail closed, never auto-accept.
- level: I (likely because the `select`/`default` drop pattern avoids blocking the HTTP handler, `pkg/service/userinputservice/userinputservice.go:14`)

### Separate package for one method
- driver: every service lives in its own package registered in the map.
- alternatives: fold into clientservice — marginally simpler.
- tradeoff: package overhead for consistency.
- significance: none beyond convention.
- level: I (likely because of the uniform one-package-per-service layout, `pkg/service/service.go:30`)

## Zenterm mapping
- `zenterm-conn` prompt requests use in-process oneshot channels keyed by id, delivered from GPUI or `zt` via `zenterm-rpc` (`0600` UDS + PEERCRED); timeouts reject host keys; secrets wrapped in `SecretString`.
