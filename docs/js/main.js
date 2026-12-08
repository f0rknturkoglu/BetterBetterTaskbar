import { GlassScene, PRESETS } from "./glass.js?v=27";
import { ReplicaDock, THEMES, RADIUS, dockModel } from "./dock.js?v=13";
import { Flyouts, HINTS } from "./flyouts.js?v=22";

const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const clamp = (v, a, b) => Math.min(Math.max(v, a), b);

/* ------------------------------------------------------------------ assets */
// Everything the page can swap to is decoded up front, so toggles never wait on the
// network (and keep working if the connection or a local preview server goes away).
const BACKGROUNDS = {
  lake: { atlas: null, fallback: "assets/bg/lake-fallback.jpg" },
  forest: { atlas: "assets/bg/pixel-dawn-atlas.png", fallback: "assets/bg/forest-fallback.png" },
  night: { atlas: "assets/bg/pixel-night-atlas.png", fallback: "assets/bg/night-fallback.png" },
};
const keep = [];
function preload(src) {
  const i = new Image();
  i.decoding = "async";
  i.src = src;
  keep.push(i);
  return i;
}
[
  ...["ardia", "explorer", "battlenet", "vesktop", "antigravity", "claude", "downloads", "powertoys", "spotify", "steam",
    "everything", "gdrive", "colorpicker", "awake", "fancyzones", "gemini", "genericapp"].map((n) => `assets/icons/${n}.png`),
  ...Object.values(BACKGROUNDS).flatMap((b) => [b.atlas, b.fallback]).filter(Boolean),
].forEach(preload);

/* ------------------------------------------------------------------ nav */
const nav = $("#nav");
const onNav = () => nav.classList.toggle("scrolled", window.scrollY > 8);

/* ------------------------------------------------------------------ stage */
const STEPS = [
  ["Start with the taskbar.", "Start, Search, Task View, pinned and running apps, quick settings and the tray — one bar, drawn by Direct2D in under a millisecond per frame."],
  ["Add the clock.", "Widgets slide in and the bar re-flows around them on the same springs the app uses. Click the clock for the calendar."],
  ["Weather, at a glance.", "Each widget is a native Direct2D card with its own flyout — click it for the five-day forecast."],
  ["Volume you can read.", "The ring tracks the master volume. Click it and drag the sliders in the mixer: the ring follows."],
  ["Your headphones, too.", "Bluetooth battery levels for headphones, mice and controllers, with low-battery alerts in the Dynamic Island."],
  ["PowerToys, one click away.", "A hub for FancyZones, Color Picker, Text Extractor and friends — and 55 widgets in total, still evolving."],
  ["And it is all glass.", "The bar bends the wallpaper behind it through a real shader. Drag the wallpaper, or switch it, and watch the rim fold."],
];

const stageSec = $("#dock");
const stage = $("#stage");
const canvas = $("#stage-canvas");
const dockWrap = $("#dock-wrap");
const dockEl = $("#dock-replica");
const annot = $("#annot");
const scene = new GlassScene(canvas, { maxDpr: 1.5 });
// The static wallpaper shows until the shaders are compiled (in the background where
// the browser supports it), so the page is usable at once even on a slow GPU driver.
stage.classList.add("no-gl");
scene.onready = (ok) => { if (ok) { stage.classList.remove("no-gl"); requestRender(); } };
let theme = "light";
let glassOn = true;
let fit = 1;
let step = -1;
let pan = 0;
let panTarget = 0;
let panRaf = 0;
let dockReady = false;
let rafPending = false;
let progress = 0;
let bg = "forest";

const APP_EXE = { ardia: "Ardia.exe", explorer: "explorer.exe", battlenet: "Battle.net Launcher.exe", vesktop: "vesktop.exe", antigravity: "Antigravity.exe", claude: "claude.exe" };
const CLICK_KIND = { weather: "weather", bt: "bt", audio: "audio", powertoys: "powertoys", clock: "clock", qs: "qs", chevron: "tray" };

