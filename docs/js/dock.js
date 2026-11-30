// BBTaskbar website — a faithful, interactive replica of the real dock.
//
// Every number below comes from the app's source (src/layout/fisheye.rs,
// src/ui/dock_window/{mod,paint}.rs, src/render/primitives.rs) for the "Medium" size at
// dock scale 0.75 — the configuration in the screenshots on this page:
//   icon 29 · slot 41 · gap 4 · pad 10 · bar 56 · slot height 48 · card 42 · radius 18
//   fisheye: raised-cosine radius = icon × 2.6, max 1.38×, spring k=340 c=26, 85 % slot growth
//   widget text: Segoe UI Variable Text 13.1 semibold / 11.0 regular, lead 24 + gap 8, pad 10

const ICON = 29;
const SLOT = ICON + 12;
const GAP = 4;
const PAD = 10;
export const BAR_H = 56;
const SLOT_H = 48;
const CARD_H = SLOT_H - 6;
export const RADIUS = 18;
const MAX_SCALE = 1.38;
const MAG_RADIUS = ICON * 2.6;
const FONT = '"Segoe UI Variable Text", "Segoe UI Variable", "Segoe UI", system-ui, sans-serif';
const P_SIZE = 12.5 * 1.05;
const S_SIZE = 10.5 * 1.05;
const C_SIZE = 13.5 * 1.05;
const W_PAD = 10;
const LEAD = 24;
const LEAD_GAP = 8;

export const THEMES = {
  dark: {
    text: "#F3F6FC", text2: "#A8B2C5", card: "rgba(255,255,255,0.133)", cardHover: "rgba(255,255,255,0.204)",
    accent: "#60A5FA", track: "rgba(168,178,197,0.22)", green: "#34D399", red: "#F87171",
    glass: { adapt: 1, adaptTarget: 0.55, saturation: 1.12, tint: [1, 1, 1, 0.014] },
  },
  light: {
    text: "#121826", text2: "#526077", card: "rgba(255,255,255,0.333)", cardHover: "rgba(255,255,255,0.533)",
    accent: "#2563EB", track: "rgba(82,96,119,0.22)", green: "#16A34A", red: "#DC2626",
    glass: { adapt: 2, adaptTarget: 0.45, saturation: 1.12, tint: [1, 1, 1, 0.037] },
  },
};

/* ---------------------------------------------------------------- glyphs (24-unit grid) */

// Same corner-rounding as PathBuilder::rounded in primitives.rs.
function rounded(pts, r, closed) {
  const n = pts.length;
  const corner = (i) => {
    const p = pts[i], prev = pts[(i + n - 1) % n], next = pts[(i + 1) % n];
    const dx0 = prev[0] - p[0], dy0 = prev[1] - p[1], dx1 = next[0] - p[0], dy1 = next[1] - p[1];
    const l0 = Math.max(Math.hypot(dx0, dy0), 1e-4), l1 = Math.max(Math.hypot(dx1, dy1), 1e-4);
    const rr = Math.min(r, l0 * 0.5, l1 * 0.5);
    return [[p[0] + (dx0 / l0) * rr, p[1] + (dy0 / l0) * rr], [p[0] + (dx1 / l1) * rr, p[1] + (dy1 / l1) * rr]];
  };
  let d = "";
  if (closed) {
    const start = corner(0)[1];
    d = `M${start[0]} ${start[1]}`;
    for (let i = 1; i <= n; i++) {
      const idx = i % n, [a, b] = corner(idx);
      d += `L${a[0]} ${a[1]}Q${pts[idx][0]} ${pts[idx][1]} ${b[0]} ${b[1]}`;
    }
    return d + "Z";
  }
  d = `M${pts[0][0]} ${pts[0][1]}`;
  for (let i = 1; i < n - 1; i++) {
    const [a, b] = corner(i);
    d += `L${a[0]} ${a[1]}Q${pts[i][0]} ${pts[i][1]} ${b[0]} ${b[1]}`;
  }
  return d + `L${pts[n - 1][0]} ${pts[n - 1][1]}`;
}

