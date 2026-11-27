// BBTaskbar website — WebGL scene + liquid glass.
//
// `scene()` is the procedural "golden hour lake" wallpaper (same formulas as the PNG
// the docs use) or a layered pixel-art atlas, and the glass block is a line-by-line port
// of assets/shaders/liquid_glass.hlsl, so what you see here is the dock's actual optics:
// macOS's measured arc lens, tone, darken halo, edge read, highlight and hairline.

const VERT = `
attribute vec2 a_pos;
void main() { gl_Position = vec4(a_pos, 0.0, 1.0); }
`;

const FRAG = `
precision highp float;

uniform vec2  u_res;        // canvas size in device px
uniform float u_dpr;
uniform float u_sunY;       // sun height (0 = top)
uniform vec4  u_ridgeOff;   // per-ridge parallax offsets (height units)
uniform float u_lakeOff;

uniform float u_glassOn;
uniform vec4  u_glass;      // x, y, w, h  (device px, origin top-left)
uniform float u_radius;
uniform float u_thick;
uniform float u_refraction;
uniform float u_dispersion;
uniform float u_frost;
uniform float u_specular;
uniform float u_saturation;
uniform vec4  u_tint;
uniform float u_adapt;      // 0 off, 1 dark UI, 2 light UI
uniform float u_adaptTarget;
uniform vec2  u_cursor;     // device px
uniform float u_cursorOn;

uniform float u_mode;       // 0 = procedural lake, 1 = pixel-art atlas
uniform sampler2D u_atlas;  // 320 x (180 * 6) layer atlas
uniform float u_artScale;   // device px per art pixel
uniform vec2  u_artOrigin;  // device px of art (0,0)
uniform float u_layerOff[6];// per-layer parallax (art px, +down)
uniform vec2  u_pan;        // wallpaper drag offset (device px)

const vec3 SKY0 = vec3(0.1216, 0.2000, 0.3294);
const vec3 SKY1 = vec3(0.3529, 0.3529, 0.4706);
const vec3 SKY2 = vec3(0.8510, 0.5098, 0.3569);
const vec3 SKY3 = vec3(0.9647, 0.7608, 0.4980);
const vec3 GLOW = vec3(1.0, 0.8510, 0.6275);
const vec3 DISC = vec3(1.0, 0.9569, 0.8706);
const vec3 GLINT = vec3(1.0, 0.8863, 0.6902);
const float SHORE = 0.765;
const float SUNX = 0.66;
const float SUNR = 0.060;

vec3 skyRamp(float t) {
  t = clamp(t, 0.0, 1.0);
  if (t < 0.30) return mix(SKY0, SKY1, t / 0.30);
  if (t < 0.55) return mix(SKY1, SKY2, (t - 0.30) / 0.25);
  if (t < 0.72) return mix(SKY2, SKY3, (t - 0.55) / 0.17);
  return SKY3;
}

vec3 sky(float x, float v, float aspect, bool disc) {
  vec3 c = skyRamp(v / 0.75);
  float dx = (x - SUNX) * aspect;
  float dy = v - u_sunY;
  float d = sqrt(dx * dx + dy * dy);
  c += (exp(-d / 0.16) * 0.55 + exp(-d / 0.05) * 0.35) * GLOW;
  if (!disc) return c;
  float k = clamp((SUNR - d) / 0.004, 0.0, 1.0);
  return mix(c, DISC, k);
}

vec3 ridge(vec3 col, float x, float v, float aspect, float base, float amp, float f1, float f2,
           float ph, vec3 rc, float off, float idx) {
  float vv = v - off;
  float h = base + amp * sin(f1 * x * aspect + ph) + amp * 0.45 * sin(f2 * x * aspect + ph * 1.7);
  if (vv <= h) return col;
  float depth = clamp((vv - h) / 0.25, 0.0, 1.0);
  float haze = 0.38 - idx * 0.09;
  vec3 layer = rc * (1.0 - 0.35 * depth);
  layer = mix(layer, sky(x, 0.6, aspect, false), haze);
  float a = clamp((vv - h) * u_res.y / 1.2, 0.0, 1.0);
  return mix(col, layer, a);
}

vec4 artLayer(float i, vec2 a, float off) {
  float y = a.y - off;
  if (i > 0.5 && (y < 0.0 || y >= 180.0)) return vec4(0.0);
  y = clamp(y, 0.0, 179.0);
  float x = clamp(a.x, 0.0, 319.0);
  vec2 uv = vec2((floor(x) + 0.5) / 320.0, (i * 180.0 + floor(y) + 0.5) / 1080.0);
  return texture2D(u_atlas, uv);
}

vec3 sceneArt(vec2 px) {
  // Dragging the wallpaper moves near layers more than far ones (depth parallax).
  vec2 a = (px - u_artOrigin - u_pan * 0.35) / u_artScale;
  vec3 col = artLayer(0.0, a, u_layerOff[0]).rgb;
  for (int i = 1; i < 6; i++) {
    float depth = 0.35 + 0.13 * float(i);
    vec2 ai = (px - u_artOrigin - u_pan * depth) / u_artScale;
    vec4 l = artLayer(float(i), ai, u_layerOff[i]);
    col = mix(col, l.rgb, l.a);
  }
  return col;
}

vec3 sceneLake(vec2 px);
vec3 scene(vec2 px) {
  if (u_mode > 0.5) return sceneArt(px);
  return sceneLake(px - u_pan);
}

vec3 sceneLake(vec2 px) {
  float aspect = u_res.x / u_res.y;
  float x = px.x / u_res.x;
  float v = px.y / u_res.y;
  vec3 col = sky(x, v, aspect, true);
  col = ridge(col, x, v, aspect, 0.560, 0.030, 3.1, 7.3, 0.4, vec3(0.7725, 0.4784, 0.3608), u_ridgeOff.x, 0.0);
  col = ridge(col, x, v, aspect, 0.615, 0.038, 2.3, 5.9, 2.1, vec3(0.6392, 0.3294, 0.2784), u_ridgeOff.y, 1.0);
  col = ridge(col, x, v, aspect, 0.670, 0.042, 1.7, 4.6, 4.0, vec3(0.4353, 0.2118, 0.2667), u_ridgeOff.z, 2.0);
  col = ridge(col, x, v, aspect, 0.725, 0.030, 2.9, 8.1, 1.3, vec3(0.2314, 0.1412, 0.2510), u_ridgeOff.w, 3.0);
  float sv = v - u_lakeOff;
  if (sv > SHORE) {
    float mv = SHORE - (sv - SHORE) * 1.9;
    vec3 refl = sky(x, mv, aspect, false) * 0.80;
    float depth = max(sv - SHORE, 0.0) + 0.012;
    float phase = 2.6 / depth;
    float r1 = sin(phase + sin(x * aspect * 17.0 / (depth * 6.0 + 0.4)) * 1.6 + sin(x * aspect * 5.0));
    float r2 = sin(phase * 0.47 + sin(x * aspect * 9.0 + 1.3) * 2.4);
    float streak = (0.5 + 0.5 * r1) * (0.5 + 0.5 * r2);
    refl *= 0.90 + 0.16 * streak;
    float dist = abs((x - SUNX) * aspect);
    float width = 0.03 + (sv - SHORE) * 0.55;
    float path = exp(-pow(dist / max(width, 1e-3), 2.0));
    float sparkle = clamp(streak * 1.6 - 0.55, 0.0, 1.0) * path;
    refl += (sparkle * 0.9 + path * 0.12) * GLINT;
    refl += exp(-pow((sv - SHORE) * u_res.y / 1.5, 2.0)) * 0.25;
    col = refl;
  }
  return clamp(col, 0.0, 1.0);
}

// 9-tap disc blur of the scene (the app pre-blurs the wallpaper band on the CPU).
vec3 frostSample(vec2 px) {
  float r = 9.0 * u_dpr;
  vec3 s = scene(px) * 0.2;
  s += scene(px + vec2( r, 0.0)) * 0.1;
  s += scene(px + vec2(-r, 0.0)) * 0.1;
  s += scene(px + vec2(0.0,  r)) * 0.1;
  s += scene(px + vec2(0.0, -r)) * 0.1;
  float q = r * 0.62;
  s += scene(px + vec2( q,  q)) * 0.1;
  s += scene(px + vec2(-q,  q)) * 0.1;
  s += scene(px + vec2( q, -q)) * 0.1;
  s += scene(px + vec2(-q, -q)) * 0.1;
  return s;
}

float sdRoundedBox(vec2 p, vec2 b, float r) {
  vec2 q = abs(p) - b + r;
  return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

const vec3 LUMA = vec3(0.2126, 0.7152, 0.0722);

// Highlight every 0.5 device px from the edge (fitted to Apple Music's frames).
float highlightAt(float d) {
  float f = d / 0.5;
  if (f >= 14.0) return 0.0;
  float v0 = 0.0; float v1 = 0.0;
  for (int i = 0; i < 15; i++) {
    float h = i == 0 ? 0.13 : i == 1 ? 0.085 : i == 2 ? 0.032 : i == 3 ? 0.019 : i == 4 ? 0.014
            : i == 5 ? 0.011 : i == 6 ? 0.009 : i == 7 ? 0.007 : i == 8 ? 0.005 : i == 9 ? 0.004
            : i == 10 ? 0.003 : i == 11 ? 0.002 : i == 12 ? 0.001 : i == 13 ? 0.0005 : 0.0;
    if (float(i) == floor(f)) v0 = h;
    if (float(i) == floor(f) + 1.0) v1 = h;
  }
  return mix(v0, v1, fract(f));
}

float toneOf(float l, float mode) {
  l = clamp(l, 0.0, 1.0);
  if (mode < 1.5) return (30.0 + 125.0 * pow(l, 0.70)) / 255.0;
  return (80.0 + 168.0 * pow(l, 0.80)) / 255.0;
}

void main() {
  vec2 frag = vec2(gl_FragCoord.x, u_res.y - gl_FragCoord.y);
  vec3 bg = scene(frag);
  if (u_glassOn < 0.5) { gl_FragColor = vec4(bg, 1.0); return; }

  vec2 half_ = u_glass.zw * 0.5;
  vec2 center = u_glass.xy + half_;
  vec2 p = frag - center;
  float r = min(u_radius, min(half_.x, half_.y));
  float sd = sdRoundedBox(p, half_, r);
  float glassCov = clamp(0.5 - sd, 0.0, 1.0);
  float ringCov = clamp(1.5 - sd, 0.0, 1.0) - glassCov;
  if (glassCov <= 0.0 && ringCov <= 0.0) { gl_FragColor = vec4(bg, 1.0); return; }

  const float e = 0.5;
  vec2 grad = vec2(
    sdRoundedBox(p + vec2(e, 0.0), half_, r) - sdRoundedBox(p - vec2(e, 0.0), half_, r),
    sdRoundedBox(p + vec2(0.0, e), half_, r) - sdRoundedBox(p - vec2(0.0, e), half_, r));
  float glen = length(grad);
  vec2 n = glen > 1e-4 ? grad / glen : vec2(0.0, -1.0);

  // Dark hairline just outside the round ends: page * (1 - 0.55 |n_x|^3).
  float lineA = ringCov * 0.55 * pow(abs(n.x), 3.0) * clamp(u_specular + 0.25, 0.0, 1.0);
  if (glassCov <= 0.0) { gl_FragColor = vec4(bg * (1.0 - lineA), 1.0); return; }

  // Arc lens: A = r, H = r/2 (u_thick), inward only, flat face.
  float R = min(half_.x, half_.y);
  float H = max(u_thick, 1.0);
  float A = 1.01 * R * (u_refraction / 0.6);
  float d = max(-sd, 0.0);
  float t = clamp(d / H, 0.0, 1.0);
  float shift = A * (1.0 - sqrt(max((2.0 - t) * t, 0.0)));
  float tt = max(t * (2.0 - t), 1e-3);
  float squeeze = t >= 1.0 ? 1.0 : abs(1.0 - (A / H) * (1.0 - t) / sqrt(tt));
  vec2 src = frag - n * shift;
  float rimW = clamp(1.0 - t, 0.0, 1.0);

  // Area sampling across the squeezed footprint (+ optional dispersion in the rim).
  float span = clamp(squeeze - 1.0, 0.0, 24.0 * u_dpr);
  float k = u_dispersion * 0.35 * rimW * rimW;
  vec2 dq = n * shift * k;
  vec3 sharp = vec3(0.0);
  for (int j = 0; j < 4; j++) {
    vec2 q = src - n * ((float(j) + 0.5) / 4.0 - 0.5) * span;
    sharp += vec3(scene(q + dq).r, scene(q).g, scene(q - dq).b);
  }
  sharp *= 0.25;
  vec3 frosted = frostSample(src);

  vec3 col = mix(sharp, frosted, u_frost * 0.85);

  // Darken halo: bright fine detail dims towards darker surroundings; blacks stay.
  float rimFade = 1.0 - smoothstep(0.0, H * 0.9, d);
  col = mix(col, min(col, frosted), 0.70 + 0.18 * rimFade);

  // Edge read: the outermost pixels see the page beyond the edge (blurred) and under them.
  float edgeW = 1.0 - smoothstep(0.0, 2.1 * u_dpr, d);
  if (edgeW > 0.0) {
    vec3 beyond = frostSample(frag + n * (R * 0.42));
    col = mix(col, beyond, 0.55 * edgeW * mix(0.75, 1.0, abs(n.y)));
  }
  col = mix(col, bg, 0.45 * clamp(1.0 - d / (1.6 * u_dpr), 0.0, 1.0));

  // macOS's luminance tone with a small colour gain; hue kept, no veil.
  float l = dot(col, LUMA);
  float tl = u_adapt > 0.5 ? mix(l, toneOf(l, u_adapt), clamp(u_adaptTarget, 0.0, 1.0)) : l;
  col = max((col - l) * u_saturation + tl, 0.0);
  col = mix(col, u_tint.rgb, u_tint.a);

  // Highlight along the top and bottom edges only, towards 2x white, hue kept.
  float dd = d / max(u_dpr * 0.5, 0.5);
  float hl = highlightAt(dd) * pow(abs(n.y), 3.5) * u_specular;
  if (u_cursorOn > 0.5) {
    float sigma = max(half_.y, 16.0 * u_dpr) * 1.4;
    vec2 dc = frag - u_cursor;
    float glow = exp(-dot(dc, dc) / (2.0 * sigma * sigma));
    col += glow * 0.055 * u_specular;
    hl += glow * highlightAt(dd) * 0.9 * u_specular;
  }
  float lh = max(dot(col, LUMA), 1e-3);
  col *= 1.0 + min(hl * (2.0 - lh) / lh, 6.0);
  col = clamp(col, 0.0, 1.0);
  gl_FragColor = vec4(mix(bg * (1.0 - lineA), col, glassCov), 1.0);
}
`;

