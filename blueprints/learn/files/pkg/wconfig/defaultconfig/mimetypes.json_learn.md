# pkg/wconfig/defaultconfig/mimetypes.json
- source_path: `pkg/wconfig/defaultconfig/mimetypes.json`
- source_hash: `72117ab2c1829bab4391beb47aae6482ac4edea4b03c938989e48672e4309700`
- disposition: harden_port → plt:zenterm-config
- depth: what

## What
About two dozen MIME type (or top-level type such as `audio`, `image`, `text`, plus the pseudo-type `directory`) to icon/color mappings used by the file browser/preview listing. Values are Font Awesome icon names and optional CSS color variables (e.g. directories use the terminal bright-blue variable). Matches `MimeTypeConfigType`; users may extend or override per key. Pure presentation data.

## Zenterm mapping
- `zenterm-config` keeps a MIME/extension → icon token table consumed by the files leaf (`05_Leaf_HotCwdFiles_Widgets`); colors become design tokens from `zenterm-view-api` instead of CSS variables.
