# Changelog

All notable changes to BBTaskbar are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed
- Every built-in widget had a design pass: clearer wording (no more "Snip", "#HEX", "6P", "DND"), full names
  instead of truncated ones, no duplicated status pills, and popover headers in one style.
- The first-run lineup is Media, Audio, Battery and Clock.
- Service widgets show their own logos (Claude, Gemini, OpenAI, Copilot, GitHub, Bitcoin, …), drawn from
  Simple Icons (CC0); the generic star icon is gone.
- AI quota tiles show real figures only: Claude's subscription usage (Claude Code CLI sign-in), the Gemini and
  Antigravity pools from the running Antigravity app, and OpenRouter limits. Others show activity instead of a guess.

### Fixed
- Weather showed a sun in every weather; it now follows the condition.
- Sunrise & Sunset invented 06:30 / 18:30 where the sun does not rise or set.
- A paused Media widget waits 15 s (was 6 s) before it hides, so a short pause no longer resizes the dock.
- The Light theme's charging bolt was invisible; "−4°" lost its minus sign; 12-hour clocks showed "01:17 PM".
- A failing script widget kept its old progress bar.

### Removed
- The liquid glass no longer brightens where the mouse pointer is; moving the mouse over the bar no longer
  re-renders the glass.

## [0.1.0] - 2026-11-27

First public release.

### Added
- Native Rust + Direct2D dock / taskbar replacement: floating, full-width and split layouts on any edge, spring
  magnification, drag-to-reorder, window grouping, live thumbnails, Win+1…0.
- Dynamic Island, media flyout with seek bar, per-app volume mixer, lock-key OSD and Up Next card.
- **Liquid Glass** surface rendered by an HLSL pixel shader on Direct3D 11 over the per-monitor wallpaper (resolved via
  `IDesktopWallpaper`, all fit modes), modelled on published measurements of macOS 26's own glass: the arc lens
  (`A = r`, `H = r/2`, inward only, flat face), area-sampled rim, macOS's luminance tone shape with hue kept (no dark tint
  layer or ground shadow), darken halo, edge read, top/bottom highlight and a dark hairline outside the round ends.
  Falls back to Direct2D glass when a window sits behind the bar.
- Refraction, Dispersion and Frost sliders under Appearance & Surfaces (defaults: macOS's lens, no dispersion, light
  frost); untouched earlier defaults migrate to them.
- `--liquid-glass-preview` renders the shader over any image (GPU self-test and documentation renders), with
  `--theme dark|light` for the tone under light or dark glyphs.
- `BBTASKBAR_SCALE_OVERRIDE` renders every surface at a chosen DPI scale for high-resolution documentation captures.
- Per-state surface matrix (desktop, window, maximized, fullscreen, Start, battery saver) and per-app `#RRGGBBAA` rules.
- Explorer notification-area bridge and OLE jump lists (Pinned / Recent / Tasks).
- Bluetooth battery levels follow the connection: a paired device that disconnected is hidden instead of showing
  its last level; opening the card or Quick Settings re-reads levels at once, and an open card refreshes every 5 s.
- Icon-only widgets (Notifications, Do Not Disturb) centre their icon in the card and in the top bar.
- Optional top status bar with its own AppBar work-area reservation, laid out like a menu bar: Start and the
  foreground app name on the left, date and time centred, compact single-line widgets (hover capsules instead of
  cards), quick settings and tray on the right; no magnification or app divider.
- `--click-slot <key> [--right]` clicks a dock or top-bar slot in the running instance through the normal input
  path (automation, UI tests and documentation captures).
- 55 built-in widgets (experimental) and multi-instance JSON / JSONL script widgets in Job Objects.
- 12 theme packs, icon packs, wallpaper accent colour, 14 UI languages.
- Watchdog, recovery journal and `--restore`; per-user Inno Setup installer, portable zip, WinGet manifests,
  SHA-256 verified in-app updater.
- Project website in `docs/` (GitHub Pages): interactive replica of the dock with the real fisheye springs and
  glyph geometry, fully interactive flyouts rebuilt from captures of the app (weather, wireless devices, volume
  mixer, PowerToys hub, calendar, quick settings, tray, context menus), switchable wallpapers including layered
  pixel-art scenes, a WebGL port of the liquid glass shader, and lossless captures with a loupe.

### Fixed
- The top status bar was never created when it was already enabled at startup.
- `--restart` could exit as a duplicate instance when the previous one took longer than 800 ms to close.
- `--settings` did nothing while BBTaskbar was running (Start menu "BBTaskbar Settings" shortcut); it now opens
  Settings in the running instance.
- The uninstaller now stops BBTaskbar before restoring the Windows taskbar.

[Unreleased]: https://github.com/f0rknturkoglu/BetterBetterTaskbar/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/f0rknturkoglu/BetterBetterTaskbar/releases/tag/v0.1.0
