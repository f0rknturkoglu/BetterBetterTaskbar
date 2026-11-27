# BBTaskbar CLI / Script Widget Templates (Waybar / YASB Model)

Every script prints a single compact UTF-8 JSON object per update (poll mode) or one JSON object per line (`mode: "Stream"`):

```json
{"primary":"PRs: 3","secondary":"2 review","progress":0.6,"state":"warn","color":"#F59E0B","tooltip":"3 open pull requests"}
```

Fields:
- `primary` (required): Main dock label (<= 16 chars recommended)
- `secondary` (optional): Subtitle shown on medium tiles
- `progress` (optional): `0.0..=1.0` fill bar (or `"percent": 0..=100`)
- `state` (optional): `"ok"` | `"warn"` | `"danger"`
- `color` (optional): `#RRGGBB` accent tint override
- `tooltip` (optional): Detailed multi-line card shown when clicking the widget

Paste any single-line `powershell` command or script path (`powershell -NoProfile -File ...`) into **Settings -> Widgets -> Custom Script Command**.