export const PRESETS = {
  default: { refraction: 0.6, dispersion: 0.0, frost: 0.15, specular: 1.0 },
  clear: { refraction: 0.6, dispersion: 0.0, frost: 0.0, specular: 1.0 },
  frosted: { refraction: 0.5, dispersion: 0.0, frost: 0.9, specular: 0.85 },
  prism: { refraction: 0.95, dispersion: 1.0, frost: 0.05, specular: 1.0 },
};

/** Lens depth H shared with the app (`lens_depth`): half the radius of the short side. */
export function lensDepth(height, width) {
  return Math.max(0.495 * Math.min(height, width) / 2, 1);
}

export class GlassScene {
  constructor(canvas, { maxDpr = 1.75 } = {}) {
    this.canvas = canvas;
    this.maxDpr = maxDpr;
    this.params = { ...PRESETS.default, saturation: 1.12, tint: [1, 1, 1, 0.0], adapt: 1, adaptTarget: 1 };
    this.pan = [0, 0]; // wallpaper drag offset, CSS px
    this.glass = null; // {x,y,w,h,radius} in CSS px relative to the canvas
    this.cursor = null;
    this.sunY = 0.5;
    this.ridgeOff = [0, 0, 0, 0];
    this.lakeOff = 0;
    this.mode = 0;
    this.layerOff = [0, 0, 0, 0, 0, 0];
    this.textures = {};
    this.dirty = true;
    this.ok = this.#init();
  }