const dock = new ReplicaDock(dockEl, {
  theme,
  onChange: () => { placeDock(); syncGlass(); },
  onSlotClick: (s, el) => {
    if (CLICK_KIND[s.key]) return flyouts.toggle(CLICK_KIND[s.key], el, { key: s.key });
    const hint = HINTS[s.key];
    if (hint) return flyouts.toggle("hint", el, { key: s.key, text: hint });
    flyouts.close();
  },
  onSlotContext: (s, el, e) => {
    const at = { x: e.clientX, y: e.clientY };
    if (s && s.kind === "app" && APP_EXE[s.key]) {
      const running = s.ind === "run" || s.ind === "fg";
      const items = [
        { head: s.tip }, { label: "Launch New Instance" }, { label: "Unpin from Dock" }, "-",
        { head: "Tasks" }, { label: APP_EXE[s.key] }, { label: "Open File Location" },
      ];
      if (running) items.push("-", { label: "Always on Top" }, { label: "Snap Window Left" }, { label: "Snap Window Right" }, { label: "Move to Next Monitor" }, "-", { label: "Close Window(s)" }, { label: "End Task (Force)" });
      flyouts.open("menu", el, {
        key: "menu:" + s.key, at, items,
        onPick: (id) => {
          if (id === "Launch New Instance" || id === APP_EXE[s.key]) { dock.bounce(s.key); if (!s.ind) dock.setIndicator(s.key, "run"); }
          if (id === "Unpin from Dock") dock.removeSlot(s.key);
          if (id === "Close Window(s)" || id === "End Task (Force)") dock.setIndicator(s.key, null);
        },
      });
      return;
    }
    flyouts.open("menu", el, {
      key: "menu:dock", at,
      items: [
        { label: "Night Light", check: flyouts.state.night }, "-",
        { label: "Position", sub: true }, { label: "Layout", sub: true }, { label: "Size", sub: true },
        { label: "Auto-hide", sub: true }, { label: "Appearance", sub: true }, { label: "Widgets", sub: true }, "-",
        { label: "BBTaskbar Settings" }, { label: "Windows Search" }, { label: "Task Manager" }, { label: "Import Windows Taskbar Pins" }, "-",
        { label: "Restore Native Taskbar & Quit" },
      ],
      onPick: (id) => {
        if (id === "Night Light") flyouts.state.night = !flyouts.state.night;
      },
    });
  },
});
const flyouts = new Flyouts(stage, dock, { getScale: () => clamp(fit, 0.72, 1.15) });
scene.set(THEMES[theme].glass);

dockReady = true;
const fullWidth = dockModel().reduce((w, s) => w + s.len + 4, 0) - 4 + 20;

// On a phone the whole dock would shrink to ~35 % and become unreadable. Instead it stays
// at a readable scale and pans to whatever the current step is about; the last step
// zooms out to show the whole bar.
const FOCUS = [null, "clock", "weather", "audio", "bt", "powertoys", null];
const isNarrow = () => stage.clientWidth < 640;

function fitFor(w) {
  const whole = clamp((w - 28) / (fullWidth * 1.08), 0.36, 1.25);
  if (!isNarrow() || step === STEPS.length - 1) return whole;
  return Math.max(whole, clamp(w / 520, 0.6, 0.78));
}

function computePan() {
  const key = FOCUS[Math.max(step, 0)];
  const w = stage.clientWidth;
  const over = Math.max(0, (dock.width * fit - (w - 24)) / 2);
  if (!isNarrow() || !key || over <= 0) return 0;
  const r = dock.slotRect(key);
  if (!r) return 0;
  return clamp(-(r.x + r.w / 2 - dock.width / 2) * fit, -over, over);
}

function placeDock(snap = false) {
  if (!dockReady) return;
  panTarget = computePan();
  if (snap || reduce) pan = panTarget;
  dockWrap.style.transform = `translateX(${pan.toFixed(2)}px) scale(${fit.toFixed(4)})`;
  if (Math.abs(panTarget - pan) > 0.3 && !panRaf) {
    const tick = () => {
      pan += (panTarget - pan) * 0.16;
      if (Math.abs(panTarget - pan) < 0.3) pan = panTarget;
      dockWrap.style.transform = `translateX(${pan.toFixed(2)}px) scale(${fit.toFixed(4)})`;
      syncGlass();
      panRaf = pan === panTarget ? 0 : requestAnimationFrame(tick);
    };
    panRaf = requestAnimationFrame(tick);
  }
}

function layoutStage() {
  scene.resize();
  fit = fitFor(stage.clientWidth);
  placeDock(true);
  syncGlass();
}