// pen.arc(cx, cy, r, a0, a1): degrees, 0 = east, clockwise on screen.
function arc(cx, cy, r, a0, a1) {
  const p = (a) => [cx + r * Math.cos((a * Math.PI) / 180), cy + r * Math.sin((a * Math.PI) / 180)];
  const [x0, y0] = p(a0), [x1, y1] = p(a1);
  return `M${x0} ${y0}A${r} ${r} 0 ${Math.abs(a1 - a0) > 180 ? 1 : 0} ${a1 > a0 ? 1 : 0} ${x1} ${y1}`;
}

const rr = (x, y, w, h, r) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}"/>`;
const line = (x0, y0, x1, y1, w) => `<path d="M${x0} ${y0}L${x1} ${y1}"${w ? ` stroke-width="${w}"` : ""}/>`;

const GLYPHS = {
  start: (c) =>
    `<defs><linearGradient id="sg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${mixWhite(c, 0.12)}"/><stop offset="1" stop-color="${scale(c, 0.82)}"/></linearGradient></defs>` +
    `<g fill="url(#sg)" stroke="none">${rr(3, 3, 8.5, 8.5, 1.6)}${rr(12.5, 3, 8.5, 8.5, 1.6)}${rr(3, 12.5, 8.5, 8.5, 1.6)}${rr(12.5, 12.5, 8.5, 8.5, 1.6)}</g>`,
  search: (c, sw) => `<circle cx="10.5" cy="10.5" r="6.5"/>${line(15.4, 15.4, 20, 20, sw * 1.2)}`,
  taskview: () => `${rr(3, 8.5, 13.5, 11.5, 2.4)}<path d="${rounded([[7.5, 8.5], [7.5, 4], [21, 4], [21, 15.5], [16.5, 15.5]], 2.4, false)}"/>`,
  chevron: () => `<path d="${rounded([[6.5, 15], [12, 9.5], [17.5, 15]], 1, false)}"/>`,
  desktop: () => `${rr(3, 4.5, 18, 12.5, 2.4)}${line(12, 17, 12, 20)}${line(8, 20, 16, 20)}`,
  bin: (c) =>
    `<path fill="${c}" fill-opacity="0.28" stroke="none" d="${rounded([[6, 7], [7.2, 19.6], [16.8, 19.6], [18, 7]], 1.6, true)}"/>` +
    `${line(4, 6.5, 20, 6.5)}<path d="${rounded([[9, 6.5], [9.6, 3.8], [14.4, 3.8], [15, 6.5]], 1, false)}"/>` +
    `<path d="${rounded([[5.8, 6.5], [7.1, 20], [16.9, 20], [18.2, 6.5]], 2, false)}"/>${line(10, 10.5, 10, 16)}${line(14, 10.5, 14, 16)}`,
  speaker: (c) => `<path fill="${c}" stroke="none" d="${rounded([[3, 9], [6.8, 9], [11.5, 5], [11.5, 19], [6.8, 15], [3, 15]], 1.2, true)}"/><path d="${arc(12, 12, 4.2, -48, 48)}"/><path d="${arc(12, 12, 8.2, -52, 52)}"/>`,
  speakerLow: (c) => `<path fill="${c}" stroke="none" d="${rounded([[3, 9], [6.8, 9], [11.5, 5], [11.5, 19], [6.8, 15], [3, 15]], 1.2, true)}"/><path d="${arc(12, 12, 4.2, -48, 48)}"/>`,
  muted: (c) => `<path fill="${c}" stroke="none" d="${rounded([[3, 9], [6.8, 9], [11.5, 5], [11.5, 19], [6.8, 15], [3, 15]], 1.2, true)}"/>${line(15.5, 9.5, 20.5, 14.5)}${line(20.5, 9.5, 15.5, 14.5)}`,
  wifi: (c) => `<path d="${arc(12, 19, 4.5, -135, -45)}"/><path d="${arc(12, 19, 9, -135, -45)}"/><path d="${arc(12, 19, 13.5, -132, -48)}"/><circle cx="12" cy="19" r="1.4" fill="${c}" stroke="none"/>`,
  battery: (c) => `${rr(2.5, 7, 17, 10, 2.4)}<g fill="${c}" stroke="none">${rr(20.6, 10, 1.8, 4, 0.9)}${rr(5, 9.5, 8, 5, 1)}</g>`,
  sun: () => {
    let s = `<circle cx="12" cy="12" r="4"/>`;
    for (let i = 0; i < 8; i++) {
      const a = (i * 45 * Math.PI) / 180, c = Math.cos(a), si = Math.sin(a);
      s += line(12 + c * 7, 12 + si * 7, 12 + c * 9, 12 + si * 9);
    }
    return s;
  },
  bell: () => `<path d="M4.5 17L6.5 14.5L6.5 10A5.5 5.5 0 0 1 17.5 10L17.5 14.5L19.5 17Z"/>${line(10, 20.2, 14, 20.2)}`,
  bluetooth: () => `<path d="${rounded([[7, 7.5], [16.5, 16], [12, 20.5], [12, 3.5], [16.5, 8], [7, 16.5]], 1, false)}"/>`,
  moon: () => `<path d="M14.5 3.8A8.6 8.6 0 1 0 19.6 15.6A8.2 8.2 0 0 1 14.5 3.8"/>`,
  cast: (c) => `${rr(3, 4.5, 18, 14, 2.2)}<circle cx="5.5" cy="17.5" r="1.2" fill="${c}" stroke="none"/><path d="${arc(5.5, 17.5, 4.2, -90, 0)}"/><path d="${arc(5.5, 17.5, 7.2, -90, 0)}"/>`,
  airplane: () => `${line(12, 3, 12, 20.5)}${line(4.5, 13, 19.5, 13)}${line(8.5, 19.5, 15.5, 19.5)}`,
  chevronRight: () => `<path d="${rounded([[9, 6.5], [14.5, 12], [9, 17.5]], 1, false)}"/>`,
  chevronDown: () => `<path d="${rounded([[6.5, 9.5], [12, 15], [17.5, 9.5]], 1, false)}"/>`,
  drop: (c) => `<path fill="${c}" stroke="none" d="M12 3.5C9 8 6.8 11 6.8 14.2a5.2 5.2 0 0 0 10.4 0C17.2 11 15 8 12 3.5z"/>`,
  pipette: () => `<path d="M14.5 4.5l5 5M17 7l-9.5 9.5L5 19l2.5-2.5"/><path d="${rounded([[13, 5.5], [18.5, 11], [20.5, 9], [15, 3.5]], 1.2, true)}"/>`,
  document: () => `<path d="${rounded([[6, 3], [13.5, 3], [19, 8.5], [19, 21], [6, 21]], 2, true)}"/>${line(9.5, 13, 15.5, 13)}${line(9.5, 16.5, 15.5, 16.5)}`,
  target: (c) => `<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="3.4" fill="${c}" stroke="none"/>`,
  diamond: () => `<path d="${rounded([[12, 3], [21, 12], [12, 21], [3, 12]], 2.2, true)}"/><circle cx="12" cy="12" r="3"/>`,
  headphones: (c) => `<path d="M4.5 15L4.5 12A7.5 7.5 0 0 1 19.5 12L19.5 15"/><g fill="${c}" stroke="none">${rr(3.2, 13, 4.6, 7.4, 2)}${rr(16.2, 13, 4.6, 7.4, 2)}</g>`,
};

