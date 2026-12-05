# frontend/app/view/preview/preview-streaming.tsx
- source_path: `frontend/app/view/preview/preview-streaming.tsx`
- source_hash: `53098310b5dc6702670a82e68b0a4db6bf7529c4467b97e421dea206a5ff2ccb`
- disposition: replace_redesign → files:zenterm-files-model+zenterm-file-preview+zenterm-files-view
- depth: how

## What
`streaming` specialized view for binary media. Builds a URL to the local Wave web server `/wave/stream-file?path=wsh://<conn>/<path>` and hands it to native browser elements: `<iframe>` for PDF (Chromium PDF viewer), `<video>`, `<audio>`, and a pan/zoom `<img>` wrapper (react-zoom-pan-pinch) with zoom in/out/reset controls. Unknown types show "Preview Not Supported".

## How
- Media never goes through the RPC base64 path; it is streamed over HTTP from the local backend, which proxies remote connections — evidence: `frontend/app/view/preview/preview-streaming.tsx:64`
- The remote-qualified path is encoded into the query string via `formatRemoteUri` — evidence: `frontend/app/view/preview/preview-streaming.tsx:61`
- PDF is delegated to an iframe (browser PDF engine with its own JS) — evidence: `frontend/app/view/preview/preview-streaming.tsx:68`
- The image view adds pinch/zoom via a transform wrapper centered on init — evidence: `frontend/app/view/preview/preview-streaming.tsx:35`

## Zenterm mapping
- `zenterm-file-preview`: native image decode (png/jpeg/gif/webp, SVG rasterized without scripts) with GPUI pan/zoom; PDF/audio/video are "Open externally" (no embedded engine), keeping zero-JS and the idle-RSS budget; no local HTTP server (zero TCP), bytes read via the files model with size caps.
