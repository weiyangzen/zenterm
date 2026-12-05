# pkg/util/fileutil/mimetypes.go
- source_path: `pkg/util/fileutil/mimetypes.go`
- source_hash: `1a97302e15c05d09b9f8474c28894400058eb2de5c4e8455adf33352ecb8f6da`
- disposition: port_p1 → plt:zenterm-core
- depth: how

## What
Pure data file: one large package-level map (~1260 entries) from lowercase file extension (with leading dot) to MIME type, covering
IANA application/audio/image/video types plus developer-oriented `text/*` types for source files (Go, Rust, Python, TypeScript,
Markdown, etc.). Consulted first by MIME detection so results are platform-independent and source files are recognized as text.
No logic, no side effects.

## How
- Single static map keyed by dotted lowercase extension, initialized at package load — evidence: `pkg/util/fileutil/mimetypes.go:6`
- Source-code extensions map to specific `text/x-*` types so previews treat them as text rather than octet-stream — evidence: `pkg/util/fileutil/mimetypes.go:1189`
- Some custom non-IANA types are used (e.g. a TSX type) to drive editor language selection — evidence: `pkg/util/fileutil/mimetypes.go:1135`
- Lookup precedence over the OS MIME database is enforced by the caller, which checks this table before stdlib — evidence: `pkg/util/fileutil/fileutil.go:124`

## Zenterm mapping
- Becomes a compile-time `phf::Map` (or `match`) in `zenterm-core`; zenterm can trim it to the types its native viewers handle (text/code, images, markdown) since zero-JS preview never renders HTML/SVG as active content.