function syncGlass() {
  if (!glassOn) { scene.glass = null; scene.dirty = true; requestRender(); return; }
  const c = canvas.getBoundingClientRect();
  const d = dockEl.getBoundingClientRect();
  if (d.width < 2) return;
  scene.glass = { x: d.left - c.left, y: d.top - c.top, w: d.width, h: d.height, radius: RADIUS * fit };
  scene.dirty = true;
  requestRender();
  if (step === STEPS.length - 1) drawAnnotations();
}

// Off-screen canvases skip their frames; they render once when scrolled back in.
const onScreen = { stage: true, lab: false };
const visIO = new IntersectionObserver((entries) => entries.forEach((en) => {
  const key = en.target === canvas ? "stage" : "lab";
  onScreen[key] = en.isIntersecting;
  if (en.isIntersecting) (key === "stage" ? requestRender : requestLab)();
}), { rootMargin: "200px 0px" });

function requestRender() {
  if (rafPending || !onScreen.stage) return;
  rafPending = true;
  requestAnimationFrame(() => { rafPending = false; scene.render(); });
}

function stageProgress() {
  const r = stageSec.getBoundingClientRect();
  return clamp(-r.top / Math.max(r.height - window.innerHeight, 1), 0, 1);
}

// "Next" on phones: jump to the middle of the next step, or past the stage after the last.
const stageNext = $("#stage-next");
stageNext.addEventListener("click", () => {
  const top = stageSec.getBoundingClientRect().top + window.scrollY;
  const run = Math.max(stageSec.offsetHeight - window.innerHeight, 1);
  // Read the position now: `step` only updates on the next animation frame.
  const cur = Math.min(STEPS.length - 1, Math.floor(stageProgress() * STEPS.length * 0.9999));
  const target = cur >= STEPS.length - 1
    ? $("#pixels").getBoundingClientRect().top + window.scrollY - 64
    : top + run * Math.min(0.999, (cur + 1.5) / STEPS.length);
  window.scrollTo({ top: target, behavior: reduce ? "auto" : "smooth" });
});

function setStep(i) {
  if (i === step) return;
  const first = step === -1;
  step = i;
  dock.setStep(Math.min(i, 5));
  if (isNarrow()) { fit = fitFor(stage.clientWidth); placeDock(); syncGlass(); }
  $("#step-num").textContent = String(i + 1).padStart(2, "0");
  const t = $("#step-title"), x = $("#step-text");
  const swap = () => { t.textContent = STEPS[i][0]; x.textContent = STEPS[i][1]; t.classList.remove("fade-out"); x.classList.remove("fade-out"); };
  if (first || reduce) swap();
  else { t.classList.add("fade-out"); x.classList.add("fade-out"); setTimeout(swap, 220); }
  annot.classList.toggle("on", i === STEPS.length - 1);
  stageNext.innerHTML = i === STEPS.length - 1 ? 'Continue <span aria-hidden="true">↓</span>' : 'Next <span aria-hidden="true">↓</span>';
  if (i === STEPS.length - 1) drawAnnotations();
}

/** Scroll-driven parallax: the lake's sun sets; pixel layers slide at their own depth. */
function applyParallax(target, p) {
  target.sunY = 0.40 + 0.21 * p;
  target.ridgeOff = [0.004 * p, 0.012 * p, 0.022 * p, 0.034 * p];
  target.lakeOff = 0.034 * p;
  target.layerOff = [0, 2 * p, 4 * p, 7 * p, 11 * p, 18 * p];
  target.dirty = true;
}

// The page opens on the wallpaper: the title sits on it until the first scroll.
const stageHero = $("#stage-hero");
const stageCopy = $(".stage-copy");
const HERO_END = 0.045;
function syncHero() {
  const on = stageProgress() < HERO_END;
  stageHero.classList.toggle("out", !on);
  stageCopy.classList.toggle("out", on);
  stage.classList.toggle("hero-off", !on);
}
$("#hero-cue").addEventListener("click", () => {
  const top = stageSec.getBoundingClientRect().top + window.scrollY;
  const run = Math.max(stageSec.offsetHeight - window.innerHeight, 1);
  window.scrollTo({ top: top + run * 0.075, behavior: reduce ? "auto" : "smooth" });
});

