# frontend/app/element/markdown.scss
- source_path: `frontend/app/element/markdown.scss`
- source_hash: `e99bf0ceb55134520533b4e717d140d3431be44cd9e5ebc31f9a743ffd280bd5`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Typography for rendered Markdown: configurable font family/size via CSS variables, heading scale (2em → 0.85em), full-width images, blockquote styling, code blocks with wrapped pre text and hover-revealed action buttons (copy/execute), inline code in the fixed font size, selected-block highlight, compact variants, and a TOC side panel capped at 40% width with depth-indented items.

## How
- Font family/size driven by variables so views can override — evidence: `frontend/app/element/markdown.scss:19`
- Code-block actions appear only on hover — evidence: `frontend/app/element/markdown.scss:142`
- TOC limited to 40% of the width — evidence: `frontend/app/element/markdown.scss:206`

## Zenterm mapping
- Heading scale, code-block surface and hover actions become zenterm-file-preview typography tokens (UI font SF Pro/Inter, code in the terminal font) drawn natively.
