# frontend/app/hook/useDimensions.tsx
- source_path: `frontend/app/hook/useDimensions.tsx`
- source_hash: `c88558509a9e58a7695b830d351b166f5ffbcb665544a1b709ad2c8c5301c7a5`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: how

## What
Three React hooks wrapping `ResizeObserver` for element size tracking: `useDimensionsWithCallbackRef(debounceMs)` returns a callback ref, a ref object and the latest content rect; `useOnResize(ref, callback, debounceMs)` invokes a callback on resize; `useDimensionsWithExistingRef(ref, debounceMs)` returns a rect for an existing ref (and reads `getBoundingClientRect` on render). Used by responsive overlays (e.g. connstatusoverlay at 30 ms debounce), typeahead modal sizing and widgets.

## How
- First measurement is applied immediately; subsequent ones are debounced, giving correct first paint without resize storms — evidence: `frontend/app/hook/useDimensions.tsx:35`
- `useOnResize` uses an explicit first-call flag for the same purpose — evidence: `frontend/app/hook/useDimensions.tsx:78`
- One observer per hook instance, re-targeted by unobserving the old element when the element changes — evidence: `frontend/app/hook/useDimensions.tsx:47`
- Observer disconnected on unmount — evidence: `frontend/app/hook/useDimensions.tsx:56`
- Callback-ref variant reacts to element swaps via state; the existing-ref variant explicitly does not react to ref changes — evidence: `frontend/app/hook/useDimensions.tsx:105`
- The existing-ref variant forces layout by reading bounding rect during render (perf cost) — evidence: `frontend/app/hook/useDimensions.tsx:147`

## Zenterm mapping
- Unnecessary in GPUI: layout bounds are known at paint time (`Bounds<Pixels>` in `prepaint`), so responsive breakpoints (e.g. compact buttons under 350 px) are computed directly in zenterm-window-shell elements with no observers or debouncing.
