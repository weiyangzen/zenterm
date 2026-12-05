# pkg/service/clientservice/clientservice.go
- source_path: `pkg/service/clientservice/clientservice.go`
- source_hash: `487aad12feac6c01fcf34685e6b68abc67b2536ed979781aa872f0ffd396f2dc`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Client-singleton frontend service: `GetClientData`, `GetTab`, `GetAllConnStatus` (SSH + WSL connection statuses concatenated), `FocusWindow` (window MRU reorder), `AgreeTos` (stamp ToS time, then bootstrap the starter layout), `TelemetryUpdate` (write the telemetry flag into base config).
Dependencies: `wcore`, `wstore`, `conncontroller`, `wslconn`, `wconfig`. Risks: `AgreeTos` ignores the bootstrap error; several calls create their own 2s background context instead of the request context.

## How
- Read-only getters run on a fresh 2s timeout context, independent of the request — evidence: `pkg/service/clientservice/clientservice.go:27`
- Connection status is a merged view across transport backends (SSH then WSL) — evidence: `pkg/service/clientservice/clientservice.go:43`
- ToS acceptance is the trigger for applying the starter layout, sequencing first-run content after consent — evidence: `pkg/service/clientservice/clientservice.go:60`, `pkg/service/clientservice/clientservice.go:65`
- Mutations collect object updates in context and return them to the caller — evidence: `pkg/service/clientservice/clientservice.go:54`, `pkg/service/clientservice/clientservice.go:66`
- Settings writes go to the config layer (file), not the object store — evidence: `pkg/service/clientservice/clientservice.go:73`

## Zenterm mapping
- Client/window MRU and connection-status queries become typed `zenterm-rpc` calls (`0600` UDS + PEERCRED) served by `zenterm-srv`; connection status comes from `zenterm-conn`.
- Dropped: ToS gating and telemetry toggle (`DEC-03`); the starter layout is applied at workspace creation.
