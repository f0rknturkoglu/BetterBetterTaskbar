<p align="center">
  <img src="assets/brand/bbtaskbar.svg" alt="BBTaskbar icon" width="112" height="112" />
</p>

<h1 align="center">BetterBetterTaskBar (BBTaskbar)</h1>

<p align="center">
  <b>The taskbar Windows should have shipped.</b><br>
  A dock, taskbar, Dynamic Island, media &amp; volume flyouts and a widget bar for Windows 10 / 11 —
  written from scratch in Rust on Direct2D, with a real GPU liquid glass shader.
</p>

<p align="center">
  <a href="https://f0rknturkoglu.github.io/BetterBetterTaskbar/"><b>Website</b></a> ·
  <a href="https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/latest"><b>Download</b></a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="https://github.com/f0rknturkoglu/BetterBetterTaskbar/issues">Issues</a>
</p>

<p align="center">
  <img src="docs/assets/screens/dock-liquid-light.png" alt="BBTaskbar dock with the Liquid Glass surface, apps and widgets (captured at 136 % scaling)" />
</p>

- **One 5 MB executable.** No .NET, no Electron, no WebView, no background services.
- **~0.8 ms** average Direct2D frame, ~0.5 % idle CPU, ~30–45 MB private memory with widgets.
- **Safe by design:** a watchdog and recovery journal always bring the Windows taskbar back.

---

## Screenshots

All captures are lossless, taken from the running app. The website has a loupe for pixel peeping.

![The whole desktop in daily use](docs/assets/screens/desktop.png)
<sub>Daily use: the whole 1920 × 1080 screen at 100 % scaling, real settings, liquid glass on (desktop icons hidden)</sub>

The dock close-ups below are rendered at 136 % scaling.

![Liquid Glass, dark UI](docs/assets/screens/dock-liquid-dark.png)
<sub>Liquid Glass · dark UI — adaptive legibility keeps white text readable without a grey veil</sub>

![Glass off, light UI](docs/assets/screens/dock-clear-light.png)
<sub>Glass off (Clear) · light UI</sub>

![Split layout](docs/assets/screens/dock-split-liquid.png)
<sub>Split layout — apps and widgets in separate liquid capsules</sub>

![Tokyo Night](docs/assets/screens/dock-glass-tokyo-night.png)
<sub>Tokyo Night theme pack</sub>

![Full-width taskbar layout](docs/assets/screens/dock-fullwidth-glass.png)
<sub>Full-width taskbar layout</sub>

![Optional top status bar](docs/assets/screens/topbar-dark.png)
<sub>Optional top status bar — app name left, date centred, compact widgets right</sub>

<p align="center"><img src="docs/assets/screens/settings.png" alt="Settings window" width="760" /></p>

---

## Liquid Glass

<p align="center">
  <img src="docs/assets/glass/app-default.png" alt="Liquid glass capsule over a pixel-art forest, rendered by the app's own shader" />
</p>

Select **Appearance & Surfaces → Dock surface → Liquid Glass (GPU)**. The bar is rendered by an HLSL pixel shader
([`assets/shaders/liquid_glass.hlsl`](assets/shaders/liquid_glass.hlsl)) on a private Direct3D 11 device
([`src/render/liquid_glass.rs`](src/render/liquid_glass.rs)). Its optics follow published pixel-level measurements of
macOS 26's own Liquid Glass ([emribilemir/liquid-glass-research](https://github.com/emribilemir/liquid-glass-research)):

- **Arc lens, flat face** — nothing is magnified across the middle. Within `r/2` of the edge each pixel looks *inward*
  along a circle arc, `shift = A·(1 − √((2−t)·t))`, `t = d/H`, with `A = r` and `H = r/2` (r = half the bar's height),
  the curve fitted to Apple's glass. The outermost pixels mirror content from deep inside; no light comes from outside.
- **Smooth rim** — where the arc squeezes the wallpaper, four taps along the normal average each pixel's footprint, so
  the fold stays smooth instead of stair-stepping.
- **macOS's tone, see-through** — luminance follows the shape of the measured curve (macOS: black → 32,
  white → 185; capped at 155 here under white glyphs, which macOS would recolour instead; the mirrored lift under dark
  glyphs) while colour keeps its hue with a small gain. The tone is applied in full only where the wallpaper would
  fight the glyphs (bright areas under white text, dark areas under dark text) and at about half strength elsewhere and
  over the lens rim, so the wallpaper and its refraction show through. A darken halo (`min(page, blur)`, 45 % on the
  face, 25 % at the rim) dims bright fine detail so text stays readable.