function onStageScroll() {
  syncHero();
  progress = reduce ? 1 : stageProgress();
  setStep(Math.min(STEPS.length - 1, Math.floor(progress * STEPS.length * 0.9999)));
  applyParallax(scene, progress);
  requestRender();
  const r = stageSec.getBoundingClientRect();
  if (r.bottom < window.innerHeight * 0.5 || r.top > window.innerHeight * 0.5) flyouts.close();
}


/** Drag the wallpaper under the glass; it springs back when released. */
function wallpaperDrag(target, el, request, accept) {
  let grab = null;
  let spring = 0;
  const rubber = (v, lim) => lim * Math.tanh(v / lim);
  el.addEventListener("pointerdown", (e) => {
    if (e.button !== 0 || !accept(e)) return;
    cancelAnimationFrame(spring);
    grab = { x: e.clientX - target.pan[0], y: e.clientY - target.pan[1], id: e.pointerId, moved: false };
  });
  el.addEventListener("pointermove", (e) => {
    if (!grab || e.pointerId !== grab.id) return;
    const r = el.getBoundingClientRect();
    const dx = e.clientX - grab.x, dy = e.clientY - grab.y;
    if (!grab.moved && Math.hypot(dx, dy) < 6) return;
    const touch = e.pointerType !== "mouse";
    // On touch screens a vertical swipe belongs to the page scroll.
    if (!grab.moved && touch && Math.abs(dy) > Math.abs(dx)) { grab = null; return; }
    if (!grab.moved) { grab.moved = true; el.classList.add("panning"); try { el.setPointerCapture(e.pointerId); } catch {} }
    target.pan = [rubber(dx, r.width * 0.22), touch ? 0 : rubber(dy, r.height * 0.18)];
    target.dirty = true;
    request();
  });
  const release = (e) => {
    if (!grab || e.pointerId !== grab.id) return;
    grab = null;
    el.classList.remove("panning");
    let [x, y] = target.pan, vx = 0, vy = 0, last = performance.now();
    const tick = (now) => {
      const dt = Math.min((now - last) / 1000, 1 / 30);
      last = now;
      // Same spring as the dock's magnification (k 340, c 26), a little softer.
      vx += (-180 * x - 20 * vx) * dt; vy += (-180 * y - 20 * vy) * dt;
      x += vx * dt; y += vy * dt;
      const done = Math.abs(x) + Math.abs(y) < 0.3 && Math.abs(vx) + Math.abs(vy) < 2;
      target.pan = done ? [0, 0] : [x, y];
      target.dirty = true;
      request();
      if (!done) spring = requestAnimationFrame(tick);
    };
    if (reduce) { target.pan = [0, 0]; target.dirty = true; request(); return; }
    spring = requestAnimationFrame(tick);
  };
  el.addEventListener("pointerup", release);
  el.addEventListener("pointercancel", release);
}
const onStageWallpaper = (e) => !e.target.closest?.(".stage-next, .stage-hero a, .stage-hero button")
  && (e.target === canvas || e.target === stage || e.target.closest?.(".stage-copy, .stage-hero, .stage-scrim"));
wallpaperDrag(scene, stage, requestRender, onStageWallpaper);

function setBackground(target, wrap, name) {
  wrap.dataset.bg = name;
  const b = BACKGROUNDS[name];
  return target.setBackground(name, b.atlas).then(() => {
    if (target === scene) requestRender(); else requestLab();
  });
}

$$('#stage .seg[aria-label="Wallpaper"] button').forEach((b) => b.addEventListener("click", () => {
  bg = b.dataset.bg;
  $$('#stage .seg[aria-label="Wallpaper"] button').forEach((x) => x.setAttribute("aria-checked", String(x === b)));
  setBackground(scene, stage, bg);
}));
$$('#stage .seg[aria-label="Dock theme"] button').forEach((b) => b.addEventListener("click", () => {
  theme = b.dataset.theme;
  $$('#stage .seg[aria-label="Dock theme"] button').forEach((x) => x.setAttribute("aria-checked", String(x === b)));
  dock.setTheme(theme);
  scene.set(THEMES[theme].glass);
  flyouts.refreshTheme();
  requestRender();
}));
$("#glass-toggle").addEventListener("click", (e) => {
  glassOn = !glassOn;
  e.currentTarget.setAttribute("aria-pressed", String(glassOn));
  e.currentTarget.textContent = glassOn ? "Glass on" : "Glass off";
  syncGlass();
});