function hexToRgb(h) {
  const v = h.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(v.slice(i, i + 2), 16));
}
function mixWhite(h, t) {
  const [r, g, b] = hexToRgb(h);
  return `rgb(${r + (255 - r) * t},${g + (255 - g) * t},${b + (255 - b) * t})`;
}
function scale(h, k) {
  const [r, g, b] = hexToRgb(h);
  return `rgb(${r * k},${g * k},${b * k})`;
}

/** Glyph as inline SVG at `size` px; stroke follows the app's 1.5-unit rule (min 1.25 px). */
export function glyph(kind, color, size) {
  const k = size / 24;
  const swPx = Math.min(Math.max(1.5 * k, 1.25), 2.6);
  const sw = swPx / k;
  return `<svg class="g" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="${color}" stroke-width="${sw.toFixed(3)}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${GLYPHS[kind](color, sw)}</svg>`;
}

/* ---------------------------------------------------------------- text measurement */

const measureCtx = document.createElement("canvas").getContext("2d");
function textWidth(s, size, weight) {
  measureCtx.font = `${weight} ${size}px ${FONT}`;
  return measureCtx.measureText(s).width;
}
const digits = (s) => s.replace(/[0-9]/g, "0");

/** Same rule as measure_widget_width(): pad + lead + widest line (+4), min 52. */
function widgetWidth(w) {
  if (w.small) return CARD_H + 8;
  let pw = textWidth(digits(w.primary || ""), P_SIZE, 600);
  if ((w.primary || "").endsWith("%")) pw = Math.max(pw, textWidth("100%", P_SIZE, 600));
  const sw = textWidth(w.secondary || "", S_SIZE, 400);
  const hasText = !!(w.primary || w.secondary);
  const lead = w.lead ? LEAD + (hasText ? LEAD_GAP : 0) : 0;
  return Math.max(Math.ceil(W_PAD * 2 + lead + Math.min(Math.max(pw, sw), 180) + 4), 52);
}

