# frontend/app/view/term/termutil.ts
- source_path: `frontend/app/view/term/termutil.ts`
- source_hash: `dc3b9926ab457f4e3563011135e9d8e20143ca73c5a6ab31d6caeb6054490953`
- disposition: port_p0 → term:zenterm-vt+zenterm-term-view
- depth: how

## What
Terminal utilities: selection trimming, cursor style normalization, theme computation with transparency, image MIME table and `createTempFileFromBlob` (pasted image -> temp file via wavesrv RPC), clipboard extraction (`extractClipboardData`, `extractDataTransferItems`, `extractAllClipboardData`) with image/plain/HTML/generic priority modes, `bufferLinesToText` (wrapped rows -> logical lines), `isLikelyOnSameHost` (ssh check for file browser), and `quoteForPosixShell` (for dropped file paths).

## How
- Clipboard priority: images first, then `text/plain`, then `text/html` converted to text, then generic; ClipboardEvent items preferred, Clipboard API as fallback, plain text as last resort — evidence: `frontend/app/view/term/termutil.ts:307`
- HTML paste is converted by assigning the HTML to a detached div's `innerHTML` and reading `textContent`, i.e. untrusted clipboard markup is parsed by the renderer's DOM — evidence: `frontend/app/view/term/termutil.ts:152`
- Pasted images: 5 MB cap and MIME allowlist before writing a temp file through RPC — evidence: `frontend/app/view/term/termutil.ts:83`
- Dropped paths are single-quoted with embedded quotes escaped for POSIX shells — evidence: `frontend/app/view/term/termutil.ts:409`
- Selection copy trims trailing whitespace per line — evidence: `frontend/app/view/term/termutil.ts:16`
- Wrapped buffer rows are concatenated without newlines so copied/queried text matches logical lines — evidence: `frontend/app/view/term/termutil.ts:348`

## Zenterm mapping
- `zenterm-term-view` paste pipeline: plain text only from the pasteboard (no HTML parsing), strip embedded `ESC[200~`/`ESC[201~` and C0 controls, confirm multi-line/dangerous pastes; image paste writes a 0600 temp file natively with the same size/MIME limits. POSIX quoting and logical-line extraction are ported to `zenterm-vt`.
