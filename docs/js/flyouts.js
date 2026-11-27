// BBTaskbar website — the dock's flyouts, rebuilt from captures of the running app
// (Settings → widget popovers, volume mixer, quick settings, tray popup, context menus).
// Sizes are the app's DIPs: captured at 140 % and divided by 1.4.

import { glyph } from "./dock.js?v=13";

const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
const clamp = (v, a, b) => Math.min(Math.max(v, a), b);

const WEEK = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const FORECAST = [
  { lo: -2, hi: 10 },
  { lo: 2, hi: 11 },
  { lo: 3, hi: 13 },
  { lo: 3, hi: 8, rain: 10 },
  { lo: 1, hi: 3, rain: 36 },
];
const WORLD = [
  ["Istanbul", "Europe/Istanbul"],
  ["London", "Europe/London"],
  ["New York", "America/New_York"],
  ["Tokyo", "Asia/Tokyo"],
];
const TRAY = [
  ["antigravity", "Antigravity"],
  ["genericapp", "BetterBetterTaskBar (BBTaskbar)"],
  ["claude", "Claude"],
  ["colorpicker", "Color Picker"],
  ["everything", "Everything"],
  ["fancyzones", "FancyZones_ZonesOverlay"],
  ["gemini", "Gemini"],
  ["gdrive", "GoogleDriveFS"],
  ["genericapp", "Photo Viewer"],
  ["awake", "PowerToys Awake"],
];
const HINTS = {
  start: "Opens the Windows Start menu (or the BBTaskbar launcher).",
  search: "Opens Windows Search.",
  taskview: "Opens Task View.",
  bell: "Opens the Windows notification center.",
  bin: "Opens the Recycle Bin — right-click to empty it.",
  peek: "Shows the desktop. Hover it for Aero Peek.",
  downloads: "Fans out your Downloads folder as a stack.",
};

export class Flyouts {
  constructor(host, dock, { getScale, onClose } = {}) {
    this.host = host;
    this.dock = dock;
    this.getScale = getScale || (() => 1);
    this.onClose = onClose || (() => {});
    this.el = null;
    this.kind = null;
    this.state = { wifi: true, bt: true, night: false, dnd: false, air: false, bright: 43, apps: { Spotify: 100, Steam: 81 } };
    this.timer = 0;
    document.addEventListener("pointerdown", (e) => {
      if (!this.el) return;
      if (this.el.contains(e.target)) return;
      if (this.anchor && this.anchor.contains(e.target)) return;
      this.close();
    }, true);
    document.addEventListener("keydown", (e) => { if (e.key === "Escape") this.close(); });
    setInterval(() => { if (this.kind === "clock") this.#tickClock(); }, 1000);
  }

  get theme() { return this.dock.theme; }

  toggle(kind, anchor, opts = {}) {
    if (this.kind === kind && this.anchorKey === (opts.key || kind)) { this.close(); return; }
    this.open(kind, anchor, opts);
  }

  open(kind, anchor, opts = {}) {
    this.close(true);
    const el = document.createElement("div");
    el.className = `fly fly-${kind}${kind === "menu" ? " fly-menu" : ""}`;
    el.dataset.theme = this.theme;
    el.setAttribute("role", kind === "menu" ? "menu" : "dialog");
    el.innerHTML = this.#build(kind, opts);
    this.host.appendChild(el);
    this.el = el;
    this.kind = kind;
    this.anchor = anchor;
    this.anchorKey = opts.key || kind;
    this.#wire(kind, el, opts);
    this.#place(anchor, opts);
    requestAnimationFrame(() => el.classList.add("in"));
    clearTimeout(this.timer);
    if (kind === "hint") this.timer = setTimeout(() => this.close(), 2200);
  }

  close(immediate = false) {
    const el = this.el;
    if (!el) return;
    this.el = null;
    this.kind = null;
    this.anchor = null;
    if (immediate) el.remove();
    else { el.classList.remove("in"); el.classList.add("out"); setTimeout(() => el.remove(), 130); }
    this.onClose();
  }

  refreshTheme() {
    if (!this.el) return;
    this.el.dataset.theme = this.theme;
    const kind = this.kind, anchor = this.anchor, key = this.anchorKey;
    this.open(kind, anchor, { ...this.lastOpts, key });
  }

  #place(anchor, opts) {
    const host = this.host.getBoundingClientRect();
    const a = anchor.getBoundingClientRect();
    const dockRect = this.dock.root.getBoundingClientRect();
    const el = this.el;
    // Never wider than the stage (phones): shrink the flyout to fit.
    const k = Math.min(this.getScale(), (host.width - 16) / Math.max(el.offsetWidth, 1));
    el.style.transform = `scale(${k})`;
    const w = el.offsetWidth * k, h = el.offsetHeight * k;
    let x = opts.at ? opts.at.x - host.left : a.left + a.width / 2 - host.left - w / 2;
    if (opts.at) x = clamp(x, 8, host.width - w - 8);
    x = clamp(x, 8, host.width - w - 8);
    let y = (opts.at ? Math.min(opts.at.y, dockRect.top) : dockRect.top) - host.top - h - (opts.at ? 4 : 12 * k);
    y = Math.max(8, y);
    el.style.left = `${x}px`;
    el.style.top = `${y}px`;
    el.style.transformOrigin = "0 0";
    this.lastOpts = opts;
  }

  /* ------------------------------------------------------------------ builders */

  #c() {
    const dark = this.theme === "dark";
    return { text: dark ? "#F3F6FC" : "#121826", text2: dark ? "#A8B2C5" : "#526077", accent: "#60A5FA", onAccent: "#ffffff" };
  }

