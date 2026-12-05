# cmd/wsh/cmd/wshcmd-debugterm_test.go
- source_path: `cmd/wsh/cmd/wshcmd-debugterm_test.go`
- source_hash: `6830652ea4ca2cc217784b1d13592adc061d12a634252b0f381b989a2f0ddb8b`
- disposition: clean_port → term:zenterm-sh
- depth: what

## What
Unit tests for the `debugterm` formatters and input parser, with no RPC. They check the hex dump formatting, that `decode` mode emits the expected annotated token lines (text, CSI with descriptions, OSC, BEL), the stdin parser on raw bytes, JSON string arrays and JSON `{data}` struct arrays, that `CSI n C` cursor-forward runs are folded into text with the space-count annotation, and the raw passthrough when the input is not JSON. Together they fix the decoder's line format as a stable developer-facing contract.

## Zenterm mapping
- Not copied. The equivalent coverage is independently authored snapshot tests (`insta`) on the `zenterm-vt` token-stream printer, fed from the LRN-006 escape-sequence fixtures (OSC 52, OSC 8, CSI 21 t, bracketed-paste end spoof).
