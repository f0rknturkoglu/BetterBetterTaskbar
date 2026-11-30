// BBTaskbar — Widget Gallery, Real Direct2D Popovers & Script Marketplace

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const ASSET_VER = "2";

const esc = (s) =>
  String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));

const AI_WIDGET_PROMPT = `Write a single-file PowerShell (.ps1) widget script for BBTaskbar (Windows 10/11).
Requirements:
- Print EXACTLY ONE compact UTF-8 JSON line to stdout using ConvertTo-Json -Compress.
- Schema fields:
  primary (string, required, <= 16 chars)
  secondary (string, optional, <= 24 chars)
  progress (number 0.0..1.0, optional)
  state ("ok" | "warn" | "danger", optional)
  color ("#RRGGBB", optional)
  tooltip (string, optional multi-line details for popover)
- Wrap API/CLI calls in try/catch with -ErrorAction SilentlyContinue and fast timeouts (<= 5s).
- Output a safe fallback JSON object on offline/error instead of throwing.`;

// All 55 built-in widgets matching WIDGET_CATALOG in src/widgets/mod.rs
export const WIDGETS = [
  // Time & Weather (7)
  { id: "Clock", name: "Clock", cat: "Time & Weather", pop: "Clock", settings: true, desc: "Time & date in Standard, Flip, or AnalogMinimal style (12h/24h, optional seconds).", actions: ["Click: Monthly calendar & world clocks", "Settings"] },
  { id: "WorldClocks", name: "World Clocks", cat: "Time & Weather", pop: null, settings: true, desc: "Columnar multi-city clock tile showing up to 3 timezones at once.", actions: ["Settings: Configure cities"] },
  { id: "SunriseSunset", name: "Sunrise & Sunset", cat: "Time & Weather", pop: "SunriseSunset", settings: true, desc: "Live solar arc curve with sunrise/sunset times, countdown to next transition & daylight duration.", actions: ["Click: Solar noon, twilight & golden hours", "Settings"] },
  { id: "Weather", name: "Weather", cat: "Time & Weather", pop: "Weather", settings: true, desc: "Current temperature (°C/°F), sky condition & precipitation chance.", actions: ["Click: 5-day forecast & humidity", "Settings"] },
  { id: "DayProgress", name: "Day Progress", cat: "Time & Weather", pop: "DayProgress", settings: false, desc: "Circular day ring + percentage, remaining hours, and W / M / Y mini breakdown bar.", actions: ["Click: Day / Week / Month / Year breakdown"] },
  { id: "Stopwatch", name: "Stopwatch", cat: "Time & Weather", pop: "Stopwatch", settings: false, desc: "60s sweep ring with elapsed timer and inline Play/Pause + Lap/Reset buttons.", actions: ["Click: Live laps popover", "Right-click: Start / Lap / Reset"] },
  { id: "Countdown", name: "Countdown", cat: "Time & Weather", pop: "Countdown", settings: false, desc: "Remaining time ring with inline Play/Pause/Restart and Reset/+1m controls.", actions: ["Wheel: ±1m", "Click: 1m–1h presets", "Right-click: Presets"] },

  // System & Hardware (13)
  { id: "SystemStats", name: "System Stats", cat: "System & Hardware", pop: "SystemStats", settings: true, desc: "Columnar CPU, RAM, GPU %, GPU temperature & battery meters; stacked CPU/RAM bars in Small.", actions: ["Click: Live sparklines & Task Manager", "Settings"] },
  { id: "TopCpu", name: "Top CPU App", cat: "System & Hardware", pop: "TopCpu", settings: false, desc: "Highest CPU-consuming process name, circular load ring, and bottom meter bar.", actions: ["Click: Top 5 CPU processes & TaskMgr"] },
  { id: "TopRam", name: "Top RAM App", cat: "System & Hardware", pop: "TopRam", settings: false, desc: "Top memory process name, load ring, and formatted MB/GB footprint.", actions: ["Click: Top 5 RAM processes & TaskMgr"] },
  { id: "Brightness", name: "Brightness", cat: "System & Hardware", pop: "Brightness", settings: false, desc: "DDC/CI & internal panel brightness ring with amber bar.", actions: ["Wheel: ±5%", "Click: Multi-monitor sliders & Night Light"] },
  { id: "NetSpeed", name: "Net Speed", cat: "System & Hardware", pop: "NetSpeed", settings: false, desc: "Live download (↓) & upload (↑) speeds with dual activity bar.", actions: ["Click: Live throughput graph & session totals"] },
  { id: "Battery", name: "Battery", cat: "System & Hardware", pop: "Battery", settings: false, desc: "Dynamic battery vector gauge with charge bolt, percentage, and remaining time.", actions: ["Click: Power source & Energy Saver card"] },
  { id: "BluetoothBattery", name: "Bluetooth Battery", cat: "System & Hardware", pop: "BluetoothBattery", settings: true, desc: "Connected Bluetooth headphones, mice & XInput controller battery ring with device icon.", actions: ["Click: Wireless battery ring grid + Refresh", "Settings"] },
  { id: "Storage", name: "Storage", cat: "System & Hardware", pop: "Storage", settings: false, desc: "System drive free GB, usage ring, and bottom capacity bar.", actions: ["Click: All drives card (click drive to open)"] },
  { id: "UsbEject", name: "USB Eject", cat: "System & Hardware", pop: "UsbEject", settings: false, desc: "Attached removable USB drive counter/letters with safe-eject glyph.", actions: ["Click: Open or Safely Eject drives"] },
  { id: "OnScreenKeyboard", name: "On-Screen Keyboard", cat: "System & Hardware", pop: null, settings: false, desc: "Shows OSK active status with highlighted keyboard badge.", actions: ["Click: Toggle OSK", "Right-click: Touch Keyboard / Settings"] },
  { id: "Notifications", name: "Notifications", cat: "System & Hardware", pop: null, settings: false, desc: "Notification Center & Do Not Disturb status indicator.", actions: ["Click: Win+N", "Right-click: DND / Notification settings"] },
  { id: "VirtualDesktops", name: "Virtual Desktops", cat: "System & Hardware", pop: "VirtualDesktops", settings: false, desc: "Active virtual desktop (Desk X/Y), dot strip & inline < / > switch buttons.", actions: ["Wheel: Switch desktop", "Click: Desktop manager & Task View"] },
  { id: "PowerMenu", name: "Power Menu", cat: "System & Hardware", pop: "PowerMenu", settings: false, desc: "Quick power button with battery/AC status indicator.", actions: ["Click: Lock / Sleep / Restart / Shutdown / TaskMgr"] },

  // AI Quotas (13)
  { id: "AiLimits", name: "AI Limits (Combined)", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Highest active AI quota, 4-provider mini bars, peak ring, and inline Refresh button.", actions: ["Click: 12-provider quota hub", "Right-click: Highest/5h/7d ring mode", "Settings"] },
  { id: "AiUsageClaude", name: "Claude Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Claude (CL) brand-colored usage ring, dual 5h/7d bars & local token tracking.", actions: ["Click: Focus Claude in AI Hub", "Settings"] },
  { id: "AiUsageChatGpt", name: "ChatGPT Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "ChatGPT (CG) session/weekly quota ring & inline Refresh.", actions: ["Click: Focus ChatGPT in AI Hub", "Settings"] },
  { id: "AiUsageGemini", name: "Gemini CLI Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Gemini CLI (GM) session token & quota ring with dual 5h/7d bars.", actions: ["Click: Focus Gemini in AI Hub", "Settings"] },
  { id: "AiUsageGrok", name: "Grok Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Grok (GK) xAI usage ring & dual 5h/7d progress bars.", actions: ["Click: Focus Grok in AI Hub", "Settings"] },
  { id: "AiUsageGlm", name: "GLM Coding Plan", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Z.ai GLM Coding Plan (GL) token & quota tracker.", actions: ["Click: Focus GLM in AI Hub", "Settings"] },
  { id: "AiUsageCodex", name: "Codex Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "OpenAI Codex CLI (CX) local session & weekly quota monitor.", actions: ["Click: Focus Codex in AI Hub", "Settings"] },
  { id: "AiUsageAntigravity", name: "Antigravity Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Antigravity (AG) model pool & session usage ring.", actions: ["Click: Focus AGY in AI Hub", "Settings"] },
  { id: "AiUsageOpenCode", name: "OpenCode Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "OpenCode (OC) CLI usage ring & dual bar readout.", actions: ["Click: Focus OpenCode in AI Hub", "Settings"] },
  { id: "AiUsageCopilot", name: "GitHub Copilot Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "GitHub Copilot (CP) request allowance & premium usage tracker.", actions: ["Click: Focus Copilot in AI Hub", "Settings"] },
  { id: "AiUsageDeepSeek", name: "DeepSeek Balance", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "DeepSeek (DS) live API balance & usage monitor.", actions: ["Click: Focus DeepSeek in AI Hub", "Settings"] },
  { id: "AiUsageOpenRouter", name: "OpenRouter Credits", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "OpenRouter (OR) live credit balance & quota meter.", actions: ["Click: Focus OpenRouter in AI Hub", "Settings"] },
  { id: "AiUsageCursor", name: "Cursor Quota", cat: "AI Quotas", pop: "AiLimits", settings: true, desc: "Cursor (CR) local session & fast-request quota tracker.", actions: ["Click: Focus Cursor in AI Hub", "Settings"] },

  // Media & Controls (7)
  { id: "Media", name: "Media & Visualizer", cat: "Media & Controls", pop: null, settings: true, desc: "Album art, track/artist, track progress bar, inline Prev/Play/Next buttons & live WASAPI FFT spectrum.", actions: ["Click: Media Flyout", "Wheel: Master volume or switch session", "Settings"] },
  { id: "Audio", name: "Audio, BT & Mic", cat: "Media & Controls", pop: "Audio", settings: true, desc: "Volume ring with Bluetooth headset battery badge, mic mute warning, and inline Mute button.", actions: ["Wheel: Master volume", "Click: Volume, Bluetooth Connect/Disconnect & Mic Flyout", "Settings"] },
  { id: "Microphone", name: "Microphone Mute", cat: "Media & Controls", pop: null, settings: false, desc: "Live/Muted microphone status ring with green/red indicator pill.", actions: ["Click: Toggle Mic Mute + Island OSD", "Right-click: Input settings"] },
  { id: "QuickSettings", name: "Quick Settings", cat: "Media & Controls", pop: "QuickSettings", settings: true, desc: "Combined status card for Volume, Night Light, DND, Wi-Fi & Bluetooth.", actions: ["Click: Wi-Fi/BT connect, Night Light, DND, Cast, Airplane, Sliders", "Settings"] },
  { id: "NightLight", name: "Night Light", cat: "Media & Controls", pop: null, settings: false, desc: "Warm amber moon (On) / sun (Off) pill with Dynamic Island OSD confirmation.", actions: ["Click: Toggle Windows Night Light", "Right-click: Display settings"] },
  { id: "DoNotDisturb", name: "Do Not Disturb", cat: "Media & Controls", pop: null, settings: false, desc: "Muted bell badge syncing with Focus Mode & notification suppression.", actions: ["Click: Toggle DND", "Right-click: Notification settings"] },
  { id: "KeyboardLayout", name: "Keyboard Layout", cat: "Media & Controls", pop: "KeyboardLayout", settings: false, desc: "Keycap badge displaying the foreground window's active IME/keyboard layout (TUR, ENG…).", actions: ["Wheel: Switch layout", "Click: Installed layouts picker"] },

  // Productivity (10)
  { id: "Focus", name: "Focus Timer", cat: "Productivity", pop: "Focus", settings: true, desc: "Pomodoro ring with work/break countdown, session dots, and inline Play/Pause + Skip/Reset.", actions: ["Click: Live Focus popover (15/3–50/10 presets)", "Settings"] },
  { id: "ScreenTime", name: "Screen Time", cat: "Productivity", pop: "ScreenTime", settings: false, desc: "Daily screen total ring, progress bar, and top foreground app percentage.", actions: ["Click: 24h bar chart & Top 6 apps breakdown"] },
  { id: "Todos", name: "To-Dos", cat: "Productivity", pop: "Todos", settings: false, desc: "Done/total completion ring, open task pill, and next pending task preview.", actions: ["Click: Add, check off & delete tasks"] },
  { id: "Notes", name: "Quick Notes", cat: "Productivity", pop: "Notes", settings: false, desc: "Saved quick notes counter with active dot and latest note snippet.", actions: ["Click: Create, copy to clipboard & delete notes"] },
  { id: "Calendar", name: "Calendar (.ics)", cat: "Productivity", pop: "Calendar", settings: true, desc: "Mini calendar leaf with date number, next .ics event & live countdown dot.", actions: ["Click: Upcoming schedule + Refresh", "Settings"] },
  { id: "RecentFiles", name: "Recent Files", cat: "Productivity", pop: "RecentFiles", settings: false, desc: "Quick jump badge to recently opened Windows documents & folders.", actions: ["Click: Recent files list with ext badges (RS, PDF…)"] },
  { id: "ActiveWindow", name: "Active Window", cat: "Productivity", pop: null, settings: false, desc: "2-letter app monogram badge, foreground app name & window title.", actions: ["Click: Maximize / Restore", "Right-click: Snap Left/Right, Always on Top"] },
  { id: "ClipboardQuick", name: "Clipboard Quick", cat: "Productivity", pop: "ClipboardQuick", settings: false, desc: "Live clipboard text preview & character counter pill.", actions: ["Click: Full preview, Win+V History & Clear"] },
  { id: "Screenshot", name: "Screen Snip", cat: "Productivity", pop: null, settings: false, desc: "One-click screen capture button with camera highlight.", actions: ["Click: Start Win+Shift+S capture", "Right-click: Snipping Tool / Folder"] },
  { id: "PowerToys", name: "PowerToys Hub", cat: "Productivity", pop: "PowerToys", settings: false, desc: "Genuine PowerToys icon with Always Awake green status indicator.", actions: ["Click: 2×4 Hub (FancyZones, OCR, Workspaces, Always Awake…)", "Right-click: Quick tools"] },

  // Developer & Finance (5)
  { id: "Crypto", name: "Crypto Watchlist", cat: "Developer & Finance", pop: "Crypto", settings: true, desc: "Binance 24h live ticker price with trend-colored badge & 24h % pill.", actions: ["Click: Multi-pair 24h Low–High & Refresh", "Settings"] },
  { id: "Currency", name: "Currency Converter", cat: "Developer & Finance", pop: "Currency", settings: true, desc: "Frankfurter live FX conversion (e.g. 100 USD→TRY).", actions: ["Click: Bidirectional rate, 1/10/100/1000 chips & Swap ⇄", "Settings"] },
  { id: "GitHubActivity", name: "GitHub Activity", cat: "Developer & Finance", pop: "GitHubActivity", settings: true, desc: "@username summary with today's push badge count.", actions: ["Click: Latest 6 public events (PUSH/PR/ISSUE)", "Settings"] },
  { id: "ColorPicker", name: "Color Picker", cat: "Developer & Finance", pop: "ColorPicker", settings: false, desc: "Live #HEX clipboard swatch circle on the dock.", actions: ["Click: PowerToys Picker or 2s cursor sampler", "Right-click: Color history popover"] },
  { id: "CustomScript", name: "Custom Script", cat: "Developer & Finance", pop: "CustomScript", settings: true, desc: "JSON-driven PowerShell/CLI widget with status dot, progress bar & inline Run button.", actions: ["Click: Command details, Run Now & Copy AI Prompt", "Settings"] },
];

export const POPOVERS = [
  { id: "Audio", title: "Audio, Bluetooth & Mic Flyout", cat: "Media & Controls", featured: true, desc: "Output switcher, paired Bluetooth device names + battery % + Connect/Disconnect, Microphone Mute & volume slider, plus per-app mixer." },
  { id: "AiLimits", title: "AI Usage & Quotas Hub", cat: "AI Quotas", featured: true, desc: "All 12 AI providers in one view with Highest / 5h / 7d ring modes, Active / All filter, focused provider breakdown, and Refresh." },
  { id: "PowerToys", title: "PowerToys Hub + Always Awake", cat: "Productivity", featured: true, desc: "2×4 launcher for FancyZones, Color Picker, Text Extractor (OCR), Screen Ruler, Workspaces, Always on Top, and persistent Always Awake." },
  { id: "QuickSettings", title: "Quick Settings Card", cat: "Media & Controls", featured: true, desc: "Inline Wi-Fi & Bluetooth device lists, Night Light, DND, Cast, Airplane Mode, Brightness & Volume sliders, Mic chip, and Battery status." },
  { id: "SystemStats", title: "System Stats & Sparklines", cat: "System & Hardware", featured: true, desc: "CPU, RAM, GPU %, GPU temperature, and live history sparkline charts with Task Manager shortcut." },
  { id: "SunriseSunset", title: "Sunrise & Sunset Solar Arc", cat: "Time & Weather", featured: true, desc: "Live sun/moon arc, solar noon, civil twilight, golden hour windows & daylight duration." },
  { id: "Weather", title: "5-Day Weather Forecast", cat: "Time & Weather", featured: true, desc: "Feels-like temp, humidity, wind, rain probability, and 5-day temperature range bars." },
  { id: "Clock", title: "Calendar & World Clocks", cat: "Time & Weather", featured: true, desc: "Current month calendar grid, world clocks for configured cities, and seconds toggle." },
  { id: "ScreenTime", title: "Screen Time & 24h Activity", cat: "Productivity", featured: true, desc: "24-hour hourly activity chart, Top 6 foreground apps breakdown, and daily reset." },
  { id: "Focus", title: "Pomodoro Focus Timer", cat: "Productivity", featured: true, desc: "Live ring timer, Play/Pause/Skip/Reset actions, and 15/3–50/10 work/break presets." },
  { id: "Crypto", title: "Crypto Markets (Binance 24h)", cat: "Developer & Finance", featured: true, desc: "Live 24h price, % change, and Low–High range bars across configured crypto pairs." },
  { id: "Currency", title: "Currency Converter (Swap ⇄)", cat: "Developer & Finance", featured: true, desc: "1 / 10 / 100 / 1000 quick amount chips, bidirectional unit rate, and instant Swap button." },
  { id: "BluetoothBattery", title: "Wireless Battery Grid", cat: "System & Hardware", featured: false, desc: "macOS-style ring grid showing headphones, earbuds, mice & XInput controllers." },
  { id: "DayProgress", title: "Day / Week / Month / Year Progress", cat: "Time & Weather", featured: false, desc: "Circular day completion gauge alongside Week, Month & Year progress bars." },
  { id: "Stopwatch", title: "Stopwatch & Laps", cat: "Time & Weather", featured: false, desc: "High-visibility elapsed timer with recorded lap split history." },
  { id: "Countdown", title: "Countdown & Presets", cat: "Time & Weather", featured: false, desc: "Quick 1m–1h duration presets and ±1m / ±5m step adjustments." },
  { id: "TopCpu", title: "Top CPU Processes", cat: "System & Hardware", featured: false, desc: "Top 5 CPU-consuming processes with PID & percentage plus Task Manager button." },
  { id: "TopRam", title: "Top RAM Processes", cat: "System & Hardware", featured: false, desc: "Top 5 memory-consuming processes sorted by working set MB/GB." },
  { id: "Brightness", title: "Multi-Monitor Brightness", cat: "System & Hardware", featured: false, desc: "Independent DDC/CI & internal panel sliders with 25–100% presets & Night Light." },
  { id: "NetSpeed", title: "Live Network Traffic", cat: "System & Hardware", featured: false, desc: "Dual download/upload history charts plus current session RX/TX totals." },
  { id: "Battery", title: "Battery & Power Status", cat: "System & Hardware", featured: false, desc: "Power source, estimated remaining life, charging indicator & Energy Saver link." },
  { id: "Storage", title: "Storage Drives", cat: "System & Hardware", featured: false, desc: "Mounted SSD/HDD volumes with file system, model, free GB & click-to-open." },
  { id: "UsbEject", title: "Removable USB Drives", cat: "System & Hardware", featured: false, desc: "Lists mounted USB drives with one-click Open in Explorer or Safe Eject." },
  { id: "VirtualDesktops", title: "Virtual Desktop Switcher", cat: "System & Hardware", featured: false, desc: "Jump directly between Windows Virtual Desktops, add new or open Task View." },
  { id: "PowerMenu", title: "Power Menu", cat: "System & Hardware", featured: false, desc: "Quick actions for Lock PC, Sleep, Restart, Shutdown, and Task Manager." },
  { id: "KeyboardLayout", title: "Keyboard Layouts", cat: "Media & Controls", featured: false, desc: "Switches active IME/keyboard layout for the foreground application." },
  { id: "Todos", title: "To-Dos Checklist", cat: "Productivity", featured: false, desc: "Type directly inside the popover to add tasks, toggle done state, or remove items." },
  { id: "Notes", title: "Quick Notes", cat: "Productivity", featured: false, desc: "Capture scratchpad notes, click to copy to clipboard, or delete old notes." },
  { id: "Calendar", title: "Upcoming .ics Schedule", cat: "Productivity", featured: false, desc: "Shows parsed .ics calendar feeds with local times, urgency bars & Refresh." },
  { id: "RecentFiles", title: "Recent Files", cat: "Productivity", featured: false, desc: "Recent Windows documents with file extension chips and one-click launch." },
  { id: "ClipboardQuick", title: "Clipboard Preview & History", cat: "Productivity", featured: false, desc: "Inspect current clipboard text, open Win+V history, clear, or refresh." },
  { id: "GitHubActivity", title: "GitHub User Activity", cat: "Developer & Finance", featured: false, desc: "Recent public Push, PR & Issue events for the configured GitHub handle." },
  { id: "ColorPicker", title: "Picked Color History", cat: "Developer & Finance", featured: false, desc: "Recent sampled swatches with click-to-copy #HEX or RGB values." },
  { id: "CustomScript", title: "Custom Script Inspector", cat: "Developer & Finance", featured: false, desc: "Displays full command, last output/error, progress bar, Run Now & Copy AI Prompt." },
];

export const MARKETPLACE = [
  {
    slug: "docker-count",
    id: "custom:docker-count",
    title: "Docker Containers",
    badge: "Official · examples/widgets",
    mode: "Poll · 15s",
    desc: "Counts running Docker containers and lists container names + status inside the click popover.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\docker-count.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\ntry {\n    $containers = & docker ps -q 2>$null\n    $n = @($containers | Where-Object { $_ }).Count\n    $names = (& docker ps --format '{{.Names}} ({{.Status}})' 2>$null) -join "\`n"\n    @{ primary = "Docker: $n"; secondary = if ($n -eq 1) { '1 running' } else { "$n running" }; state = if ($n -gt 0) { 'ok' } else { 'warn' }; tooltip = if ($names) { $names } else { 'No active containers' } } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'Docker: off'; secondary = 'Daemon idle'; state = 'warn' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "github-prs",
    id: "custom:github-prs",
    title: "GitHub Review PRs",
    badge: "Official · examples/widgets",
    mode: "Poll · 60s",
    desc: "Queries open pull requests requesting your review via gh CLI and highlights pending queues in amber.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\github-prs.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\ntry {\n    $prs = & gh search prs --review-requested=@me --state=open --json title,repository 2>$null | ConvertFrom-Json\n    $n = @($prs).Count\n    $state = if ($n -gt 0) { 'warn' } else { 'ok' }\n    $top = if ($n -gt 0) { ($prs | Select-Object -First 3 | ForEach-Object { "$($_.repository.name): $($_.title)" }) -join "\`n" } else { 'No pending reviews' }\n    @{ primary = "PRs: $n"; secondary = "Review queue"; state = $state; tooltip = $top } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'PRs: ?'; secondary = 'gh CLI n/a'; state = 'warn' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "gmail-unread",
    id: "custom:gmail-unread",
    title: "Gmail Unread",
    badge: "Official · examples/widgets",
    mode: "Poll · 60s",
    desc: "Reads unread INBOX count using a readonly OAuth token stored in $env:GMAIL_ACCESS_TOKEN.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\gmail-unread.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\n$tok = $env:GMAIL_ACCESS_TOKEN\nif (-not $tok) {\n    @{ primary = 'Mail'; secondary = 'Set GMAIL_ACCESS_TOKEN'; state = 'warn'; tooltip = 'Set a Gmail readonly token in GMAIL_ACCESS_TOKEN' } | ConvertTo-Json -Compress\n    exit 0\n}\ntry {\n    $hdr = @{ Authorization = "Bearer $tok" }\n    $res = Invoke-RestMethod -Uri 'https://gmail.googleapis.com/gmail/v1/users/me/labels/INBOX' -Headers $hdr -TimeoutSec 5\n    $n = [int]$res.messagesUnread\n    @{ primary = "Mail: $n"; secondary = 'Inbox unread'; state = if ($n -gt 0) { 'warn' } else { 'ok' }; tooltip = "Unread messages in INBOX: $n" } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'Mail Err'; secondary = 'Token expired'; state = 'danger' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "leetcode-daily",
    id: "custom:leetcode-daily",
    title: "LeetCode Daily",
    badge: "Official · examples/widgets",
    mode: "Poll · 1800s",
    desc: "Fetches today's LeetCode Daily Coding Challenge difficulty and title via public GraphQL.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\leetcode-daily.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\ntry {\n    $body = '{"query":"query{activeDailyCodingChallengeQuestion{date question{title difficulty}}}"}'\n    $res = Invoke-RestMethod -Uri 'https://leetcode.com/graphql' -Method Post -ContentType 'application/json' -Body $body -TimeoutSec 5\n    $q = $res.data.activeDailyCodingChallengeQuestion\n    @{ primary = "LC Daily"; secondary = "$($q.question.difficulty): $($q.question.title)"; state = 'ok'; tooltip = "$($q.date) - $($q.question.title)" } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'LC Daily'; secondary = 'Offline'; state = 'warn' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "stripe-mrr",
    id: "custom:stripe-mrr",
    title: "Stripe Balance",
    badge: "Official · examples/widgets",
    mode: "Poll · 300s",
    desc: "Displays available Stripe balance directly on the dock using a restricted read-only STRIPE_API_KEY.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\stripe-mrr.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\n$key = $env:STRIPE_API_KEY\nif (-not $key) {\n    @{ primary = 'Stripe'; secondary = 'Set STRIPE_API_KEY'; state = 'warn' } | ConvertTo-Json -Compress\n    exit 0\n}\ntry {\n    $bal = Invoke-RestMethod -Uri 'https://api.stripe.com/v1/balance' -Headers @{ Authorization = "Bearer $key" } -TimeoutSec 5\n    $avail = $bal.available[0]\n    $amt = [math]::Round(($avail.amount / 100.0), 0)\n    $cur = $avail.currency.ToUpperInvariant()\n    @{ primary = "$cur $amt"; secondary = 'Stripe Balance'; state = 'ok'; tooltip = "Available: $amt $cur" } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'Stripe Err'; secondary = 'API error'; state = 'danger' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "vpn-ping",
    id: "custom:vpn-ping",
    title: "VPN & Host Ping",
    badge: "Official · examples/widgets",
    mode: "Poll · 10s",
    desc: "Monitors ICMP latency to 1.1.1.1 or your internal WireGuard gateway with a live progress bar.",
    command: 'powershell -NoProfile -File "%USERPROFILE%\\.bbtaskbar\\vpn-ping.ps1"',
    script: `$ErrorActionPreference = 'SilentlyContinue'\n$target = if ($args.Count -gt 0) { $args[0] } else { '1.1.1.1' }\ntry {\n    $p = Test-Connection -ComputerName $target -Count 1 -ErrorAction Stop\n    $ms = [int]$p.ResponseTime\n    $state = if ($ms -lt 45) { 'ok' } elseif ($ms -lt 110) { 'warn' } else { 'danger' }\n    @{ primary = "Ping \${ms}ms"; secondary = $target; progress = [math]::Min(1.0, $ms / 200.0); state = $state; tooltip = "ICMP RTT to $target: \${ms} ms" } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'Ping: Down'; secondary = $target; state = 'danger'; tooltip = "Unreachable: $target" } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "ollama-models",
    id: "custom:ollama-models",
    title: "Ollama Local LLMs",
    badge: "Recipe · Local AI",
    mode: "Poll · 10s",
    desc: "Checks running models and VRAM allocation from Ollama's local REST API on port 11434.",
    command: "powershell -NoProfile -Command \"try { $r = Invoke-RestMethod 'http://127.0.0.1:11434/api/ps' -TimeoutSec 2; $m = @($r.models); $v = [math]::Round(($m | Measure-Object size_vram -Sum).Sum / 1GB, 1); @{ primary = 'Ollama: ' + $m.Count; secondary = if ($m.Count) { ($m[0].name -split ':')[0] + ' · ' + $v + 'G' } else { 'Idle' }; progress = [math]::Min(1.0, $v / 12.0); state = 'ok' } | ConvertTo-Json -Compress } catch { @{ primary = 'Ollama: off'; secondary = 'Port 11434 closed'; state = 'warn' } | ConvertTo-Json -Compress }\"",
    script: `try {\n    $r = Invoke-RestMethod 'http://127.0.0.1:11434/api/ps' -TimeoutSec 2\n    $m = @($r.models)\n    $v = [math]::Round(($m | Measure-Object size_vram -Sum).Sum / 1GB, 1)\n    @{ primary = "Ollama: $($m.Count)"; secondary = if ($m.Count) { "$($m[0].name -split ':' | Select -First 1) · \${v}G" } else { 'Idle' }; progress = [math]::Min(1.0, $v / 12.0); state = 'ok' } | ConvertTo-Json -Compress\n} catch {\n    @{ primary = 'Ollama: off'; secondary = 'Port 11434 closed'; state = 'warn' } | ConvertTo-Json -Compress\n}`,
  },
  {
    slug: "winget-updates",
    id: "custom:winget-updates",
    title: "WinGet Updates",
    badge: "Recipe · Package Manager",
    mode: "Poll · 3600s",
    desc: "Checks pending Windows package upgrades via WinGet and surfaces count on the dock.",
    command: "powershell -NoProfile -Command \"$out = (& winget upgrade 2>$null | Select-String '\\s[0-9]+\\.[0-9]+'); $n = @($out).Count; @{ primary = 'WinGet: ' + $n; secondary = if ($n) { 'updates ready' } else { 'Up to date' }; state = if ($n) { 'warn' } else { 'ok' }; progress = [math]::Min(1.0, $n / 10.0) } | ConvertTo-Json -Compress\"",
    script: `$out = (& winget upgrade 2>$null | Select-String '\\s[0-9]+\\.[0-9]+')\n$n = @($out).Count\n@{ primary = "WinGet: $n"; secondary = if ($n) { 'updates ready' } else { 'Up to date' }; state = if ($n) { 'warn' } else { 'ok' }; progress = [math]::Min(1.0, $n / 10.0); tooltip = ($out -join "\`n") } | ConvertTo-Json -Compress`,
  },
  {
    slug: "dev-ports",
    id: "custom:dev-ports",
    title: "Local Dev Ports",
    badge: "Recipe · Developer",
    mode: "Poll · 10s",
    desc: "Watches common dev server ports (3000, 5173, 8000, 8080, 5432, 6379) listening on localhost.",
    command: "powershell -NoProfile -Command \"$watch = 3000,5173,8000,8080,5432,6379; $open = @(Get-NetTCPConnection -State Listen -EA SilentlyContinue | Where-Object { $watch -contains $_.LocalPort } | Select-Object -ExpandProperty LocalPort -Unique | Sort-Object); @{ primary = 'Ports: ' + $open.Count; secondary = if ($open) { ($open | ForEach-Object { ':' + $_ }) -join ' ' } else { 'None listening' }; state = 'ok' } | ConvertTo-Json -Compress\"",
    script: `$watch = 3000,5173,8000,8080,5432,6379\n$open = @(Get-NetTCPConnection -State Listen -EA SilentlyContinue | Where-Object { $watch -contains $_.LocalPort } | Select-Object -ExpandProperty LocalPort -Unique | Sort-Object)\n@{ primary = "Ports: $($open.Count)"; secondary = if ($open) { ($open | ForEach-Object { ":$_" }) -join ' ' } else { 'None listening' }; state = 'ok' } | ConvertTo-Json -Compress`,
  },
  {
    slug: "disk-smart",
    id: "custom:disk-smart",
    title: "NVMe SMART Health",
    badge: "Recipe · Hardware",
    mode: "Poll · 120s",
    desc: "Reads NVMe controller temperature and remaining wear health via Windows Storage Reliability Counters.",
    command: "powershell -NoProfile -Command \"$d = Get-PhysicalDisk | Select-Object -First 1; $c = $d | Get-StorageReliabilityCounter -EA SilentlyContinue; $h = if ($c.Wear -ne $null) { 100 - [int]$c.Wear } else { 100 }; $t = [int]$c.Temperature; @{ primary = 'NVMe ' + $t + '°C'; secondary = $h + '% Health'; progress = $h / 100.0; state = if ($t -gt 70) { 'danger' } elseif ($t -gt 58) { 'warn' } else { 'ok' } } | ConvertTo-Json -Compress\"",
    script: `$d = Get-PhysicalDisk | Select-Object -First 1\n$c = $d | Get-StorageReliabilityCounter -EA SilentlyContinue\n$h = if ($c.Wear -ne $null) { 100 - [int]$c.Wear } else { 100 }\n$t = [int]$c.Temperature\n@{ primary = "NVMe \${t}°C"; secondary = "$h% Health"; progress = $h / 100.0; state = if ($t -gt 70) { 'danger' } elseif ($t -gt 58) { 'warn' } else { 'ok' } } | ConvertTo-Json -Compress`,
  },
];

let state = {
  cat: "all",
  query: "",
  theme: "dark",
  popFilter: "featured",
  popTheme: "dark",
  modalIdx: -1,
  modalTheme: "dark",
};

const norm = (s) => s.toLowerCase().trim();

function filteredWidgets() {
  const q = norm(state.query);
  return WIDGETS.filter((w) => {
    if (state.cat !== "all" && w.cat !== state.cat) return false;
    if (!q) return true;
    return [w.id, w.name, w.cat, w.desc, ...w.actions].join(" ").toLowerCase().includes(q);
  });
}

function renderWidgets() {
  const list = filteredWidgets();
  const grid = $("#wg-grid");
  const count = $("#wg-count");
  const empty = $("#wg-empty");
  count.textContent = `${list.length} widget${list.length === 1 ? "" : "s"}`;
  empty.hidden = list.length > 0;
  grid.innerHTML = list
    .map((w) => {
      const idx = WIDGETS.indexOf(w);
      const tileSrc = `assets/widgets/tiles/${w.id}-${state.theme}.png?v=${ASSET_VER}`;
      const chips = [
        ...w.actions.slice(0, 2).map((a) => `<span class="wg-chip">${esc(a.split(":")[0])}</span>`),
        w.settings ? `<span class="wg-chip">Settings</span>` : "",
      ].join("");
      return `
        <article class="wg-card" data-idx="${idx}">
          <div class="wg-stage" data-theme="${state.theme}" data-open="${idx}" role="button" tabindex="0" aria-label="Inspect ${esc(w.name)}">
            <span class="wg-stage-badge mono">Med + Small · 2× D2D</span>
            <img src="${tileSrc}" alt="${esc(w.name)} Direct2D Medium and Small capture" loading="lazy">
          </div>
          <div class="wg-card-body">
            <div class="wg-card-top">
              <h3>${esc(w.name)}</h3>
              <span class="wg-cat-tag mono">${esc(w.cat)}</span>
            </div>
            <div class="wg-id-line">
              <code>${esc(w.id)}</code>
              ${chips}
            </div>
            <p class="wg-card-desc">${esc(w.desc)}</p>
            <div class="wg-card-actions">
              <span class="mono muted" style="font-size:0.72rem">${w.pop ? "Has popover screen" : "Direct dock action"}</span>
              <button class="wg-pop-btn" type="button" data-open="${idx}">
                ${w.pop ? "Inspect Popover →" : "Inspect Card →"}
              </button>
            </div>
          </div>
        </article>`;
    })
    .join("");
}

function renderPopovers() {
  const list = state.popFilter === "featured" ? POPOVERS.filter((p) => p.featured) : POPOVERS;
  $("#pop-grid").innerHTML = list
    .map((p) => {
      const wIdx = WIDGETS.findIndex((w) => w.id === p.id);
      const src = `assets/widgets/popovers/${p.id}-${state.popTheme}.png?v=${ASSET_VER}`;
      return `
        <article class="pop-card" data-open-pop="${esc(p.id)}" data-widx="${wIdx}">
          <div class="pop-shot" data-theme="${state.popTheme}">
            <img src="${src}" alt="${esc(p.title)} Direct2D popover capture" loading="lazy">
          </div>
          <div class="pop-cap">
            <div class="pop-cap-top">
              <h3>${esc(p.title)}</h3>
              <code>${esc(p.id)}</code>
            </div>
            <p>${esc(p.desc)}</p>
          </div>
        </article>`;
    })
    .join("");
}

function copyText(btn, text) {
  const prev = btn.textContent;
  navigator.clipboard?.writeText(text).then(() => {
    btn.textContent = "Copied!";
    setTimeout(() => (btn.textContent = prev), 1400);
  });
}

function renderMarketplace() {
  $("#mkt-grid").innerHTML = MARKETPLACE.map((m, i) => {
    const jsonCfg = JSON.stringify(
      {
        id: m.id,
        title: m.title,
        command: m.command,
        shell: "PowerShell",
        mode: "Poll",
        interval_secs: 30,
        max_width: 190,
      },
      null,
      2
    );
    return `
      <article class="mkt-card" data-mkt="${i}">
        <div class="mkt-preview" data-theme="${state.theme}">
          <span class="mkt-badge">${esc(m.badge)}</span>
          <img src="assets/widgets/marketplace/${m.slug}-${state.theme}.png?v=${ASSET_VER}" alt="${esc(m.title)} Direct2D widget preview" loading="lazy">
        </div>
        <div class="mkt-body">
          <div class="mkt-head">
            <h3>${esc(m.title)}</h3>
            <span class="mkt-meta mono">${esc(m.mode)}</span>
          </div>
          <p class="mkt-desc">${esc(m.desc)}</p>
          <div class="mkt-cmd">
            <code id="mkt-cmd-${i}">${esc(m.command)}</code>
            <button class="copy mono" type="button" data-copy-cmd="${i}">Copy</button>
          </div>
          <div class="mkt-btns">
            <button class="mkt-btn" type="button" data-copy-json="${i}">Copy settings JSON</button>
            <button class="mkt-btn" type="button" data-toggle-src="${i}">View PowerShell Script</button>
          </div>
          <pre class="mkt-code" id="mkt-src-${i}" hidden>${esc(m.script)}</pre>
        </div>
      </article>`;
  }).join("");
}

function openModal(idx) {
  if (idx < 0 || idx >= WIDGETS.length) return;
  state.modalIdx = idx;
  state.modalTheme = state.theme;
  syncModal();
  $("#wg-modal").hidden = false;
  document.documentElement.style.overflow = "hidden";
}

function closeModal() {
  $("#wg-modal").hidden = true;
  state.modalIdx = -1;
  document.documentElement.style.overflow = "";
}

function syncModal() {
  const w = WIDGETS[state.modalIdx];
  if (!w) return;
  const th = state.modalTheme;
  $$("#modal-theme-switch button").forEach((b) =>
    b.setAttribute("aria-checked", String(b.dataset.theme === th))
  );
  $("#modal-cat").textContent = w.cat;
  $("#modal-title").textContent = w.name;
  $("#modal-id").textContent = w.id;
  $("#modal-desc").textContent = w.desc;
  $("#modal-tile-img").src = `assets/widgets/tiles/${w.id}-${th}.png?v=${ASSET_VER}`;
  $("#modal-tile-img").alt = `${w.name} Direct2D dock tile`;

  const stage = $("#modal-stage");
  stage.dataset.theme = th;
  const popWrap = $("#modal-pop-wrap");
  if (w.pop) {
    popWrap.hidden = false;
    stage.classList.add("has-both");
    $("#modal-pop-img").src = `assets/widgets/popovers/${w.pop}-${th}.png?v=${ASSET_VER}`;
    $("#modal-pop-img").alt = `${w.name} Direct2D popover`;
  } else {
    popWrap.hidden = true;
    stage.classList.remove("has-both");
  }

  $("#modal-meta").innerHTML = [
    ...w.actions.map((a) => `<span class="wg-chip">${esc(a)}</span>`),
    w.settings ? `<span class="wg-chip">Configurable in Settings</span>` : "",
  ].join("");
}

function wire() {
  const nav = $("#nav");
  const onNav = () => nav.classList.toggle("scrolled", window.scrollY > 8);
  window.addEventListener("scroll", onNav, { passive: true });
  onNav();

  $("#wg-search").addEventListener("input", (e) => {
    state.query = e.target.value;
    renderWidgets();
  });

  $("#wg-cats").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-cat]");
    if (!btn) return;
    state.cat = btn.dataset.cat;
    $$("#wg-cats button").forEach((b) => b.setAttribute("aria-selected", String(b === btn)));
    renderWidgets();
  });

  $("#theme-switch").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-theme]");
    if (!btn) return;
    state.theme = btn.dataset.theme;
    $$("#theme-switch button").forEach((b) =>
      b.setAttribute("aria-checked", String(b === btn))
    );
    renderWidgets();
    renderMarketplace();
  });

  $("#pop-tabs").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-pop]");
    if (!btn) return;
    state.popFilter = btn.dataset.pop;
    $$("#pop-tabs button").forEach((b) => b.setAttribute("aria-selected", String(b === btn)));
    renderPopovers();
  });

  $("#pop-theme-switch").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-theme]");
    if (!btn) return;
    state.popTheme = btn.dataset.theme;
    $$("#pop-theme-switch button").forEach((b) =>
      b.setAttribute("aria-checked", String(b === btn))
    );
    renderPopovers();
  });

  $("#wg-grid").addEventListener("click", (e) => {
    const trg = e.target.closest("[data-open]");
    if (trg) openModal(Number(trg.dataset.open));
  });
  $("#wg-grid").addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") {
      const trg = e.target.closest("[data-open]");
      if (trg) {
        e.preventDefault();
        openModal(Number(trg.dataset.open));
      }
    }
  });

  $("#pop-grid").addEventListener("click", (e) => {
    const card = e.target.closest("[data-open-pop]");
    if (!card) return;
    const wIdx = Number(card.dataset.widx);
    if (wIdx >= 0) {
      state.modalIdx = wIdx;
      state.modalTheme = state.popTheme;
      syncModal();
      $("#wg-modal").hidden = false;
      document.documentElement.style.overflow = "hidden";
    }
  });

  $("#mkt-grid").addEventListener("click", (e) => {
    const cBtn = e.target.closest("[data-copy-cmd]");
    if (cBtn) return copyText(cBtn, MARKETPLACE[Number(cBtn.dataset.copyCmd)].command);
    const jBtn = e.target.closest("[data-copy-json]");
    if (jBtn) {
      const m = MARKETPLACE[Number(jBtn.dataset.copyJson)];
      const jsonCfg = JSON.stringify(
        { id: m.id, title: m.title, command: m.command, shell: "PowerShell", mode: "Poll", interval_secs: 30, max_width: 190 },
        null,
        2
      );
      return copyText(jBtn, jsonCfg);
    }
    const sBtn = e.target.closest("[data-toggle-src]");
    if (sBtn) {
      const pre = $(`#mkt-src-${sBtn.dataset.toggleSrc}`);
      pre.hidden = !pre.hidden;
      sBtn.textContent = pre.hidden ? "View PowerShell Script" : "Hide PowerShell Script";
    }
  });

  $("#copy-ai-prompt").addEventListener("click", (e) => {
    copyText(e.currentTarget, AI_WIDGET_PROMPT);
  });

  $("#wg-modal").addEventListener("click", (e) => {
    if (e.target.closest("[data-close]")) closeModal();
  });
  $("#modal-theme-switch").addEventListener("click", (e) => {
    const btn = e.target.closest("button[data-theme]");
    if (!btn) return;
    state.modalTheme = btn.dataset.theme;
    syncModal();
  });
  $("#modal-prev").addEventListener("click", () => {
    if (state.modalIdx < 0) return;
    state.modalIdx = (state.modalIdx + WIDGETS.length - 1) % WIDGETS.length;
    syncModal();
  });
  $("#modal-next").addEventListener("click", () => {
    if (state.modalIdx < 0) return;
    state.modalIdx = (state.modalIdx + 1) % WIDGETS.length;
    syncModal();
  });
  document.addEventListener("keydown", (e) => {
    if ($("#wg-modal").hidden) return;
    if (e.key === "Escape") closeModal();
    if (e.key === "ArrowLeft") $("#modal-prev").click();
    if (e.key === "ArrowRight") $("#modal-next").click();
  });
}

renderWidgets();
renderPopovers();
renderMarketplace();
wire();
