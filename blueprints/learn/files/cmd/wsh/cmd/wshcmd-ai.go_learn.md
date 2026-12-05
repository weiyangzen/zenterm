# cmd/wsh/cmd/wshcmd-ai.go
- source_path: `cmd/wsh/cmd/wshcmd-ai.go`
- source_hash: `468e24c3835340d8faaa923651db628379d436fef71a01d4f492bd947c28da51`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh ai [-m msg] [-s] [-n] [files... | -]` pushes context into the Wave AI sidebar of the current tab. It accepts at most 15 inputs and reads stdin (`-`) at most once. Directories become a JSON listing (up to 500 entries). Files are MIME-sniffed: PDFs (5 MB cap) and images (7 MB) stay binary, and everything else is treated as text (200 KB cap) and rejected if it contains binary data. Each attachment goes base64-encoded to the **tab's frontend route** (`waveaiaddcontext`, 30 s timeout), one RPC per file, after an optional new-chat RPC and before an optional final message/submit RPC.
Side effects: file contents leave the machine once the AI submits them to a cloud model. This command is the CLI bridge into the AI subsystem that DEC-03 drops.

## How
- Input caps (count, stdin once, per-type size) are enforced client-side before anything is sent — evidence: `cmd/wsh/cmd/wshcmd-ai.go:85`
- Content-based MIME detection on the bytes, not on the extension — evidence: `cmd/wsh/cmd/wshcmd-ai.go:55`
- A binary-content guard keeps non-text blobs out of text attachments — evidence: `cmd/wsh/cmd/wshcmd-ai.go:145`
- Routed to the tab's frontend (`MakeTabRouteId`), because the chat state lives in the renderer — evidence: `cmd/wsh/cmd/wshcmd-ai.go:168`
- Ordered multi-RPC protocol: new chat, then the files one by one, then the text/submit — evidence: `cmd/wsh/cmd/wshcmd-ai.go:196`

## Zenterm mapping
- Dropped (DEC-03 cuts the AI panel/aiusechat). `zt` has no `ai` verb. The generic lesson, enforcing caps and binary detection client-side before transfer, applies to `zt file cp` and to the remote upload in `zenterm-conn`.