  #slider(id, value, label = "") {
    return `<div class="fl-slider" data-slider="${id}" role="slider" tabindex="0" aria-label="${esc(label || id)}" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(value)}" style="--v:${value}%"><i class="trk"></i><i class="fil"></i><i class="knb"></i></div>`;
  }

  #build(kind, opts) {
    const c = this.#c();
    switch (kind) {
      case "weather": {
        const today = new Date().getDay();
        const min = Math.min(...FORECAST.map((f) => f.lo)), max = Math.max(...FORECAST.map((f) => f.hi));
        const rows = FORECAST.map((f, i) => {
          const a = ((f.lo - min) / (max - min)) * 100, b = ((f.hi - min) / (max - min)) * 100;
          const rain = f.rain ? `<span class="rain">${glyph("drop", c.accent, 11)}${f.rain}%</span>` : `<span class="rain"></span>`;
          return `<div class="w-row"><b>${WEEK[(today + i) % 7]}</b>${rain}<span class="lo">${f.lo}°</span><span class="bar"><i style="left:${a}%;width:${b - a}%"></i></span><b class="hi">${f.hi}°</b></div>`;
        }).join("");
        return `<div class="fl-pad"><p class="fl-title">Istanbul</p>
          <div class="w-now"><span class="w-sun">${glyph("sun", c.accent, 36)}</span><span class="w-temp">6°</span><span class="w-desc"><b>Partly Cloudy</b><small>Feels 4°</small></span></div>
          <p class="fl-meta">Humidity 60% <i>·</i> Wind 2 km/h <i>·</i> Rain 0%</p>
          <div class="w-rows">${rows}</div></div>
          <div class="fl-foot"><button class="fl-btn" data-hint="Opens the city picker in Settings.">Change location…</button></div>`;
      }
      case "bt":
        return `<div class="fl-pad"><p class="fl-title">Wireless Devices</p>
          <div class="bt-dev"><span class="bt-ring">${glyph("headphones", c.text, 22)}</span><b>100%</b><small>soundcore&nbsp; Q30</small></div></div>
          <div class="fl-foot"><button class="fl-btn" data-hint="Opens Bluetooth &amp; devices in Windows Settings.">Bluetooth &amp; devices</button></div>`;
      case "audio": {
        const v = this.dock.muted ? 0 : this.dock.volume;
        const apps = Object.entries(this.state.apps).map(([name, val]) => `
          <div class="mx-app"><img src="assets/icons/${name.toLowerCase()}.png" alt="" width="24" height="24"><div class="mx-col"><div class="mx-line"><span>${name}</span><small data-out="${name}">${val}</small></div>${this.#slider("app:" + name, val, name + " volume")}</div></div>`).join("");
        return `<div class="mx-head"><span class="mx-g">${glyph(this.dock.muted ? "muted" : "speaker", c.text, 16)}</span><div><small>Output</small><b>Speakers (Realtek High Definition Audio)</b></div><span class="mx-chev">${glyph("chevronDown", c.text, 14)}</span></div>
          <div class="mx-apps">${apps}</div>
          <div class="mx-master"><button class="mx-mute" aria-label="Mute">${glyph(this.dock.muted ? "muted" : "speaker", c.text, 16)}</button>${this.#slider("master", v, "Master volume")}<b data-out="master">${Math.round(v)}</b><button class="mx-dd" aria-label="Output devices">${glyph("chevronDown", c.text, 14)}</button></div>
          <div class="mx-links"><a data-hint="Opens Windows sound settings.">Sound settings</a><a data-hint="Opens the Windows volume mixer.">App volume mixer</a></div>`;
      }
      case "powertoys": {
        const tiles = [
          ["taskview", "FancyZones", "Win+Shift+`"],
          ["pipette", "Color Picker", "Win+Shift+C"],
          ["document", "Text Extractor", "Win+Shift+T"],
          ["desktop", "Screen Ruler", "Win+Shift+M"],
          ["target", "Workspaces", "Launch / Edit"],
          ["diamond", "PowerToys Settings", "Dashboard"],
        ].map(([g, t, s]) => `<button class="pt-tile" data-hint="Launches ${esc(t)} through PowerToys."><span>${glyph(g, c.accent, 16)}</span><b>${esc(t)}</b><small>${esc(s)}</small></button>`).join("");
        return `<div class="fl-pad"><div class="fl-titlerow"><p class="fl-title">PowerToys Hub</p><span class="pt-ok">Connected</span></div><div class="pt-grid">${tiles}</div></div>
          <div class="fl-foot"><button class="fl-btn" data-hint="Opens PowerToys Settings.">PowerToys Settings</button></div>`;
      }
      case "clock": {
        const now = new Date();
        const y = now.getFullYear(), m = now.getMonth(), d = now.getDate();
        const first = (new Date(y, m, 1).getDay() + 6) % 7;
        const days = new Date(y, m + 1, 0).getDate();
        let cells = "";
        for (let i = 0; i < first; i++) cells += `<span></span>`;
        for (let i = 1; i <= days; i++) cells += `<span class="${i === d ? "today" : ""}">${i}</span>`;
        const world = WORLD.map(([n, tz]) => `<div class="wc"><span>${n}</span><b data-tz="${tz}"></b></div>`).join("");
        return `<div class="fl-pad cl-top"><small class="cl-day"></small><b class="cl-time"></b><small class="cl-date"></small>
          <div class="cal"><div class="cal-h"><span>Mo</span><span>Tu</span><span>We</span><span>Th</span><span>Fr</span><span>Sa</span><span>Su</span></div><div class="cal-g">${cells}</div></div>
          <div class="wcs">${world}</div></div>
          <div class="fl-foot"><button class="fl-btn" data-act="seconds">${this.dock.seconds ? "Hide seconds" : "Show seconds"}</button><button class="fl-btn" data-hint="Opens Date &amp; time in Windows Settings.">Date &amp; time settings</button></div>`;
      }
      case "qs": {
        const s = this.state;
        const tile = (id, g, title, sub, on, chev) => `<button class="qs-tile${on ? " on" : ""}" data-qs="${id}" aria-pressed="${on}"><span>${glyph(g, on ? c.onAccent : c.text, 16)}</span><b>${title}</b><small>${sub}</small>${chev ? `<i>${glyph("chevronRight", on ? c.onAccent : c.text, 14)}</i>` : ""}</button>`;
        const v = this.dock.muted ? 0 : this.dock.volume;
        return `<div class="fl-pad"><div class="fl-titlerow"><p class="fl-title qs-t">Quick Settings</p><span class="qs-bat">100%</span></div>
          <div class="qs-grid">
            ${tile("wifi", "wifi", "Wi-Fi", s.wifi ? "Home Wi-Fi" : "Off", s.wifi, true)}
            ${tile("bt", "bluetooth", "Bluetooth", s.bt ? "soundcore&nbsp; Q30 · 100%" : "Off", s.bt, true)}
            ${tile("night", "moon", "Night Light", s.night ? "On" : "Off", s.night)}
            ${tile("cast", "cast", "Cast", "Display", false)}
            ${tile("dnd", "bell", "Do Not Disturb", s.dnd ? "On" : "Off", s.dnd)}
            ${tile("air", "airplane", "Airplane Mode", s.air ? "On" : "Settings", s.air)}
          </div>
          <div class="qs-row"><span>${glyph("sun", c.text, 16)}</span>${this.#slider("bright", s.bright, "Brightness")}<b data-out="bright">${Math.round(s.bright)}%</b></div>
          <div class="qs-row"><span data-out="qsvolg">${glyph(this.dock.muted ? "muted" : "speaker", c.text, 16)}</span>${this.#slider("master", v, "Volume")}<b data-out="master">${Math.round(v)}%</b></div></div>
          <div class="fl-foot"><button class="fl-btn" data-hint="Opens Display settings.">Display</button><button class="fl-btn" data-hint="Opens Windows Settings.">All Settings</button></div>`;
      }
      case "tray":
        return `<div class="fl-pad tr-pad"><p class="fl-title tr-t">Background apps</p>${TRAY.map(([icon, name]) => `<button class="tr-row" data-hint="Opens ${esc(name)} — right-click for its own tray menu."><img src="assets/icons/${icon}.png" alt="" width="20" height="20"><span>${esc(name)}</span></button>`).join("")}</div>`;
      case "menu":
        return opts.items.map((it) => {
          if (it === "-") return `<hr>`;
          if (it.head) return `<div class="mi head">${esc(it.head)}</div>`;
          return `<button class="mi" role="menuitem" data-mi="${esc(it.id || it.label)}">${it.check ? '<i class="chk">✓</i>' : ""}<span>${esc(it.label)}</span>${it.sub ? '<i class="sub">›</i>' : ""}</button>`;
        }).join("");
      case "hint":
        return `<p class="fl-hint">${esc(opts.text)}</p>`;
      default:
        return "";
    }
  }

  /* ------------------------------------------------------------------ behaviour */

  #wire(kind, el, opts) {
    el.querySelectorAll("[data-hint]").forEach((b) => b.addEventListener("click", () => {
      const t = b.dataset.hint;
      const old = el.querySelector(".fl-toast");
      if (old) old.remove();
      const toast = document.createElement("p");
      toast.className = "fl-toast";
      toast.textContent = t;
      el.appendChild(toast);
      setTimeout(() => toast.remove(), 1800);
    }));
    el.querySelectorAll(".fl-slider").forEach((sl) => this.#wireSlider(sl));
    if (kind === "clock") {
      this.#tickClock();
      el.querySelector('[data-act="seconds"]').addEventListener("click", (e) => {
        this.dock.setSeconds(!this.dock.seconds);
        e.currentTarget.textContent = this.dock.seconds ? "Hide seconds" : "Show seconds";
        this.#tickClock();
      });
    }
    if (kind === "qs") {
      el.querySelectorAll("[data-qs]").forEach((b) => b.addEventListener("click", () => {
        const id = b.dataset.qs;
        if (id === "cast") return;
        this.state[id] = !this.state[id];
        this.open("qs", this.anchor, { key: this.anchorKey });
      }));
    }
    if (kind === "audio") {
      el.querySelector(".mx-mute").addEventListener("click", () => {
        this.dock.setVolume(this.dock.volume, !this.dock.muted);
        this.open("audio", this.anchor, { key: this.anchorKey });
      });
    }
    if (kind === "menu") {
      el.querySelectorAll(".mi[data-mi]").forEach((b) => b.addEventListener("click", () => {
        this.close();
        if (opts.onPick) opts.onPick(b.dataset.mi);
      }));
    }
  }

  #wireSlider(sl) {
    const id = sl.dataset.slider;
    const apply = (v) => {
      v = clamp(Math.round(v), 0, 100);
      sl.style.setProperty("--v", `${v}%`);
      sl.setAttribute("aria-valuenow", v);
      if (id === "master") {
        this.dock.setVolume(v, v === 0 ? this.dock.muted : false);
        this.el.querySelectorAll('[data-out="master"]').forEach((o) => (o.textContent = this.kind === "qs" ? `${v}%` : v));
      } else if (id === "bright") {
        this.state.bright = v;
        this.el.querySelector('[data-out="bright"]').textContent = `${v}%`;
      } else if (id.startsWith("app:")) {
        const name = id.slice(4);
        this.state.apps[name] = v;
        this.el.querySelector(`[data-out="${name}"]`).textContent = v;
      }
    };
    const fromEvent = (e) => {
      const r = sl.getBoundingClientRect();
      return ((e.clientX - r.left) / r.width) * 100;
    };
    sl.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      sl.setPointerCapture(e.pointerId);
      sl.classList.add("drag");
      apply(fromEvent(e));
      const move = (ev) => apply(fromEvent(ev));
      const up = () => { sl.classList.remove("drag"); sl.removeEventListener("pointermove", move); sl.removeEventListener("pointerup", up); };
      sl.addEventListener("pointermove", move);
      sl.addEventListener("pointerup", up);
    });
    sl.addEventListener("keydown", (e) => {
      const cur = parseFloat(sl.getAttribute("aria-valuenow"));
      if (e.key === "ArrowRight" || e.key === "ArrowUp") { apply(cur + 2); e.preventDefault(); }
      if (e.key === "ArrowLeft" || e.key === "ArrowDown") { apply(cur - 2); e.preventDefault(); }
    });
    sl.addEventListener("wheel", (e) => {
      e.preventDefault();
      apply(parseFloat(sl.getAttribute("aria-valuenow")) + (e.deltaY < 0 ? 2 : -2));
    }, { passive: false });
  }

  #tickClock() {
    const el = this.el;
    if (!el) return;
    const now = new Date();
    const o = { hour: "2-digit", minute: "2-digit", hour12: false };
    if (this.dock.seconds) o.second = "2-digit";
    el.querySelector(".cl-day").textContent = now.toLocaleDateString("en-GB", { weekday: "long" });
    el.querySelector(".cl-time").textContent = now.toLocaleTimeString("en-GB", o);
    el.querySelector(".cl-date").textContent = now.toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
    el.querySelectorAll("[data-tz]").forEach((b) => {
      try { b.textContent = now.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false, timeZone: b.dataset.tz }); } catch { b.textContent = "—"; }
    });
  }
}

export { HINTS };
