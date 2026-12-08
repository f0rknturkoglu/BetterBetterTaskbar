# Changelog

All notable changes to BBTaskbar are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-08

### Added
- **One-click updates.** Settings › About checks GitHub for a newer release (and once a day in the background,
  which can be turned off). When one is found the row turns into **Update now**: it downloads the release's
  `bettertaskbar.exe`, checks it against `SHA256SUMS.txt`, swaps the binary and restarts the taskbar in a few
  seconds. Nothing installs without a click. Installed copies also show the new version under Windows'
  Installed apps.
- A 72-second launch film on the website.
- **macOS-style top bar.** A second bar along the top edge with its own **Top Bar** settings page:
  - A system menu on the left (About This PC, System Settings, BetterTaskbar Settings, Force Quit); it can open the
    Windows Start menu instead.
  - The active app's icon and name, followed by **Window** (Minimize, Maximize/Restore, Center, Close) and **View**
    (Task View, previous / next / new desktop, Always Awake) menus.
  - Widgets go on the left, in the centre or on the right; clicking a widget in settings cycles Right → Center → Left →
    Off. Clock position, Search, system tray and Quick Settings can each be turned off.
  - Adaptive surface: light glass over the desktop, a crisp bar under a maximized window. Glass / Solid / Clear /
    Liquid Glass material and its own opacity.
  - Hides in fullscreen apps and slides in when the pointer rests at the top edge.
  - The Dynamic Island can merge into the bar's centre like a MacBook notch.
  - Pinned tray icons fold away behind a chevron; clickable pills show when Focus, Night Light or mic mute is on.
  - Double-clicking empty space maximizes or restores the active window; the scroll wheel sets volume, switches
    desktop or changes brightness.
  - Every widget has its own compact top-bar design instead of the dock tile squeezed onto one line: CPU / RAM /
    GPU as labelled micro meters, upload over download for network speed, numbered desktops, an input-source badge,
    battery gauges, logos with a percentage for AI quotas, and icon-only buttons for action widgets (no more
    "Click to mute" hints in the bar).
  - The top bar adapts to its width: when widgets do not fit, they switch to a tighter form (values without
    captions, the current desktop only), the app title shortens, and only then are widgets left out, starting
    furthest from the right edge. It never scrolls.
- `--export-dock-qa <dir>` renders the dock in every edge / layout / size (dark and light) for design review.
- `--export-top-bar <dir>` renders the top bar and every widget's top-bar design to PNGs (dark and light) for design
  review.
- Antigravity's own logo on its AI quota badge.

### Fixed (dock, website)
- The website's scripts did not run at all (a stray backtick in the glass shader ended its source early): no scroll
  steps, parallax, replica or toggles in any browser.
- The website froze for up to ~30 s on a first visit on Windows (Chrome / Edge compile WebGL through Direct3D): the
  wallpaper is now drawn by its own small shader into a texture and the glass samples it, and shaders compile in the
  background with the static wallpaper shown meanwhile. Canvases that are off screen no longer render; fonts and the
  screenshot preloads no longer hold up the first paint.
- pure-white: widget cards were nearly invisible on the white bar. Bundled theme packs you never edited are now
  refreshed on update (edited ones are kept).
- Full-width bars no longer show a rim or rounded corners along the screen edges.
- At Large size the widget text grows with the icons.
- A fixed-width dock that overflows ends on the last whole item instead of cutting a widget in half, and the overflow
  arrows no longer cover a card; the wheel scrolls an overflowing dock without Shift.
- Left / right docks: the app/widget divider (drag it to resize), Split as two pieces, up/down overflow arrows,
  shadows no longer clipped at the ends, and the dock starts below the top bar instead of running under it.

### Fixed (top bar)
- Adding or removing a widget from the top bar's right-click menu changed the bottom dock instead; dragging top bar
  widgets reordered the dock's list.

### Changed
- Checking for updates no longer opens the browser, and the separate, always-visible "Install latest update" row is
  gone: the update row offers the install only when there is something to install.
- Update downloads must match the release's SHA-256 checksum; a release without one is refused instead of installed
  unchecked. GitHub's rate limit, a missing release and offline errors are told apart.
- If an update can't be written (for example in a protected folder), the app says so before closing instead of
  quitting, and a swap that fails halfway brings the previous version back.
- Liquid Glass is clearer: frost 15 % → 6 %, the tint never darkens, and the tone is applied only where the wallpaper
  would fight the text, so the refraction shows through. Settings you never touched move to the new tuning once.
- Media, volume and tray flyouts open below the top bar when they are opened from it.
- Turning on the top bar no longer removes the widgets and tray from the bottom dock unless you ask for it
  (**Move bottom dock widgets to top bar**).
- The settings sidebar is a little tighter so the new Top Bar page fits.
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
- The Liquid Glass sliders and the "Center" alignment were the last settings rows without a Turkish translation.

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
