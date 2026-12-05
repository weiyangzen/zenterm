# frontend/util/fontutil.ts
- source_path: `frontend/util/fontutil.ts`
- source_hash: `0fe7f0959212abf542ced6e3808d9f9b0e1279e2600e366cf935d6b7ad96ac5b`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Registers the app's bundled web fonts with `document.fonts` and starts loading them: Inter (one
variable woff2, weights 100-900) for UI, JetBrains Mono (200/400/700 woff2) and Hack Nerd Mono
(regular/bold/italic/bold-italic ttf, registered under the family name "Hack") for terminal/code.
`loadFonts()` is called from `initBare` in `wave.ts`, and the window reports ready only after
`document.fonts.ready` resolves.
Defect: the Hack loader sets the wrong guard flag (`isHackFontLoaded` instead of
`isHackNerdFontLoaded`), so its idempotence check never trips; harmless today because it runs once.

## How
- Fonts are added programmatically via the `FontFace` API rather than CSS `@font-face`, so loading starts at bootstrap instead of on first use — evidence: `frontend/util/fontutil.ts:19`
- Each loader is guarded by a module flag for idempotence — evidence: `frontend/util/fontutil.ts:15`
- Guard bug in the Hack loader (checks one flag, sets another) — evidence: `frontend/util/fontutil.ts:43`
- Inter uses a single variable-weight file to cover the full weight range with one fetch — evidence: `frontend/util/fontutil.ts:77`
- Eager loading of all eight faces at startup, coupled to the "ready" gate, puts font I/O on the cold-start critical path — evidence: `frontend/wave.ts:72`

## Zenterm mapping
- Terminal text uses CoreText (macOS) / FreeType (Linux) via GPUI's text system in `zenterm-term-view`; UI chrome uses the system font (SF Pro Text / Inter on Linux) per `ARCHITECTURE_SPEC.md` 4.2, so no UI font needs bundling.
- Any bundled mono/Nerd font is embedded in the binary and registered lazily (glyph atlas filled on demand), never blocking the first frame, consistent with the `<= 100 ms` cold-start target.