/* annotations: a spec-sheet overlay on the final step */
function drawAnnotations() {
  const s = stage.getBoundingClientRect();
  const d = dockEl.getBoundingClientRect();
  const k = d.width / Math.max(dock.width, 1);
  const top = d.top - s.top;
  const at = (key) => { const r = dock.slotRect(key); return r ? d.left - s.left + (r.x + r.w / 2) * k : NaN; };
  const narrow = s.width < 760;
  const items = [
    { x: at("search"), t: "Start · Search · Task View", sub: "drawn as vector glyphs", h: 150 },
    { x: at("vesktop"), t: "Apps · fisheye 1.38×", sub: "spring k 340 · c 26", h: 92 },
    { x: at("audio"), t: "Widgets · Direct2D", sub: "each opens its own flyout", h: 150 },
    { x: at("qs"), t: "Quick settings + tray", sub: "Explorer tray bridge", h: 92 },
    { x: d.right - s.left - 8 * k, t: "Liquid Glass", sub: "macOS arc lens · HLSL", h: 150, right: true },
  ].filter((it, i) => (!narrow || i % 2 === 0) && Number.isFinite(it.x) && Number.isFinite(top));
  let svg = "";
  for (const it of items) {
    const y0 = top - it.h * Math.min(fit, 1);
    const y1 = top + 6 * k;
    const anchor = it.right ? "end" : "start";
    const tx = it.right ? it.x + 4 : it.x - 4;
    svg += `<line x1="${it.x}" y1="${y0 + 6}" x2="${it.x}" y2="${y1}"/><circle cx="${it.x}" cy="${y1}" r="2.5"/>`;
    svg += `<text x="${tx}" y="${y0 - 14}" text-anchor="${anchor}">${it.t}</text><text class="sub" x="${tx}" y="${y0}" text-anchor="${anchor}">${it.sub}</text>`;
  }
  annot.setAttribute("viewBox", `0 0 ${s.width} ${s.height}`);
  annot.innerHTML = svg;
}

setInterval(() => dock.refreshClock(), 1000);

/* ------------------------------------------------------------------ loupe */
// The lens shows a second <img> of the same, already-decoded file (no extra request,
// no CSS background fetch), scaled so one image pixel becomes `z` CSS pixels.
function setupLoupe(fig) {
  const loupe = $(".loupe", fig);
  const lensImg = $(".loupe-img", fig);
  const label = $(".loupe-z", fig);
  const zooms = [2, 3, 1.25];
  let zi = 0;
  let last = null;
  const source = () => $("img:not(.loupe-img)", fig);
  const update = (e) => {
    if (e.pointerType === "touch") { fig.classList.add("touch"); return; }
    last = e;
    const img = source();
    if (!img.naturalWidth) return;
    const r = img.getBoundingClientRect();
    const f = fig.getBoundingClientRect();
    const nx = (e.clientX - r.left) / r.width;
    const ny = (e.clientY - r.top) / r.height;
    if (nx < 0 || nx > 1 || ny < 0 || ny > 1) { fig.classList.remove("looking"); return; }
    fig.classList.add("looking");
    const z = zooms[zi];
    if (lensImg.getAttribute("src") !== img.getAttribute("src")) lensImg.src = img.currentSrc || img.src;
    const bw = img.naturalWidth * z, bh = img.naturalHeight * z;
    const lw = loupe.offsetWidth, lh = loupe.offsetHeight;
    lensImg.style.width = `${bw}px`;
    lensImg.style.height = `${bh}px`;
    lensImg.style.transform = `translate(${(lw / 2 - nx * bw).toFixed(1)}px, ${(lh / 2 - ny * bh).toFixed(1)}px)`;
    loupe.style.left = `${e.clientX - f.left - lw / 2}px`;
    loupe.style.top = `${e.clientY - f.top - lh / 2}px`;
    if (label) label.textContent = `${z}× native`;
  };
  fig.addEventListener("pointermove", update);
  fig.addEventListener("pointerleave", () => fig.classList.remove("looking"));
  fig.addEventListener("click", (e) => { zi = (zi + 1) % zooms.length; update(e); });
  fig._refresh = () => { if (last && fig.classList.contains("looking")) update(last); };
}
$$(".zoomable").forEach(setupLoupe);

/* Phones and tablets: no hover, so a tap opens the capture full screen at its native
   pixel size, scrollable in both directions (pinch to zoom further). */
