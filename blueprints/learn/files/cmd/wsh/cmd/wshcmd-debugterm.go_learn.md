# cmd/wsh/cmd/wshcmd-debugterm.go
- source_path: `cmd/wsh/cmd/wshcmd-debugterm.go`
- source_hash: `4697706f8dbad54ec035146b5796e3ff0af7936035205b5b59fb3b3605c5dd3a`
- disposition: clean_port → term:zenterm-sh
- depth: how

## What
`wsh debugterm [-b ref] [--size N] [--mode hex|decode] [--stdin | --input file]` inspects the raw byte stream a terminal block recently received. It is a developer tool for VT/escape-sequence bugs. Input is either the last N bytes (default 1000) fetched via `debugterm` RPC (base64), or offline data from stdin or a file. Offline input may be raw bytes, a JSON array of `{data}` records, or a JSON array of strings, and offline modes skip RPC setup entirely. `hex` mode prints a hex dump. `decode` mode is a small VT tokenizer that prints one annotated line per token: `TXT` (quoted text, with CRLF runs split and cursor-forward `CSI n C` folded into spaces and annotated), `CSI` (with SGR descriptions, DEC private mode set/reset names such as 1006 SGR mouse, and command names), `OSC code data`, `DCS`/`PM`/`APC` payloads, bare `ESC x`, and `BEL`.

## How
- RPC setup is conditional: offline inputs bypass auth, so the tool works on captured logs anywhere — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:120`
- Tolerant input parsing tries a JSON struct array, then a string array, then falls back to raw bytes — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:143`
- The CSI parser stops at the first final byte in 0x40-0x7E and treats unterminated sequences as running to the end of the buffer (never reads out of bounds) — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:467`
- OSC terminates on BEL or ST (`ESC \`), and DCS/PM/APC terminate on ST only, which matches the ECMA-48 string rules — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:497`
- The text scanner stops on C0 controls and invalid UTF-8, letting `\n`, `\r` and `\t` through, so binary garbage is shown separately instead of being folded into text — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:526`
- Every payload is printed with ASCII-safe quoting, so inspecting hostile output cannot itself inject escapes — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:268`
- Cursor-forward runs are coalesced into text, so TUI output that fakes spaces with `CSI C` stays readable — evidence: `cmd/wsh/cmd/wshcmd-debugterm.go:252`

## Zenterm mapping
- Becomes a `zenterm-vt` dev tool (`zt debug term`, behind the `debug` feature) that reuses the **real** hardened parser's token stream instead of a second ad-hoc tokenizer, so the decoder and the emulator cannot disagree. Its output always uses escape-safe quoting.
- The capture side reads from the per-block raw ring buffer in `zenterm-vt`. Its offline mode doubles as the fixture viewer for the LRN-006 escape-sequence attack corpus.
