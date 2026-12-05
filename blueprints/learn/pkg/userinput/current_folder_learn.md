# pkg/userinput
- folder: `pkg/userinput`
- depth: why

## What
A backend-to-UI prompt broker in a single file, `userinput.go`. It defines the `UserInputRequest`/`UserInputResponse` types, a pluggable `UserInputProvider`, and the default `FrontendProvider`. The provider publishes a wps `userinput` event scoped to the requesting window and blocks on a per-request channel until `userinputservice` delivers the answer or the ctx expires.

Prompt producers:
- SSH host-key TOFU (unknown key, missing known_hosts file);
- passphrase, password and keyboard-interactive auth;
- wsh install consent, for both SSH and WSL.

## How
- Producers call only `GetUserInput(ctx, req)` and never touch the bus or UI. evidence: `pkg/userinput/userinput.go:144`, `pkg/remote/sshclient.go:536`
- The provider can be swapped globally (used by the CLI test harness). evidence: `pkg/userinput/userinput.go:148`
- Window scoping comes from the blockId that genconn places in the ctx. evidence: `pkg/userinput/userinput.go:85`
- Answers come back through a separate service package that writes to the channel map. evidence: `pkg/service/userinputservice/userinputservice.go:15`

## Why
### A leaf broker package so the transport code never depends on the UI
- driver: sshclient, conncontroller and wslconn need interactive decisions, but must stay free of frontend and window concepts.
- alternatives: callbacks threaded through `ConnectToClient`. Worse because the signatures would get wide across ProxyJump recursion.
- tradeoff: a hidden global dependency, a blocking call inside SSH callbacks, and a 60s timeout per prompt.
- significance: the security prompts (TOFU) all go through one choke point that can be audited. Zenterm keeps a single `PromptBroker`.
- level: I (likely because every prompt site in `remote` and `conncontroller` calls the package-level `userinput.GetUserInput`)

### Pluggable provider interface
- driver: run connection flows headless (the `cmd/test-conn` CLI) with a terminal prompt or auto-accept.
- alternatives: a hard-wired frontend. Worse because connection logic could not be tested end-to-end.
- tradeoff: a global swap point that could silently auto-accept host keys if misused in production.
- significance: test seams on security decisions must be compile-time gated. Zenterm restricts auto-accept to `#[cfg(test)]`.
- level: I (likely because the only `SetUserInputProvider` caller is `cmd/test-conn/testutil.go:81` with an `AutoAccept` flag)

## Zenterm mapping
- `zenterm-conn::prompt::PromptBroker`: typed prompt kinds (`HostKeyTofu` with a SHA-256 fingerprint, `Passphrase`, `Password`, `KbdInteractive`, `Confirm`) and per-request `oneshot` channels. Secret answers are `SecretString` over the 0600 UDS + PEERCRED IPC and are never logged. A mismatch is never a prompt, and there is no broadcast to unrelated windows.
