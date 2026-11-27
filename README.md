<p align="center">
  <img src="assets/brand/bbtaskbar.svg" alt="BetterBetterTaskBar (BBTaskbar) Icon" width="128" height="128" />
</p>

# BetterBetterTaskBar (BBTaskbar)

**A native Rust + Win32 + Direct2D taskbar, dock, Dynamic Island, Fluent flyout & productivity suite for Windows 11.**  
Zero .NET · Zero Electron · Zero WebView · Hardware-accelerated Direct2D + DirectWrite + DWM Acrylic/Mica + Opt-in Refractive Liquid Glass · Full Turkish & English Settings UI · Microsoft PowerToys Integration.

- **Repository:** https://github.com/f0rknturkoglu/BetterBetterTaskbar

---

## Core Architecture & Verified Metrics

Measured with `cargo build --release` (`BetterBetterTaskBar (BBTaskbar) v0.1.0`):
- **Working Set RAM:** `29.33 MB` (`--perf-bench`, `d2d=true`)
- **Direct2D Avg Frame Time:** `500.1 µs` across 200 frames (`--perf-bench`)
- **Unit & Integration Tests:** `57 / 57` passing (`cargo test`), `0` Clippy warnings (`cargo clippy --all-targets -- -D warnings`)
- **Built-in Widget Catalog:** `55` native tiles (`--health`) + unlimited multi-instance CLI/script JSON & JSONL widgets

---

## Key Features

- **Distribution, Packaging & Verified Auto-Updater (P0.1)**
  - Certificate-free per-user **Inno Setup** installer ([`packaging/inno/bbtaskbar.iss`](packaging/inno/bbtaskbar.iss)) with `--restore` cleanup on uninstall.
  - Portable ZIP packaging, **WinGet** manifests ([`packaging/winget/`](packaging/winget/)), and automated GitHub Actions release pipeline ([`.github/workflows/release.yml`](.github/workflows/release.yml)) with `SHA256SUMS.txt`.
  - Background release checker + SHA-256 verified atomic `--apply-update` flow (`--check-update`).

- **Native Explorer System Tray Bridge & OLE Jump Lists (P0.2)**
  - Non-invasive `ToolbarWindow32` `TRAYDATA` bridge forwarding native right-click callback menus to apps such as Steam, Discord, and VPN clients (`Shift + Right-Click` opens BBTaskbar's quick action menu).
  - Full Windows OLE `StgOpenStorage` `DestList` + `CustomDestinations` Jump List reader showing **Pinned**, **Recent**, and **Tasks** on dock icon right-click.

- **Multi-Instance CLI / Script JSON & Streaming Widget Engine (P1.1)**
  - Run multiple independent `custom:*` PowerShell / CLI / JSONL streaming widgets managed safely inside Win32 Job Objects (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
  - Supports JSON v2 (`primary`/`text`, `secondary`, `progress`, `tooltip`, `state`, `color`) plus ready-to-use templates in [`examples/widgets/`](examples/widgets/).

- **Smart Media Session Pinning & OSD Controls (P1.2)**
  - `prefer_playing_media_session` prevents paused browser tabs from overriding active music players (`Playing` prioritized cleanly; mouse wheel on Dynamic Island cycles sessions; right-click pins/unpins).

- **TranslucentTB State Matrix & Per-App `#RRGGBBAA` Rules (P1.3)**
  - Per-state matrix across **Desktop**, **Normal Window**, **Maximized Window**, **Fullscreen Game**, **Start Menu Open**, and **Battery Saver**.
  - Per-app wildcard title matching (`exe|*glob*`), `#RRGGBBAA` tint overrides, and `:hide` force-hide rules.

- **Opt-In Refractive Liquid Glass Shader (P2.1)**
  - Hardware Direct3D/HLSL SDF edge-refraction effect ([`assets/shaders/liquid_glass.hlsl`](assets/shaders/liquid_glass.hlsl), [`src/render/liquid_glass.rs`](src/render/liquid_glass.rs)) lazily initialized only when `LiquidGlass` material is active, with automatic Direct2D glass fallback.

- **Independent Dual Bars on Same Monitor (P2.2)**
  - Optional independent **Top Status Bar** (`TopStatusBar` + bottom dock with separate `AppBarRegistration` work-area reservations and automatic `DynamicIsland` top clearance).

- **Hardware & Polish Suite (P3)**
  - Wallpaper & Windows DWM dominant accent color sampling ([`src/theme/wallpaper.rs`](src/theme/wallpaper.rs)).
  - Multi-monitor DDC/CI external display brightness (`EnumDisplayMonitors`) with laptop WMI fallback.
  - Bluetooth peripheral battery % badges in Quick Settings + Dynamic Island low/connect OSD alerts.
  - Optional tapered macOS-style Genie minimize transition (`animate_genie_minimize`).

- **Self-Healing Dock, Localization & Developer Tools**
  - Safely hides Windows `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` with emergency crash/freeze recovery journal and `--restore`.
  - Complete English (`en-US`) & Turkish (`tr-TR`) UI localization, 12 built-in themes, WASAPI FFT audio spectrum, 11 AI quota monitors, and PowerToys Hub (`=math`, `>cmd`, Fan/Run/ColorPicker shortcuts).

---

## Install & Build

### WinGet / Per-User Installer
Once a tagged GitHub Release is published (`vX.Y.Z`), install without UAC admin elevation via the Inno Setup user installer (`BBTaskbarSetup-x64.exe`) or WinGet (`winget install f0rknturkoglu.BBTaskbar`).

### Build, Test & Diagnostics

```powershell
# Format check & strict lint
cargo fmt --check
cargo clippy --all-targets -- -D warnings

# Run all 57 tests
cargo test

# Build release executable
cargo build --release

# Launch BBTaskbar
.\target\release\bettertaskbar.exe

# Open Settings directly
.\target\release\bettertaskbar.exe --settings

# Emergency / manual native Windows taskbar restore
.\target\release\bettertaskbar.exe --restore

# Version, health, update check & performance verification
.\target\release\bettertaskbar.exe --version
.\target\release\bettertaskbar.exe --health
.\target\release\bettertaskbar.exe --smoke-test
.\target\release\bettertaskbar.exe --perf-bench
.\target\release\bettertaskbar.exe --check-update
```

---

## License

MIT License.
