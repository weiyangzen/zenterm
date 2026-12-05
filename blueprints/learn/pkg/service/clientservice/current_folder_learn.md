# pkg/service/clientservice
- folder: `pkg/service/clientservice`
- depth: why

## What
Single file `clientservice.go` (registered as `client`): operations on the per-install Client singleton and app-global state — client data, tab fetch, merged SSH/WSL connection statuses, window focus MRU, ToS acceptance (which triggers the starter layout), telemetry toggle in config.

## How
- Getter methods build their own short timeout context — evidence: `pkg/service/clientservice/clientservice.go:27`
- ToS acceptance writes the client then bootstraps the starter layout — evidence: `pkg/service/clientservice/clientservice.go:65`
- Connection status aggregates two backends — evidence: `pkg/service/clientservice/clientservice.go:45`

## Why
### Client singleton as the home of app-global state
- driver: install-wide facts (window list/MRU, ToS time, install id) need one owner object.
- alternatives: scatter into config files — worse because window MRU must be transactional with window rows.
- tradeoff: a grab-bag service mixing persistence, connections and config.
- significance: zenterm keeps a singleton client row only for window order; ToS/telemetry vanish.
- level: I (likely because every method here reads or writes the singleton or global registries, `pkg/service/clientservice/clientservice.go:55`)

### Consent-gated first-run content
- driver: do not spawn shells/web widgets before the user accepts terms.
- alternatives: apply the starter layout on workspace creation — worse for consent sequencing.
- tradeoff: an extra round trip and an empty first tab.
- significance: zenterm has no ToS/telemetry, so the first tab gets its terminal immediately (cold start <= 100 ms target).
- level: V (`pkg/wcore/workspace.go:251` "the starter layout will get applied after onboarding modal dismissal")

## Zenterm mapping
- Window MRU → `zenterm-store` client row; connection status → `zenterm-conn` via typed `zenterm-rpc` (`0600` UDS + PEERCRED). ToS/telemetry dropped (`DEC-03`).