  #init() {
    const gl = this.canvas.getContext("webgl", { antialias: false, alpha: false, premultipliedAlpha: false, powerPreference: "high-performance" });
    if (!gl) return false;
    const sh = (type, src) => {
      const s = gl.createShader(type);
      gl.shaderSource(s, src);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) {
        console.warn("glass shader:", gl.getShaderInfoLog(s));
        return null;
      }
      return s;
    };
    const vs = sh(gl.VERTEX_SHADER, VERT);
    const fs = sh(gl.FRAGMENT_SHADER, FRAG);
    if (!vs || !fs) return false;
    const prog = gl.createProgram();
    gl.attachShader(prog, vs);
    gl.attachShader(prog, fs);
    gl.linkProgram(prog);
    if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return false;
    gl.useProgram(prog);
    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const loc = gl.getAttribLocation(prog, "a_pos");
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
    this.gl = gl;
    this.u = {};
    const n = gl.getProgramParameter(prog, gl.ACTIVE_UNIFORMS);
    for (let i = 0; i < n; i++) {
      const info = gl.getActiveUniform(prog, i);
      this.u[info.name] = gl.getUniformLocation(prog, info.name);
    }
    this.canvas.addEventListener("webglcontextlost", (e) => { e.preventDefault(); this.ok = false; });
    return true;
  }

  /** "lake" (procedural) or the URL of a 320x1080 pixel-art layer atlas. */
  setBackground(name, url) {
    if (!this.ok) return Promise.resolve();
    if (name === "lake" || !url) {
      this.mode = 0;
      this.dirty = true;
      return Promise.resolve();
    }
    const use = (tex) => {
      const gl = this.gl;
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.uniform1i(this.u.u_atlas, 0);
      this.mode = 1;
      this.dirty = true;
    };
    if (this.textures[url]) { use(this.textures[url]); return Promise.resolve(); }
    return new Promise((resolve) => {
      const img = new Image();
      img.onload = () => {
        const gl = this.gl;
        const tex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, tex);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
        gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
        this.textures[url] = tex;
        use(tex);
        resolve();
      };
      img.onerror = () => resolve();
      img.src = url;
    });
  }

  set(partial) {
    Object.assign(this.params, partial);
    this.dirty = true;
  }

  resize() {
    const dpr = Math.min(window.devicePixelRatio || 1, this.maxDpr);
    const r = this.canvas.getBoundingClientRect();
    const w = Math.max(1, Math.round(r.width * dpr));
    const h = Math.max(1, Math.round(r.height * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
      this.dirty = true;
    }
    this.dpr = w / Math.max(r.width, 1);
  }

  render() {
    if (!this.ok || !this.dirty) return;
    this.dirty = false;
    const { gl, u, params: p } = this;
    const dpr = this.dpr || 1;
    gl.viewport(0, 0, this.canvas.width, this.canvas.height);
    gl.uniform2f(u.u_res, this.canvas.width, this.canvas.height);
    gl.uniform1f(u.u_dpr, dpr);
    gl.uniform1f(u.u_sunY, this.sunY);
    gl.uniform4f(u.u_ridgeOff, ...this.ridgeOff);
    gl.uniform1f(u.u_lakeOff, this.lakeOff);
    gl.uniform1f(u.u_mode, this.mode);
    gl.uniform2f(u.u_pan, this.pan[0] * dpr, this.pan[1] * dpr);
    if (this.mode > 0.5) {
      // Integer pixel scale, bottom-aligned and centred: the meadow sits under the dock.
      const W = this.canvas.width, H = this.canvas.height;
      const s = Math.max(1, Math.ceil(Math.max(W / 320, H / 180)));
      gl.uniform1f(u.u_artScale, s);
      gl.uniform2f(u.u_artOrigin, Math.round((W - 320 * s) / 2), H - 180 * s);
      gl.uniform1fv(u["u_layerOff[0]"], new Float32Array(this.layerOff));
    }
    const g = this.glass;
    gl.uniform1f(u.u_glassOn, g ? 1 : 0);
    if (g) {
      gl.uniform4f(u.u_glass, g.x * dpr, g.y * dpr, g.w * dpr, g.h * dpr);
      gl.uniform1f(u.u_radius, g.radius * dpr);
      gl.uniform1f(u.u_thick, lensDepth(g.h, g.w) * dpr);
      gl.uniform1f(u.u_refraction, p.refraction);
      gl.uniform1f(u.u_dispersion, p.dispersion);
      gl.uniform1f(u.u_frost, p.frost);
      gl.uniform1f(u.u_specular, p.specular);
      gl.uniform1f(u.u_saturation, p.saturation);
      gl.uniform4f(u.u_tint, ...p.tint);
      gl.uniform1f(u.u_adapt, p.adapt);
      gl.uniform1f(u.u_adaptTarget, p.adaptTarget);
      const c = this.cursor;
      gl.uniform1f(u.u_cursorOn, c ? 1 : 0);
      gl.uniform2f(u.u_cursor, c ? c.x * dpr : -1e4, c ? c.y * dpr : -1e4);
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}
