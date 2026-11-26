<p align="center">
  <img src="assets/brand/bbtaskbar.svg" alt="BetterBetterTaskBar (BBTaskbar) Icon" width="128" height="128" />
</p>

# BetterBetterTaskBar (BBTaskbar)

**A native Rust + Win32 + Direct2D taskbar, dock, Dynamic Island, Fluent flyout & productivity suite for Windows 11.**  
Zero .NET · Zero Electron · Hardware-accelerated Direct2D + DirectWrite + DWM Acrylic/Mica · Full Turkish & English Settings UI · Microsoft PowerToys Integration.

- **Repository:** https://github.com/f0rknturkoglu/BetterBetterTaskbar

---

## Core Architecture & Verified Metrics

Measured with `cargo build --release` (`BetterBetterTaskBar (BBTaskbar) v0.1.0`):
- **Working Set RAM:** `28.68 MB` (`--perf-bench`)
- **Direct2D Avg Frame Time:** `542.9 µs` across 200 frames (`--perf-bench`)
- **Unit & Integration Tests:** 39 / 39 passing (`cargo test`), 0 Clippy warnings (`cargo clippy --all-targets -- -D warnings`)

---

## Key Features

- **Native Self-Healing Dock & Safe Taskbar Replacement**
  - Safely hides Windows `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` with emergency crash/freeze recovery journal and `--restore`.
  - Heartbeat & crash-loop circuit breaker watchdog + Windows Task Scheduler logon autostart (`BetterTaskbar_AutoStart`).
  - Horizontal (`Bottom`/`Top`) and vertical (`Left`/`Right`) edges, `Floating` / `Split` / `FullWidth` / `Pixels` (overflow scrolling with chevron buttons) layouts, macOS-style spring fisheye magnification, Dynamic Adaptive Opacity, and per-monitor docks.
- **Window Previews, Context Menu & Aero Peek**
  - Live DWM thumbnail cards on hover (`LiveThumbnail`).
  - Right-click context menu on preview cards: **Restore**, **Always on Top**, **Snap Left**, **Snap Right**, **Maximize**, **Minimize**, and **Close Window**.
  - Click-through **Aero Peek** live full-window preview after 350 ms card hover.
- **Microsoft PowerToys Collaboration Hub (`54` Widgets Total)**
  - **PowerToys Hub** widget & popover triggering FancyZones Editor, Color Picker, Text Extractor (OCR), Screen Ruler, Workspaces, and PowerToys Settings.
  - Defers screen color sampling to PowerToys Color Picker when installed, and supports `powertoys`, `fancyzones`, `ocr`, and `ruler` in the Smart Launcher.
- **54 Built-in Taskbar Widgets & AI Coding Quotas**
  - Clock & Date (Standard, Flip, Minimal Analog), World Clocks, Sunrise/Sunset, Weather, Day Progress, Stopwatch, Countdown, Focus Pomodoro, Screen Time, To-Dos, Quick Notes, Calendar (`.ics`), System Stats, Top CPU/RAM, Brightness, Network Speed, Battery, Wireless Battery, Storage, USB Eject, Media + WASAPI FFT Visualizer, Audio & Per-App Mixer, Quick Settings, Night Light, Do Not Disturb, Crypto, Currency, GitHub Activity, Virtual Desktops, Screenshot, Color Picker, and **PowerToys Hub**.
  - Local AI usage/quota monitors: **Claude**, **Codex**, **ChatGPT**, **Gemini CLI**, **Grok**, **GLM Coding Plan**, **Antigravity**, **OpenCode**, **Copilot**, **DeepSeek**, and **OpenRouter**, with an interactive `AI Limits` popover.
- **Dynamic Island & Fluent 2 Flyouts**
  - Top-pill Dynamic Island displaying media, timers, system stats, and OSD alerts.
  - Fluent Media Flyout (6 positions, seekbar, shuffle/repeat, album-art accent), Per-App Volume Mixer with WASAPI peak highlights, Lock Keys OSD, and Up Next notifications.
- **12 Bundled Theme Packs & Full Turkish / English Localization**
  - Liquid Glass, Pure White, macOS Sonoma, Cyberpunk Neon, Nordic Frost, OLED Noir, Fluent Win11, Sunset Amber, etc.
  - 14 locale JSON packs (`assets/locales/`), with complete **Turkish (`tr-TR`)** and **English (`en-US`)** coverage across the dock, popovers, preview menus, and every Settings page.

---

## Build, Test & Diagnostics

```powershell
# Format check & strict lint
cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Run all 38 tests
cargo test

# Build release executable
cargo build --release

# Launch BBTaskbar
.\target\release\bettertaskbar.exe

# Open Settings directly
.\target\release\bettertaskbar.exe --settings

# Emergency / manual native Windows taskbar restore
.\target\release\bettertaskbar.exe --restore

# Version, health & performance verification
.\target\release\bettertaskbar.exe --version
.\target\release\bettertaskbar.exe --health
.\target\release\bettertaskbar.exe --smoke-test
.\target\release\bettertaskbar.exe --perf-bench
```

---

## License

MIT License.
