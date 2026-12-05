# frontend/app/asset/claude-color.svg
- source_path: `frontend/app/asset/claude-color.svg`
- source_hash: `39087116e7a868eef13265337ca486f85ed6ee6e15a0714bf1de6c8d45d00b98`
- disposition: replace_redesign → chrome:zenterm-window-shell
- depth: what

## What
Single-path 24x24 vector of the Claude (Anthropic) starburst mark, sized `1em` so it scales with the
surrounding text. Imported as a React component via vite-plugin-svgr and rendered at 15 px by
`TermClaudeIcon` in `frontend/app/view/term/term.tsx`; `term-model.ts` swaps it into the terminal
block header in place of the default "sparkles" icon when Claude Code is detected running in that
terminal. Pure presentation, no behaviour. It is a third-party brand mark, so trademark use matters.

## Zenterm mapping
- Not carried over. If zenterm surfaces an "agent running" state it uses a neutral glyph from the lazily loaded zenterm icon atlas, driven by `zenterm-shell-integration` process/OSC signals, and ships no third-party brand marks in the binary.