/* ---------------------------------------------------------------- springs */

// Closed-form damped spring (FisheyeLayout::step_spring_with_speed).
function stepSpring(cur, target, vel, dt, stiffness = 340, damping = 26) {
  dt = Math.min(Math.max(dt, 0.001), 0.05);
  const omega = Math.sqrt(stiffness);
  const eta = damping / 2;
  const od = Math.sqrt(Math.max(omega * omega - eta * eta, 1));
  const decay = Math.exp(-eta * dt), c = Math.cos(od * dt), s = Math.sin(od * dt);
  const off = cur - target;
  const temp = (vel + eta * off) / od;
  const next = target + decay * (off * c + temp * s);
  const nv = decay * (vel * c - (od * off + eta * temp) * s);
  if (Math.abs(target - next) < 0.002 && Math.abs(nv) < 0.01) return [target, 0, true];
  return [next, nv, false];
}

const falloff = (d, r) => (Math.abs(d) >= r ? 0 : 0.5 * (1 + Math.cos((Math.PI * Math.abs(d)) / r)));

/* ---------------------------------------------------------------- model */

const APPS = [
  ["ardia", "Ardia", null],
  ["explorer", "File Explorer", null],
  ["battlenet", "Battle.net", null],
  ["vesktop", "Vesktop", null],
  ["antigravity", "Antigravity", "run"],
  ["claude", "Claude", "fg"],
  ["downloads", "Downloads", null],
];

export function dockModel() {
  const slots = [
    { key: "start", kind: "sys", glyph: "start", size: ICON * 0.92, len: SLOT, tip: "Start", step: 0, mag: true },
    { key: "search", kind: "sys", glyph: "search", size: ICON * 0.8, len: SLOT, tip: "Search", step: 0, mag: true },
    { key: "taskview", kind: "sys", glyph: "taskview", size: ICON * 0.8, len: SLOT, tip: "Task View", step: 0, mag: true },
    ...APPS.map(([id, tip, ind]) => ({ key: id, kind: "app", icon: `assets/icons/${id}.png`, len: SLOT, tip, ind, step: 0, mag: true })),
    { key: "divider", kind: "divider", len: 10, step: 1 },
    { key: "weather", kind: "widget", lead: "sun", primary: "6°", secondary: "Partly Cloudy", step: 2, tip: "Weather" },
    { key: "bt", kind: "widget", lead: "ring", ring: 1.0, ringColor: "green", ringGlyph: "headphones", primary: "100%", secondary: "soundcore  Q30", step: 4, tip: "soundcore Q30 · 100%" },
    { key: "audio", kind: "widget", lead: "ring", ringColor: "accent", ringGlyph: "speaker", primary: "43%", secondary: "Audio", step: 3, tip: "Volume" },
    { key: "powertoys", kind: "widget", lead: "logo", logo: "assets/icons/powertoys.png", primary: "PowerToys", secondary: "Hub", step: 5, tip: "PowerToys hub" },
    { key: "clock", kind: "widget", small: true, clock: true, step: 1, tip: "Clock" },
    { key: "bell", kind: "widget", lead: "bell", primary: "", secondary: "", step: 1, tip: "Notifications" },
    { key: "qs", kind: "qs", len: 80, step: 0, tip: "Quick Settings" },
    { key: "chevron", kind: "sys", glyph: "chevron", size: 16, len: 30, tip: "System tray", step: 0 },
    { key: "bin", kind: "sys", glyph: "bin", size: 18, len: SLOT, tip: "Recycle Bin", step: 0, red: true },
    { key: "peek", kind: "sys", glyph: "desktop", size: 16, len: 30, tip: "Show desktop", step: 0 },
  ];
  for (const s of slots) if (s.kind === "widget") s.len = widgetWidth(s);
  return slots;
}

