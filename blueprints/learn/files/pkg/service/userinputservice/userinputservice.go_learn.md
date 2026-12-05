# pkg/service/userinputservice/userinputservice.go
- source_path: `pkg/service/userinputservice/userinputservice.go`
- source_hash: `5cfd8030917d3589823edc292fa2e44af2b62ad158f6cf72fd08efd35413f63b`
- disposition: redesign_clean → plt:zenterm-srv
- depth: how

## What
Single-method service delivering a frontend answer to a pending backend user-input request (e.g. SSH password, host-key confirmation). `SendUserInputResponse` looks up the response channel by request id in the global user-input handler and sends the response.
No return value, no error path. Risks: an unknown or already-consumed request id is silently dropped; the channel map is read without visible locking here.

## How
- Request/response correlation is by `RequestId` into a map of channels owned by the userinput package — evidence: `pkg/service/userinputservice/userinputservice.go:15`
- Delivery is non-blocking (`select` with `default`): if no receiver is waiting (timed out, duplicate answer) the response is discarded rather than blocking the HTTP handler — evidence: `pkg/service/userinputservice/userinputservice.go:14`, `pkg/service/userinputservice/userinputservice.go:16`

## Zenterm mapping
- `zenterm-conn` TOFU/host-key and auth prompts use an in-process oneshot channel per request id; keep "non-blocking, drop late or duplicate answers" and add an explicit timeout result so a missing answer fails closed (host key rejected).
- Transport is typed `zenterm-rpc` (or direct GPUI call), never HTTP.
