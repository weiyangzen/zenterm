# pkg/util/utilfn/marshal.go
- source_path: `pkg/util/utilfn/marshal.go`
- source_hash: `2a63466febcca0c05cda89a6af4ba26ecc759b55b0c12ade39466c876c21f2c5`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
JSON/reflection conversion helpers: indented JSON without HTML escaping, a "pretty or empty" variant, re-unmarshal (convert one shape
to another through JSON), `mapstructure` decoding keyed by `json` tags, hand-rolled reflective map↔struct conversion, `data:` URL
decoding (base64 or percent-encoded, default `text/plain`), JSON string quoting, and a binary-content heuristic (NUL or control bytes
other than tab/LF/CR). Used across RPC, config, AI tooling and file preview. Risks: reflective setters can panic; lossy conversions.

## How
- Pretty JSON disables HTML escaping (so `<`, `>`, `&` stay literal) and strips the encoder's trailing newline — evidence: `pkg/util/utilfn/marshal.go:22`
- Re-unmarshal round-trips through JSON bytes to convert between loosely and strictly typed representations — evidence: `pkg/util/utilfn/marshal.go:36`
- Map→struct sets only exported fields present in the map, trying exact type, assignable, pointer-wrap, then `Convert`; a `json:"-"` tag falls back to the Go field name rather than skipping — evidence: `pkg/util/utilfn/marshal.go:128`
- Pointer-field path takes the address of a non-addressable value, which would panic at runtime (latent bug) — evidence: `pkg/util/utilfn/marshal.go:156`
- Data URL decoding splits header/payload at the first comma, chooses base64 vs percent-decoding by `;base64` marker; percent path uses query-unescape (turns `+` into space) — evidence: `pkg/util/utilfn/marshal.go:198`
- Binary detection: any NUL or C0 control byte other than tab/LF/CR marks data as binary — evidence: `pkg/util/utilfn/marshal.go:221`

## Zenterm mapping
- Disappears in Rust: `serde_json::to_string_pretty` (no HTML escaping by default), `serde_json::from_value`/`to_value` replace re-unmarshal, mapstructure and reflective map↔struct; data URLs via the `data-url` crate in `zenterm-core`.
- Binary heuristic is kept (small pure fn) for the zero-JS native preview's text-vs-binary decision.