const coarse = () => window.matchMedia("(hover: none), (max-width: 700px)").matches;
const viewerBox = document.createElement("div");
viewerBox.className = "pix-view";
viewerBox.setAttribute("role", "dialog");
viewerBox.setAttribute("aria-modal", "true");
viewerBox.setAttribute("aria-label", "Screenshot at native size");
viewerBox.innerHTML = `<div class="pix-scroll"><img alt=""></div><p class="pix-hint mono">1 : 1 native pixels · drag to look around</p><button class="pix-close" aria-label="Close">×</button>`;
document.body.append(viewerBox);
const pixImg = $("img", viewerBox);
const pixScroll = $(".pix-scroll", viewerBox);
function openPix(img, focusX = 0.5) {
  pixImg.src = img.currentSrc || img.src;
  pixImg.alt = img.alt;
  viewerBox.classList.add("on");
  document.documentElement.classList.add("pix-lock");
  const center = () => {
    pixScroll.scrollLeft = Math.max(0, pixImg.offsetWidth * focusX - pixScroll.clientWidth / 2);
    pixScroll.scrollTop = Math.max(0, (pixImg.offsetHeight - pixScroll.clientHeight) / 2);
  };
  pixImg.onload = center;
  (pixImg.decode ? pixImg.decode().catch(() => {}) : Promise.resolve()).then(() => requestAnimationFrame(center));
  $(".pix-close", viewerBox).focus({ preventScroll: true });
}
function closePix() {
  viewerBox.classList.remove("on");
  document.documentElement.classList.remove("pix-lock");
}
$(".pix-close", viewerBox).addEventListener("click", closePix);
viewerBox.addEventListener("click", (e) => { if (e.target === viewerBox || e.target === pixScroll) closePix(); });
window.addEventListener("keydown", (e) => { if (e.key === "Escape" && viewerBox.classList.contains("on")) closePix(); });
$$(".zoomable").forEach((fig) => fig.addEventListener("click", (e) => {
  if (!coarse()) return;
  e.stopImmediatePropagation();
  const img = $("img:not(.loupe-img)", fig);
  const r = img.getBoundingClientRect();
  openPix(img, clamp((e.clientX - r.left) / Math.max(r.width, 1), 0, 1));
}, true));

/* ------------------------------------------------------------------ pixels viewer */
const VIEWS = {
  matrix: (t, g) => [`assets/screens/dock-${g === "on" ? "liquid" : "clear"}-${t}.png`,
    g === "on"
      ? `Liquid Glass · ${t} UI — ${t === "dark" ? "bright wallpaper is compressed for white text, colours keep their hue" : "dark wallpaper is lifted for dark text, colours stay vivid"}`
      : `Glass off (Clear) · ${t} UI — widgets float on the wallpaper; a soft edge appears only when a window sits behind the bar`],
  split: () => ["assets/screens/dock-split-liquid.png", "Split layout — apps and widgets in two liquid capsules"],
  tokyo: () => ["assets/screens/dock-glass-tokyo-night.png", "Tokyo Night theme pack — Direct2D glass"],
  catppuccin: () => ["assets/screens/dock-glass-catppuccin.png", "Catppuccin theme pack — Direct2D glass"],
  full: () => ["assets/screens/dock-fullwidth-glass.png", "Full-width taskbar layout, edge to edge"],
  top: (t) => [`assets/screens/topbar-${t}.png`, `Top status bar · ${t} — app name on the left, the date centred, compact widgets on the right`],
};
const viewer = { view: "matrix", theme: "light", glass: "on" };
// The other captures are fetched once the page is idle, so they never compete with
// the first paint but are ready before anyone clicks a toggle.
(window.requestIdleCallback || ((f) => setTimeout(f, 1200)))(() => {
  for (const t of ["light", "dark"]) for (const f of Object.values(VIEWS)) for (const g of ["on", "off"]) preload(f(t, g)[0]);
});
const viewerImg = $("#viewer-img");
const viewerShot = $("#viewer-shot");
function showView() {
  const [src, cap] = VIEWS[viewer.view](viewer.theme, viewer.glass);
  $("#viewer-cap").textContent = cap;
  const vt = $(".vtoggles");
  vt.classList.toggle("dim", viewer.view !== "matrix" && viewer.view !== "top");
  $('.vtoggles [data-group="glass"]').style.visibility = viewer.view === "top" ? "hidden" : "";
  if (viewerImg.getAttribute("src") === src) return;
  const next = keep.find((i) => i.src.endsWith(src)) || preload(src);
  const swap = () => {
    viewerImg.width = next.naturalWidth || viewerImg.width;
    viewerImg.height = next.naturalHeight || viewerImg.height;
    viewerImg.src = src;
    viewerImg.style.opacity = "1";
    viewerShot._refresh && viewerShot._refresh();
  };
  viewerImg.style.opacity = "0.25";
  if (next.complete && next.naturalWidth) setTimeout(swap, 90);
  else next.onload = swap;
}
$$("#viewer .tabs button").forEach((b) => b.addEventListener("click", () => {
  viewer.view = b.dataset.view;
  $$("#viewer .tabs button").forEach((x) => x.setAttribute("aria-selected", String(x === b)));
  showView();
}));
$$(".vtoggles .seg").forEach((seg) => $$("button", seg).forEach((b) => b.addEventListener("click", () => {
  viewer[seg.dataset.group] = b.dataset.v;
  $$("button", seg).forEach((x) => x.setAttribute("aria-checked", String(x === b)));
  showView();
})));
showView();