/* ---------------------------------------------------------------- the dock */

export class ReplicaDock {
  constructor(root, { theme = "dark", onChange, onSlotClick, onSlotContext } = {}) {
    this.root = root;
    this.onChange = onChange || (() => {});
    this.onSlotClick = onSlotClick || (() => {});
    this.onSlotContext = onSlotContext || (() => {});
    this.volume = 43;
    this.seconds = false;
    this.slots = dockModel();
    this.step = Infinity;
    this.pointer = null;
    this.theme = theme;
    this.muted = false;
    this.width = 0;
    this.#build();
    this.setTheme(theme);
    for (const s of this.slots) {
      s.appear = 1; s.appearV = 0; s.scale = 1; s.scaleV = 0; s.bounce = 0;
    }
    root.addEventListener("pointermove", (e) => this.#pointer(e));
    root.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      const el = e.target.closest(".slot");
      const s = el && this.slots.find((x) => x.el === el);
      this.onSlotContext(s || null, el || root, e);
    });
    root.addEventListener("pointerleave", () => { this.pointer = null; this.hover(null); this.kick(); });
    this.last = performance.now();
    this.tick = this.tick.bind(this);
    this.running = false;
    this.kick();
  }

  #build() {
    this.root.innerHTML = "";
    this.root.classList.add("dock");
    this.tooltip = document.createElement("div");
    this.tooltip.className = "dock-tip";
    this.root.appendChild(this.tooltip);
    for (const s of this.slots) {
      const el = document.createElement("div");
      el.className = `slot slot-${s.kind}`;
      el.dataset.key = s.key;
      s.el = el;
      if (s.kind === "app") {
        // Built once: theme changes never touch (or re-request) the icon images.
        el.innerHTML = `<img class="ic" src="${s.icon}" alt="" width="${ICON}" height="${ICON}" draggable="false" decoding="async"><i class="ind"></i>`;
      }
      if (s.kind === "app" || s.kind === "sys" || s.kind === "widget" || s.kind === "qs") {
        el.addEventListener("click", () => this.#click(s));
        el.addEventListener("pointerenter", () => this.hover(s));
      }
      this.root.appendChild(el);
    }
  }

  #render(s) {
    const t = THEMES[this.theme];
    const el = s.el;
    if (s.kind === "app") {
      return;
    } else if (s.kind === "sys") {
      const color = s.glyph === "start" ? "#60A5FA" : s.red ? t.red : t.text;
      el.innerHTML = `<span class="ic">${glyph(s.glyph, color, Math.round(s.size * 10) / 10)}</span>`;
    } else if (s.kind === "divider") {
      el.innerHTML = `<i class="div" style="background:${t.accent}"></i>`;
    } else if (s.kind === "qs") {
      const vol = this.muted || this.volume <= 0 ? "muted" : this.volume < 50 ? "speakerLow" : "speaker";
      el.innerHTML = `<span class="qs">${glyph("wifi", t.text, 16)}${glyph(vol, t.text, 16)}${glyph("battery", t.text, 16)}</span>`;
    } else if (s.kind === "widget") {
      let lead = "";
      if (s.lead === "sun") lead = `<span class="lead">${glyph("sun", t.text, 18)}</span>`;
      if (s.lead === "bell") lead = `<span class="lead">${glyph("bell", t.text, 18)}</span>`;
      if (s.lead === "logo") lead = `<span class="lead"><img src="${s.logo}" width="20" height="20" alt="" draggable="false"></span>`;
      if (s.lead === "ring") {
        const frac = s.key === "audio" ? (this.muted ? 0 : this.volume / 100) : s.ring;
        const color = s.ringColor === "green" ? t.green : t.accent;
        const r = LEAD / 2 - 1.5, C = 2 * Math.PI * r;
        const g = s.key === "audio" ? (this.muted || this.volume <= 0 ? "muted" : this.volume < 50 ? "speakerLow" : "speaker") : s.ringGlyph;
        lead = `<span class="lead"><svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">` +
          `<circle cx="12" cy="12" r="${r}" fill="none" stroke="${t.track}" stroke-width="2.6"/>` +
          (frac > 0.01 ? `<circle cx="12" cy="12" r="${r}" fill="none" stroke="${color}" stroke-width="2.6" stroke-dasharray="${C * Math.min(frac, 1)} ${C}" transform="rotate(-90 12 12)"/>` : "") +
          `</svg><span class="ring-g">${glyph(g, t.text, s.ringGlyph === "headphones" ? 13 : 12)}</span></span>`;
      }
      if (s.clock) {
        el.innerHTML = `<span class="card"><span class="clock" style="color:${t.text}">${this.#time()}</span></span>`;
      } else {
        const primary = s.key === "audio" ? (this.muted ? "Muted" : `${Math.round(this.volume)}%`) : s.primary;
        const text = primary || s.secondary
          ? `<span class="lines"><b style="color:${t.text}">${primary}</b><small style="color:${t.text2}">${s.secondary}</small></span>`
          : "";
        el.innerHTML = `<span class="card${text ? "" : " only"}">${lead}${text}</span>`;
      }
    }
  }

  #time() {
    const o = { hour: "2-digit", minute: "2-digit", hour12: false };
    if (this.seconds) o.second = "2-digit";
    return new Date().toLocaleTimeString([], o);
  }

  setVolume(v, muted = this.muted) {
    this.volume = Math.max(0, Math.min(100, v));
    this.muted = muted;
    this.#render(this.slots.find((x) => x.key === "audio"));
    this.#render(this.slots.find((x) => x.key === "qs"));
  }

  setSeconds(on) {
    this.seconds = on;
    const c = this.slots.find((x) => x.clock);
    c.len = on ? CARD_H + 26 : CARD_H + 8;
    this.#render(c);
    this.kick();
  }

  /** Unpin animation: the slot collapses out of the bar like in the app. */
  removeSlot(key) {
    const s = this.slots.find((x) => x.key === key);
    if (s) { s.removed = true; this.hover(null); this.kick(); }
  }

  slotEl(key) {
    return this.slots.find((x) => x.key === key)?.el || null;
  }

  setTheme(name) {
    this.theme = name;
    const t = THEMES[name];
    this.root.style.setProperty("--card", t.card);
    this.root.style.setProperty("--card-hover", t.cardHover);
    this.root.style.setProperty("--accent", t.accent);
    this.root.style.setProperty("--run", name === "dark" ? "rgba(168,178,197,0.75)" : "rgba(82,96,119,0.7)");
    this.root.style.setProperty("--tip-bg", name === "dark" ? "rgba(24,26,34,0.92)" : "rgba(250,250,252,0.96)");
    this.root.style.setProperty("--tip-fg", t.text);
    this.root.dataset.theme = name;
    for (const s of this.slots) this.#render(s);
    this.onChange();
  }

  refreshClock() {
    const c = this.slots.find((s) => s.clock);
    if (c) this.#render(c);
  }

  setStep(n) {
    if (n === this.step) return;
    this.step = n;
    this.kick();
  }

  hover(s) {
    this.hovered = s;
    for (const x of this.slots) x.el.classList.toggle("hover", x === s);
    if (s && s.tip) {
      this.tooltip.textContent = s.tip;
      this.tooltip.classList.add("on");
    } else {
      this.tooltip.classList.remove("on");
    }
    this.#placeTip();
  }

  #placeTip() {
    const s = this.hovered;
    if (!s || !s.tip) return;
    const cx = s.x + s.w / 2;
    this.tooltip.style.transform = `translate(${cx}px, 0) translate(-50%, 0)`;
  }

  #pointer(e) {
    const r = this.root.getBoundingClientRect();
    const k = r.width / Math.max(this.width, 1);
    this.pointer = (e.clientX - r.left) / k;
    this.kick();
  }

  #click(s) {
    if (s.kind === "app") {
      for (const a of this.slots) if (a.kind === "app" && a.ind === "fg") a.ind = "run";
      s.ind = "fg";
      s.bounceT = performance.now();
    }
    this.kick();
    this.onSlotClick(s, s.el);
  }

  /** Used by the context menus ("Launch New Instance", "Close Window(s)"). */
  bounce(key) { const s = this.slots.find((x) => x.key === key); if (s) { s.bounceT = performance.now(); this.kick(); } }
  setIndicator(key, ind) { const s = this.slots.find((x) => x.key === key); if (s) { s.ind = ind; this.kick(); } }

  kick() {
    if (!this.running) {
      this.running = true;
      this.last = performance.now();
      requestAnimationFrame(this.tick);
    }
  }

  tick(now) {
    const dt = Math.min((now - this.last) / 1000, 0.05);
    this.last = now;
    let busy = false;

    // Pass 1: nominal centres -> fisheye targets (widgets / tray never magnify).
    let cursor = PAD;
    for (const s of this.slots) {
      const target = s.step <= this.step && !s.removed ? 1 : 0;
      const [a, av, adone] = stepSpring(s.appear, target, s.appearV, dt, 240, 24);
      s.appear = Math.min(Math.max(a, 0), 1.06); s.appearV = av;
      if (!adone) busy = true;
      const len = s.len * Math.min(s.appear, 1);
      const center = cursor + len / 2;
      const tScale = s.mag && this.pointer != null && s.appear > 0.5 ? 1 + (MAX_SCALE - 1) * falloff(this.pointer - center, MAG_RADIUS) : 1;
      const [sc, sv, sdone] = stepSpring(s.scale, tScale, s.scaleV, dt);
      s.scale = Math.min(Math.max(sc, 1), MAX_SCALE + 0.02); s.scaleV = sv;
      if (!sdone) busy = true;
      cursor += len + GAP * Math.min(s.appear, 1);
    }

    // Pass 2: real positions with 85 % slot growth (auto width: the bar grows).
    let x = PAD;
    for (const s of this.slots) {
      const a = Math.min(Math.max(s.appear, 0), 1);
      const extra = (s.scale - 1) * s.len * 0.85;
      s.x = x;
      s.w = s.len * a + extra;
      x += s.w + GAP * a;
    }
    const width = x - GAP + PAD;
    if (Math.abs(width - this.width) > 0.01) {
      this.width = width;
      this.root.style.width = `${width.toFixed(2)}px`;
    }

    for (const s of this.slots) {
      const a = Math.min(Math.max(s.appear, 0), 1);
      const el = s.el;
      el.style.transform = `translate3d(${s.x.toFixed(2)}px,0,0)`;
      el.style.width = `${Math.max(s.w, 0).toFixed(2)}px`;
      el.style.opacity = a < 0.02 ? "0" : String(Math.min(1, a * 1.4));
      el.style.visibility = a < 0.01 ? "hidden" : "visible";
      let bounce = 0;
      if (s.bounceT) {
        const t = (now - s.bounceT) / 1000;
        if (t < 0.55) { bounce = Math.sin((t / 0.55) * Math.PI) * 7; busy = true; } else s.bounceT = 0;
      }
      const lift = s.scale > 1.001 ? Math.min(5 * ((s.scale - 1) / (MAX_SCALE - 1)), 5) : 0;
      const inner = el.firstElementChild;
      if (inner && (s.kind === "app" || s.kind === "sys")) {
        inner.style.transform = `translate3d(0,${(-(lift + bounce)).toFixed(2)}px,0) scale(${(s.scale * (0.6 + 0.4 * a)).toFixed(4)})`;
      } else if (inner) {
        inner.style.transform = `scale(${(0.6 + 0.4 * a).toFixed(4)})`;
      }
      if (s.kind === "app") {
        const ind = el.querySelector(".ind");
        ind.className = `ind ${s.ind || ""}`;
      }
    }
    this.#placeTip();
    this.onChange();
    if (busy) requestAnimationFrame(this.tick);
    else this.running = false;
  }

  /** Slot rects in dock-local CSS px (for annotations). */
  slotRect(key) {
    const s = this.slots.find((x) => x.key === key);
    return s ? { x: s.x, w: s.w } : null;
  }
}
