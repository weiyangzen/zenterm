# pkg/blocklogger/blocklogger.go
- source_path: `pkg/blocklogger/blocklogger.go`
- source_hash: `9bfdb261e88139af8e3bd13fb8596c07175d3ac4e3d15ce51d4be536611d2155`
- disposition: harden_port → term:zenterm-durable-job
- depth: how

## What
A tiny "log into the block's terminal" facility. Code that runs on behalf of a block (connection setup, shell start, wsh install) gets a context carrying `{BlockId, Verbose}` via `ContextWithLogBlockId`. `Infof` and `Debugf` then format messages, convert `\n` to `\r\n` for the terminal, base64 them and queue them to a 1000-entry channel.
A single runner goroutine sends each entry synchronously as `ControllerAppendOutputCommand` over the bare wsh RPC client, and the message shows up in that block's terminal output. Without a block context the calls do nothing. `Debugf` also requires the verbose flag.
Side effects: RPC traffic and terminal output. Risks: messages are dropped silently when the queue is full, and anything formatted (for example swap tokens in `[conndebug]` lines) ends up in the user-visible scrollback and term file.

## How
- Context-scoped routing: the target block and verbosity travel in `context.Context` under a private key type, so deep helpers can log to the right pane without extra parameters. evidence: `pkg/blocklogger/blocklogger.go:46`
- Non-blocking enqueue: a select with a default case drops messages when the 1000-slot buffer is full, so logging never stalls connection or shell setup. evidence: `pkg/blocklogger/blocklogger.go:61`, `pkg/blocklogger/blocklogger.go:18`
- Ordered delivery: a single consumer goroutine sends messages one by one and waits for each response, which keeps per-process ordering. evidence: `pkg/blocklogger/blocklogger.go:28`
- Terminal-safe newlines: LF becomes CRLF so the text renders correctly in raw-mode xterm. evidence: `pkg/blocklogger/blocklogger.go:70`
- Verbosity gate: `Debugf` emits only when the context was created with verbose=true (connection debug mode). evidence: `pkg/blocklogger/blocklogger.go:86`

## Zenterm mapping
- `zenterm-durable-job` / `zenterm-pty` keep a context-scoped pane logger: a `tracing` span field `block_id` plus a bounded `mpsc` that `try_send`s into a dim-styled pane overlay.
- Hardening: logged values go through the zero-secret redaction layer (`secrecy::SecretString`, never formatted). Tokens, passwords and env values are never written to scrollback, and drop counts are reported instead of silently lost.