/* ------------------------------------------------------------------ glass lab */
const labWrap = $("#lab-wrap");
const labCanvas = $("#lab-canvas");
const lab = new GlassScene(labCanvas, { maxDpr: 2 });
labWrap.classList.add("no-gl");
lab.onready = (ok) => { if (ok) { labWrap.classList.remove("no-gl"); requestLab(); } };
visIO.observe(canvas);
visIO.observe(labCanvas);
lab.sunY = 0.47;
lab.set({ ...PRESETS.default, adapt: 1, adaptTarget: 0.55, saturation: 1.12, tint: [1, 1, 1, 0.014] });
const cap = { cx: 0.5, cy: 0.66 };
const labHandle = $("#lab-handle");
let labGlassOn = true;
let labPending = false;
function requestLab() {
  if (labPending || !onScreen.lab) return;
  labPending = true;
  requestAnimationFrame(() => { labPending = false; lab.render(); });
}
function placeCapsule() {
  const w = labCanvas.clientWidth, h = labCanvas.clientHeight;
  const cw = Math.min(560, w * 0.62), ch = clamp(h * 0.14, 46, 84);
  const x = clamp(cap.cx * w - cw / 2, -cw * 0.4, w - cw * 0.6);
  const y = clamp(cap.cy * h - ch / 2, -ch * 0.4, h - ch * 0.6);
  lab.glass = labGlassOn ? { x, y, w: cw, h: ch, radius: ch * 0.3 } : null;
  lab.dirty = true;
  labHandle.style.left = `${x + cw / 2}px`;
  labHandle.style.top = `${y - 8}px`;
  requestLab();
}

let drag = null;
const onCapsule = (e) => {
  const g = lab.glass, r = labCanvas.getBoundingClientRect();
  if (!g) return false;
  const x = e.clientX - r.left, y = e.clientY - r.top;
  return x > g.x - 10 && x < g.x + g.w + 10 && y > g.y - 14 && y < g.y + g.h + 10;
};
wallpaperDrag(lab, labWrap, requestLab, (e) => !onCapsule(e));
labWrap.addEventListener("pointerdown", (e) => {
  if (!onCapsule(e)) return;
  const r = labCanvas.getBoundingClientRect();
  drag = { dx: (e.clientX - r.left) / r.width - cap.cx, dy: (e.clientY - r.top) / r.height - cap.cy };
  try { labWrap.setPointerCapture(e.pointerId); } catch {}
  labWrap.classList.add("dragging", "touched");
});
labWrap.addEventListener("pointermove", (e) => {
  const r = labCanvas.getBoundingClientRect();
  if (drag) {
    cap.cx = clamp((e.clientX - r.left) / r.width - drag.dx, 0.05, 0.95);
    cap.cy = clamp((e.clientY - r.top) / r.height - drag.dy, 0.05, 0.97);
    placeCapsule();
  }
});
const endDrag = () => { drag = null; labWrap.classList.remove("dragging"); };
labWrap.addEventListener("pointerup", endDrag);
labWrap.addEventListener("pointercancel", endDrag);