- **Edge read, highlight, hairline** — the outermost pixels pick up the wallpaper just outside the glass; a highlight
  runs along the top and bottom edges only (`|n_y|^3.5`); a one-pixel dark hairline sits just outside the round ends
  (`|n_x|^3`).
- **Optional** — Frost (default 6 %; 0 = macOS's focused, fully clear look; 1 = the diffuse background-window look) and
  Dispersion (macOS shows none; confined to the rim here).
- **Accurate backdrop** — the wallpaper for the bar's monitor is resolved through `IDesktopWallpaper`
  (per-monitor images, fill / fit / stretch / center / tile / span, background colour) and decoded once on a worker thread.
  Wallpaper and slideshow changes are picked up automatically.
- **Cheap** — the shader only re-runs when geometry, parameters or wallpaper change (moving the mouse costs nothing); it pauses in battery saver
  and while auto-hidden. When a real window sits behind the bar it falls back to Direct2D glass, so it never shows a stale image.
  Screenshots and recordings keep working because nothing captures the screen.

Tune it under **Appearance & Surfaces** (Refraction, Dispersion and Frost sliders) or in `settings.json`
(`liquid_glass_refraction`, `liquid_glass_dispersion`, `liquid_glass_frost`, 0–1). Render the exact shader over any
image without touching your desktop:

```powershell
bettertaskbar.exe --liquid-glass-preview glass.png --backdrop wallpaper.jpg --frost 0.06 --refraction 0.6 --theme dark
```

The website's Liquid Glass lab runs a line-for-line WebGL port of the same shader.

---

## Features

- **Dock & taskbar** — floating, full-width or split layouts on any edge; spring magnification; drag-to-reorder with FLIP
  animations; window grouping, live thumbnails, middle-click new instance, wheel to cycle windows, Win+1…0.
- **Dynamic Island** — media, volume, battery and Bluetooth events morph into a pill; scroll to switch media sessions,
  right-click to pin one. Playing sessions win over paused browser tabs.
- **Flyouts** — media controls with seek bar, per-app volume mixer, lock-key OSD and an Up Next card, six anchor positions.
- **Per-state surfaces** — separate looks for desktop, normal window, maximized, fullscreen game, Start open and battery
  saver, plus per-app `exe|*title glob*` rules with `#RRGGBBAA` tints or `:hide`.
- **Real tray & jump lists** — bridges Explorer's notification area so app tray menus (Steam, Discord, VPN clients) just work;
  right-click any app for Pinned / Recent / Tasks jump lists read from Windows' own OLE stores.
- **Dual bars & multi-monitor** — an optional macOS-style top bar with its own work-area reservation; dock on every
  monitor. The top bar has a system menu, the active app's icon and name with **Window** / **View** menus, widgets placed
  left, centre or right, Search, Quick Settings and a foldable tray. It adapts its surface to what is behind it, hides in
  fullscreen apps until you rest the pointer at the top edge, can merge the Dynamic Island as a notch, and turns
  double-click and the scroll wheel into maximize, volume, desktop or brightness controls.
- **Script widgets** — any PowerShell / CLI that prints JSON (or streams JSONL) becomes a widget, sandboxed in a Job Object.
  Templates in [`examples/widgets/`](examples/widgets/).
- **Themes** — 12 built-in packs, icon packs, wallpaper-sampled accent colour, Solid / Glass / Clear / Liquid Glass surfaces.
- **PowerToys integration** — quick launcher with `=math`, `>cmd`, Run, Color Picker and FancyZones shortcuts.
- **Settings app** — searchable settings for every option, profiles and full backups; 14 languages.
- **Self-healing** — crash/freeze watchdog, recovery journal, `--restore` shortcut in the Start menu.
- **Verified updates** — per-user installer (no admin), WinGet manifest, in-app updater with SHA-256 verification.

### Honest status: what is polished and what is not

- **Bottom dock / taskbar** is where nearly all the design work went. That is what the screenshots show.
- **Left, right and top dock positions** work (AppBar reservation, auto-hide, magnification) but have had far less
  testing and design attention: expect rough edges in vertical layouts, flyout placement and widget sizing.
- **The top bar** is new: menus, widget zones and fullscreen reveal are in, but it has seen much less daily use than the dock,
  and the screenshot above still shows its earlier layout.

### Widgets are experimental

There are 55 built-in widget tiles — clock, weather, media & spectrum, CPU / RAM / GPU rings, network, storage, Bluetooth
battery, focus timer, calendar (`.ics`), to-dos, notes, world clocks, crypto & currency, AI quota rings for 12 providers,
PowerToys hub and more. Every widget has had a first design pass, but they are still young; expect visual changes
between releases. Bug reports and design feedback are very welcome.

AI quota tiles only show a percentage when the provider itself reports one: Claude (signed in with the Claude Code
CLI), Gemini and Antigravity (read locally from the running Antigravity app) and OpenRouter keys with a spending limit.
The others show sign-in status or recent activity rather than an estimate.

---

## How it compares

| | **BBTaskbar** | Windows 11 taskbar | TranslucentTB | RoundedTB | Seelen UI | YASB |
|---|---|---|---|---|---|---|
| What it is | **Dock + taskbar replacement** | Built-in | Transparency for the native taskbar | Rounds / splits the native taskbar | Web-based desktop shell | Status bar |
| Built with | **Rust + Direct2D** | XAML / C++ | C++ | C# / .NET | Tauri + WebView2 | Python + Qt |
| Own dock with magnification | ✅ | ❌ | ❌ | ❌ | ✅ | ❌ |
| Built-in widgets | ✅ 55 + script widgets | ◐ Widgets board | ❌ | ❌ | ✅ | ✅ |
| Per-state transparency | ✅ + per-app rules | ❌ | ✅ | ❌ | ◐ theme-based | ◐ theme-based |
| GPU refraction shader | ✅ HLSL | ❌ | ❌ | ❌ | ❌ | ❌ |
| Dynamic Island + OSD flyouts | ✅ | ◐ basic OSD | ❌ | ❌ | — | — |
| Extra runtime required | **None** | None | None | .NET | WebView2 | Bundled Python |

<sub>Compiled from each project's public documentation, November 2026. “—” = not a documented feature. Spot something out of date? Please open an issue.</sub>

---

## Install

| Option | |
|---|---|
| **Installer** | [`BBTaskbar-Setup-x64.exe`](https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/latest/download/BBTaskbar-Setup-x64.exe) — per-user, no admin prompt; adds Start menu shortcuts for Settings and “Restore Windows Taskbar”. |
| **Portable** | [`BBTaskbar-portable-win64.zip`](https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/latest/download/BBTaskbar-portable-win64.zip) — a single `bettertaskbar.exe`. |
| **WinGet** | `winget install f0rknturkoglu.BBTaskbar` (once the manifest is accepted into `winget-pkgs`). |

Builds are not code-signed yet, so SmartScreen may ask for confirmation; every release ships a `SHA256SUMS.txt`.
Settings live in `%LOCALAPPDATA%\BetterTaskbar`. Uninstalling restores the Windows taskbar.

### Command line

```powershell
bettertaskbar.exe --settings        # open Settings (also forwards to a running instance)
bettertaskbar.exe --restart         # restart the running instance cleanly
bettertaskbar.exe --restore         # bring the Windows taskbar back (emergency)
bettertaskbar.exe --quit            # stop the running instance
bettertaskbar.exe --health          # one-line health report
bettertaskbar.exe --perf-bench      # memory + Direct2D frame-time benchmark
bettertaskbar.exe --check-update    # query the latest GitHub release
bettertaskbar.exe --click-slot widget:Weather [--right]   # automation: click a dock / top-bar slot
bettertaskbar.exe --liquid-glass-preview out.png [--backdrop img] [--frost 0..1] [--refraction 0..1] [--theme dark|light]
```

For documentation screenshots, `BBTASKBAR_SCALE_OVERRIDE=1.4` makes every BBTaskbar surface render as if the display
ran at 140 % scaling, so a 100 % monitor can produce genuinely high-resolution captures.

---

## Build from source

Requires Rust stable (MSVC toolchain) on Windows 10 / 11.

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
.\target\release\bettertaskbar.exe
```

Releases are produced by [`.github/workflows/release.yml`](.github/workflows/release.yml) when a `vX.Y.Z` tag that
matches `Cargo.toml` is pushed: it runs the checks, builds the binary, portable zip and Inno Setup installer, writes
`SHA256SUMS.txt`, generates WinGet manifests with the real installer hash and publishes the GitHub Release.

The website lives in [`docs/`](docs/) and is served by GitHub Pages (Settings → Pages → Deploy from branch `main`, folder `/docs`).

## License

[MIT](LICENSE)
