# pkg/userinput/userinput.go
- source_path: `pkg/userinput/userinput.go`
- source_hash: `b5b96c69083c6d818b308d2e427594d28d55df9b297df4ddb349a0bb04827048`
- disposition: harden_port → plt:zenterm-conn
- depth: how

## What
A blocking request/response broker that lets backend code (SSH host-key TOFU, passphrase, password, keyboard-interactive, wsh install consent) ask the user something.
- Request: `UserInputRequest` carries the query text (optionally markdown), the response type (`confirm`/`text`), a title, `PublicText` (echo or mask), a checkbox message, button labels and a timeout.
- Response: `UserInputResponse` carries the confirm flag, the text, a checkbox state or an error message.
- Providers: the `UserInputProvider` interface is pluggable. The default `FrontendProvider` publishes a `userinput` event on the wps bus and waits on a per-request channel, which `userinputservice` fills when the UI answers.

Risks: secrets travel as plain Go strings over the event bus. If the window cannot be resolved, the prompt goes to every window.

## How
- Pluggable provider: `SetUserInputProvider` replaces the global provider. Its only caller is the `cmd/test-conn` dev harness, whose CLI provider has an `AutoAccept` flag. That is the only path where host keys are accepted silently, and it is not part of the app. evidence: `pkg/userinput/userinput.go:148`, `cmd/test-conn/testutil.go:81`
- Per-request rendezvous: a UUID-keyed channel with buffer 1, registered under a lock and removed via defer, so late answers are dropped rather than leaked. evidence: `pkg/userinput/userinput.go:59`, `pkg/userinput/userinput.go:108`
- The deadline is shared with the UI: `TimeoutMs` comes from the ctx deadline (30s default), so the UI countdown matches the backend timeout. evidence: `pkg/userinput/userinput.go:111`
- Scope resolution follows block, then tab, then workspace, then window, using the blockId placed in ctx by genconn. On failure it falls back to broadcasting to all windows. evidence: `pkg/userinput/userinput.go:85`, `pkg/userinput/userinput.go:117`
- Outcomes: ctx done gives the error "timed out waiting for user input". A non-empty `ErrorMsg` becomes an error. Callers treat both as user-cancel. evidence: `pkg/userinput/userinput.go:133`, `pkg/userinput/userinput.go:137`
- Reply path: the service does a non-blocking send on `Channels[requestId]` and reads the map without the handler lock, which is a data race against register and unregister. evidence: `pkg/service/userinputservice/userinputservice.go:15`

## Zenterm mapping
- `zenterm-conn` defines a `PromptBroker` trait with typed prompt kinds: `HostKeyTofu{host, key_type, sha256}`, `Passphrase`, `Password`, `KbdInteractive{echo}`, `Confirm`. A host-key *mismatch* is never a prompt; it is a terminal error.
- Secret answers come back as `secrecy::SecretString`, are never logged, and travel only over the 0600 UDS + PEERCRED IPC. Prompts are scoped to the requesting pane or window, with no broadcast fallback. Per-request `oneshot` channels replace the shared map.
- Auto-accept providers exist only under `#[cfg(test)]` and are never in release builds.