$$("[data-labbg]").forEach((b) => b.addEventListener("click", () => {
  $$("[data-labbg]").forEach((x) => x.setAttribute("aria-checked", String(x === b)));
  setBackground(lab, labWrap, b.dataset.labbg);
}));

const sliders = $$(".slider input");
function paintSlider(inp) {
  inp.style.setProperty("--p", `${inp.value * 100}%`);
  inp.nextElementSibling.textContent = Math.round(inp.value * 100);
}
sliders.forEach((inp) => {
  paintSlider(inp);
  inp.addEventListener("input", () => {
    paintSlider(inp);
    lab.set({ [inp.dataset.param]: parseFloat(inp.value) });
    $$(".presets button").forEach((b) => b.setAttribute("aria-pressed", "false"));
    requestLab();
  });
});
let tween = 0;
$$(".presets button").forEach((b) => b.addEventListener("click", () => {
  $$(".presets button").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
  const target = PRESETS[b.dataset.preset];
  const from = Object.fromEntries(sliders.map((s) => [s.dataset.param, parseFloat(s.value)]));
  const t0 = performance.now();
  const id = ++tween;
  const stepT = (now) => {
    if (id !== tween) return;
    const t = reduce ? 1 : clamp((now - t0) / 450, 0, 1);
    const e = 1 - Math.pow(1 - t, 3);
    const p = {};
    for (const s of sliders) {
      const k = s.dataset.param;
      s.value = from[k] + (target[k] - from[k]) * e;
      paintSlider(s);
      p[k] = parseFloat(s.value);
    }
    lab.set(p);
    requestLab();
    if (t < 1) requestAnimationFrame(stepT);
  };
  requestAnimationFrame(stepT);
}));
const ab = $("#lab-ab");
const abSet = (v) => { labGlassOn = !v; ab.setAttribute("aria-pressed", String(v)); placeCapsule(); };
ab.addEventListener("pointerdown", (e) => { e.preventDefault(); abSet(true); });
ab.addEventListener("pointerup", () => abSet(false));
ab.addEventListener("pointerleave", () => { if (!labGlassOn) abSet(false); });
ab.addEventListener("keydown", (e) => { if (e.key === " " || e.key === "Enter") { e.preventDefault(); abSet(true); } });
ab.addEventListener("keyup", (e) => { if (e.key === " " || e.key === "Enter") abSet(false); });

function layoutLab() {
  lab.resize();
  placeCapsule();
}

/* ------------------------------------------------------------------ reveal, copy */
const io = new IntersectionObserver((entries) => entries.forEach((en) => {
  if (en.isIntersecting) { en.target.classList.add("shown"); io.unobserve(en.target); }
}), { rootMargin: "0px 0px -10% 0px", threshold: 0.12 });
$$("[data-reveal]").forEach((el) => io.observe(el));

$$(".copy").forEach((b) => b.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText($("#" + b.dataset.copy).textContent.trim());
    b.textContent = "Copied";
  } catch {
    b.textContent = "Select it";
  }
  setTimeout(() => (b.textContent = "Copy"), 1500);
}));

/* ------------------------------------------------------------------ film */
{
  const video = $("#film-video"), play = $("#film-play"), fig = video && video.closest(".film");
  if (video && play) {
    play.addEventListener("click", () => { video.muted = false; video.play().catch(() => {}); video.focus(); });
    video.addEventListener("play", () => fig.classList.add("playing"));
    video.addEventListener("ended", () => fig.classList.remove("playing"));
    // Leaving the section pauses the film instead of letting it play to nobody.
    new IntersectionObserver(([en]) => { if (!en.isIntersecting && !video.paused) video.pause(); }, { threshold: 0.15 }).observe(video);
  }
}

/* ------------------------------------------------------------------ loop */
let ticking = false;
window.addEventListener("scroll", () => {
  if (ticking) return;
  ticking = true;
  requestAnimationFrame(() => { ticking = false; onNav(); onStageScroll(); });
}, { passive: true });
window.addEventListener("resize", () => { layoutStage(); layoutLab(); onStageScroll(); flyouts.close(true); });
const ready = () => { layoutStage(); layoutLab(); onNav(); onStageScroll(); };
setBackground(scene, stage, bg);
setBackground(lab, labWrap, "forest");
if (document.fonts && document.fonts.ready) document.fonts.ready.then(ready);
ready();
