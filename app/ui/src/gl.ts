// The WebGL2 trace renderer. Each trace is uploaded once; pan and zoom only change two uniforms (clip = v * a + b
// on each axis), so redrawing a stale reply at the new view costs almost nothing while the sharper one is
// computed. NaN in y is a gap: a trace is drawn as separate line strips around it. One canvas covers the whole
// plot stack and the overview; each trace draws into its pane's rectangle.

const VERT = `#version 300 es
// A line is drawn as a quad per segment (WebGL's own lines are always one device pixel wide): instance k joins
// point k (a_x0, a_y0) to point k + 1 (a_x1, a_y1), and the quad is u_w device pixels wide. u_points draws single
// points as squares instead.
in float a_x0;
in float a_y0;
in float a_x1;
in float a_y1;
uniform vec2 u_x;
uniform vec2 u_y;
uniform vec2 u_vp;
uniform float u_w;
uniform bool u_points;
out float v_s;
void main() {
  v_s = 0.0;
  vec2 p0 = vec2(a_x0 * u_x.x + u_x.y, a_y0 * u_y.x + u_y.y);
  if (u_points) {
    gl_Position = vec4(p0, 0.0, 1.0);
    gl_PointSize = max(2.0, u_w * 1.6);
    return;
  }
  vec2 p1 = vec2(a_x1 * u_x.x + u_x.y, a_y1 * u_y.x + u_y.y);
  vec2 d = (p1 - p0) * u_vp * 0.5;
  float len = length(d);
  d = len > 1e-4 ? d / len : vec2(1.0, 0.0);
  vec2 n = vec2(-d.y, d.x);
  float side = (gl_VertexID & 1) == 0 ? -1.0 : 1.0;
  vec2 base = gl_VertexID < 2 ? p0 : p1;
  // half a width out sideways, and half a width along the line so joints between segments overlap
  float along = gl_VertexID < 2 ? -1.0 : 1.0;
  vec2 off = (n * side + d * along) * (u_w * 0.5);
  gl_Position = vec4(base + off * 2.0 / u_vp, 0.0, 1.0);
  // device pixels along the segment, for dashes
  v_s = (gl_VertexID < 2 ? 0.0 : len) + along * u_w * 0.5;
}`;

const FRAG = `#version 300 es
precision mediump float;
uniform vec4 u_color;
uniform float u_dash;
in float v_s;
out vec4 color;
void main() {
  // u_dash is the dash length in device pixels (0: solid); a dash is followed by a gap of the same length
  if (u_dash > 0.0 && mod(v_s, u_dash * 2.0) > u_dash) discard;
  color = u_color;
}`;

/** A plot line's width in CSS pixels, as the prototype's uPlot lines: with 4x MSAA, quads this wide draw the same ink per
 * unit length as a 1.25 px canvas stroke (measured in WKWebView and Chrome at 1x and 2x). */
export const LINE_WIDTH = 1.25;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** clip = v * a + b */
export interface Axis {
  a: number;
  b: number;
}

export type Rgba = [number, number, number, number];

const ENV_VERT = `#version 300 es
in vec2 a_p;
uniform vec2 u_x;
uniform vec2 u_y;
void main() { gl_Position = vec4(a_p.x * u_x.x + u_x.y, a_p.y * u_y.x + u_y.y, 0.0, 1.0); }`;
const ENV_FRAG = `#version 300 es
precision mediump float;
uniform vec4 u_color;
out vec4 color;
void main() { color = u_color; }`;

/** The band between each pixel column's lowest and highest value: a triangle strip (x, min), (x, max) per column, in
 * runs that break where a column has no data. */
export interface GlEnvelope {
  vao: WebGLVertexArrayObject;
  buf: WebGLBuffer;
  /** [first vertex, vertex count] of each run of adjacent columns */
  runs: [number, number][];
}

/** One uploaded trace. */
export interface GlTrace {
  /** The min/max band, for a reduced trace (see `Renderer.envelope`). */
  env?: GlEnvelope;
  vao: WebGLVertexArrayObject;
  bufs: WebGLBuffer[];
  /** [start, count] of each run without NaN */
  runs: [number, number][];
  /** Each k ends a connected stretch: the segment from point k - 1 to k is drawn dashed. */
  dashes: number[];
}

/** What the UI asks of a trace renderer: the WebGL2 one below, or the Canvas 2D fallback (canvas2d.ts) when WebGL2 isn't there. */
export interface PlotRenderer {
  quads: boolean;
  begin(): void;
  upload(x: Float32Array, y: Float32Array, reuse?: GlTrace, dashed?: Uint32Array): GlTrace;
  envelope(t: GlTrace, x: Float32Array, y: Float32Array): void;
  dropEnvelope(t: GlTrace): void;
  free(t: GlTrace): void;
  draw(t: GlTrace, x: Axis, y: Axis, rgba: Rgba, rect: Rect, width?: number, clip?: Rect, dashed?: boolean, fill?: number): void;
}

/** The WebGL2 renderer, or the Canvas 2D one when this canvas can't give a WebGL2 context (`?renderer=2d` forces it). */
export async function createRenderer(canvas: HTMLCanvasElement): Promise<PlotRenderer> {
  const force = new URLSearchParams(location.search).get('renderer');
  if (force !== '2d') {
    try {
      return new Renderer(canvas);
    } catch (e) {
      console.warn('WebGL2 is not available; drawing with Canvas 2D.', e);
    }
  }
  return new (await import('./canvas2d')).Canvas2dRenderer(canvas);
}

export class Renderer implements PlotRenderer {
  private gl: WebGL2RenderingContext;
  private prog: WebGLProgram;
  private uX: WebGLUniformLocation;
  private uY: WebGLUniformLocation;
  private uColor: WebGLUniformLocation;
  private uVp: WebGLUniformLocation;
  private uW: WebGLUniformLocation;
  private uPoints: WebGLUniformLocation;
  private uDash: WebGLUniformLocation;
  /** Lines as quads (a width of CSS pixels), or WebGL's own one-pixel lines: software GL (headless test browsers) draws quads slowly. */
  quads: boolean;
  private loc: Record<'a_x0' | 'a_y0' | 'a_x1' | 'a_y1', number>;
  private env: { prog: WebGLProgram; uX: WebGLUniformLocation; uY: WebGLUniformLocation; uColor: WebGLUniformLocation; a: number };

  constructor(private canvas: HTMLCanvasElement) {
    const gl = canvas.getContext('webgl2', { antialias: true, alpha: true, premultipliedAlpha: true });
    if (!gl) throw new Error('WebGL2 is not available');
    this.gl = gl;
    this.prog = link(gl, VERT, FRAG);
    this.uX = gl.getUniformLocation(this.prog, 'u_x')!;
    this.uY = gl.getUniformLocation(this.prog, 'u_y')!;
    const info = gl.getExtension('WEBGL_debug_renderer_info');
    const soft = /swiftshader|llvmpipe|software/i.test(String(info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : ''));
    const force = (window as unknown as { __tlmLines?: string }).__tlmLines;
    this.quads = force ? force === 'quads' : !soft;
    this.uColor = gl.getUniformLocation(this.prog, 'u_color')!;
    this.uVp = gl.getUniformLocation(this.prog, 'u_vp')!;
    this.uW = gl.getUniformLocation(this.prog, 'u_w')!;
    this.uPoints = gl.getUniformLocation(this.prog, 'u_points')!;
    this.uDash = gl.getUniformLocation(this.prog, 'u_dash')!;
    const ep = link(gl, ENV_VERT, ENV_FRAG);
    this.env = { prog: ep, uX: gl.getUniformLocation(ep, 'u_x')!, uY: gl.getUniformLocation(ep, 'u_y')!, uColor: gl.getUniformLocation(ep, 'u_color')!, a: gl.getAttribLocation(ep, 'a_p') };
    this.loc = Object.fromEntries((['a_x0', 'a_y0', 'a_x1', 'a_y1'] as const).map((n) => [n, gl.getAttribLocation(this.prog, n)])) as Renderer['loc'];
  }

  /** Matches the drawing buffer to the canvas's size in device pixels, and clears it. */
  begin(): void {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(this.canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(this.canvas.clientHeight * dpr));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
    const gl = this.gl;
    gl.viewport(0, 0, w, h);
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }

  upload(x: Float32Array, y: Float32Array, reuse?: GlTrace, dashed?: Uint32Array): GlTrace {
    const gl = this.gl;
    const t = reuse ?? { vao: gl.createVertexArray()!, bufs: [gl.createBuffer()!, gl.createBuffer()!], runs: [], dashes: [] };
    gl.bindVertexArray(t.vao);
    for (const [k, data] of [[0, x], [1, y]] as const) {
      gl.bindBuffer(gl.ARRAY_BUFFER, t.bufs[k]);
      gl.bufferData(gl.ARRAY_BUFFER, data, gl.DYNAMIC_DRAW);
    }
    gl.bindVertexArray(null);
    t.runs = [];
    t.dashes = dashed ? [...dashed] : [];
    const joins = new Set(t.dashes);
    const anyJoin = joins.size > 0;
    // solid runs: stretches without NaN, cut where a connected stretch joins two points (a plain loop: it runs over every
    // point of every trace of each reply, ~30 times a second while following live)
    let start = -1;
    for (let i = 0; i <= y.length; i++) {
      const v = i < y.length ? y[i] : NaN;
      const ok = v === v;
      if (start >= 0 && (!ok || (anyJoin && joins.has(i)))) {
        t.runs.push([start, i - start]);
        start = -1;
      }
      if (ok && start < 0) start = i;
    }
    return t;
  }

  /** Builds the min/max band of a reduced trace (x in pixel columns, as the core sends it) and puts it on `t`; nothing
   * for a trace with at most one value per column. */
  envelope(t: GlTrace, x: Float32Array, y: Float32Array): void {
    this.dropEnvelope(t);
    // one column at most per point, four numbers each; no allocation per column or point (this runs for every trace of
    // each reply, ~30 times a second while following live: Nov 30, its array per column cost a 32-channel tab frames)
    const out = new Float32Array(4 * x.length);
    let n = 0;
    let col = NaN;
    let mn = Infinity;
    let mx = -Infinity;
    for (let i = 0; i < x.length; i++) {
      const v = y[i];
      if (v !== v) continue;
      const c = Math.floor(x[i]);
      if (c !== col) {
        if (Number.isFinite(mn)) {
          out[n++] = col + 0.5;
          out[n++] = mn;
          out[n++] = col + 0.5;
          out[n++] = mx;
        }
        col = c;
        mn = v;
        mx = v;
      } else {
        if (v < mn) mn = v;
        if (v > mx) mx = v;
      }
    }
    if (Number.isFinite(mn)) {
      out[n++] = col + 0.5;
      out[n++] = mn;
      out[n++] = col + 0.5;
      out[n++] = mx;
    }
    const cols = out.subarray(0, n);
    if (cols.length < 8) return;
    const runs: [number, number][] = [];
    let start = 0;
    for (let k = 1; k <= cols.length / 4; k++) {
      // a run ends where the next column isn't the one beside it
      if (k === cols.length / 4 || cols[4 * k] - cols[4 * (k - 1)] > 1.5) {
        if (k - start >= 2) runs.push([2 * start, 2 * (k - start)]);
        start = k;
      }
    }
    if (!runs.length) return;
    const gl = this.gl;
    const vao = gl.createVertexArray()!;
    const buf = gl.createBuffer()!;
    gl.bindVertexArray(vao);
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(gl.ARRAY_BUFFER, cols, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(this.env.a);
    gl.vertexAttribPointer(this.env.a, 2, gl.FLOAT, false, 0, 0);
    gl.bindVertexArray(null);
    t.env = { vao, buf, runs };
  }

  dropEnvelope(t: GlTrace): void {
    if (!t.env) return;
    this.gl.deleteVertexArray(t.env.vao);
    this.gl.deleteBuffer(t.env.buf);
    t.env = undefined;
  }

  free(t: GlTrace): void {
    this.dropEnvelope(t);
    this.gl.deleteVertexArray(t.vao);
    t.bufs.forEach((b) => this.gl.deleteBuffer(b));
  }

  /** Draws `t` into `rect` (CSS pixels from the canvas's top left); clip space spans the rect. `width` is in CSS pixels.
   *  Nothing is drawn outside `clip` (the stack's visible part, when panes scroll). A `fill` above 0 shades the trace's min/max band first, at that opacity. */
  draw(t: GlTrace, x: Axis, y: Axis, rgba: Rgba, rect: Rect, width = LINE_WIDTH, clip?: Rect, dashed = false, fill = 0): void {
    if ((!t.runs.length && !t.dashes.length) || rect.w <= 0 || rect.h <= 0) return;
    const gl = this.gl;
    const dpr = this.canvas.width / Math.max(1, this.canvas.clientWidth);
    const [vx, vw, vh] = [Math.round(rect.x * dpr), Math.round(rect.w * dpr), Math.round(rect.h * dpr)];
    const vy = this.canvas.height - Math.round(rect.y * dpr) - vh;
    // the scissor: the rect, cut to the clip
    let [sx, sy, sw, sh] = [vx, vy, vw, vh];
    if (clip) {
      const top = Math.max(rect.y, clip.y);
      const bottom = Math.min(rect.y + rect.h, clip.y + clip.h);
      if (bottom <= top) return;
      sh = Math.round(bottom * dpr) - Math.round(top * dpr);
      sy = this.canvas.height - Math.round(bottom * dpr);
    }
    gl.viewport(vx, vy, vw, vh);
    gl.enable(gl.SCISSOR_TEST);
    gl.scissor(sx, sy, sw, sh);
    if (t.env && fill) {
      gl.useProgram(this.env.prog);
      gl.uniform2f(this.env.uX, x.a, x.b);
      gl.uniform2f(this.env.uY, y.a, y.b);
      gl.uniform4f(this.env.uColor, rgba[0], rgba[1], rgba[2], fill);
      gl.enable(gl.BLEND);
      gl.blendFuncSeparate(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      gl.bindVertexArray(t.env.vao);
      for (const [first, count] of t.env.runs) gl.drawArrays(gl.TRIANGLE_STRIP, first, count);
      gl.disable(gl.BLEND);
    }
    gl.useProgram(this.prog);
    gl.uniform2f(this.uX, x.a, x.b);
    gl.uniform2f(this.uY, y.a, y.b);
    gl.uniform2f(this.uVp, vw, vh);
    gl.uniform1f(this.uW, width * dpr);
    gl.uniform4f(this.uColor, ...rgba);
    gl.bindVertexArray(t.vao);
    const { a_x0, a_y0, a_x1, a_y1 } = this.loc;
    // each attribute reads one buffer at a run's first point (the second pair one point on), once per instance
    const point = (loc: number, buf: WebGLBuffer, at: number, divisor: number) => {
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, 1, gl.FLOAT, false, 0, at * 4);
      gl.vertexAttribDivisor(loc, divisor);
    };
    // a dashed line (a channel's own style) is dashed all along; software GL can't, so it stays solid there
    gl.uniform1f(this.uDash, dashed && this.quads ? 6 * dpr : 0);
    for (const [start, count] of t.runs) {
      if (count > 1 && !this.quads) {
        gl.uniform1i(this.uPoints, 1);
        point(a_x0, t.bufs[0], start, 0);
        point(a_y0, t.bufs[1], start, 0);
        point(a_x1, t.bufs[0], start, 0);
        point(a_y1, t.bufs[1], start, 0);
        gl.drawArrays(gl.LINE_STRIP, 0, count);
      } else if (count === 1) {
        gl.uniform1i(this.uPoints, 1);
        point(a_x0, t.bufs[0], start, 0);
        point(a_y0, t.bufs[1], start, 0);
        point(a_x1, t.bufs[0], start, 0);
        point(a_y1, t.bufs[1], start, 0);
        gl.drawArrays(gl.POINTS, 0, 1);
      } else {
        gl.uniform1i(this.uPoints, 0);
        point(a_x0, t.bufs[0], start, 1);
        point(a_y0, t.bufs[1], start, 1);
        point(a_x1, t.bufs[0], start + 1, 1);
        point(a_y1, t.bufs[1], start + 1, 1);
        gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, count - 1);
      }
    }
    // connected stretches: dashed quads (software GL draws them as faint solid lines)
    if (t.dashes.length) {
      gl.uniform1i(this.uPoints, 0);
      gl.uniform1f(this.uDash, this.quads ? 4 * dpr : 0);
      if (!this.quads) gl.uniform4f(this.uColor, rgba[0], rgba[1], rgba[2], rgba[3] * 0.5);
      for (const k of t.dashes) {
        point(a_x0, t.bufs[0], k - 1, 1);
        point(a_y0, t.bufs[1], k - 1, 1);
        point(a_x1, t.bufs[0], k, 1);
        point(a_y1, t.bufs[1], k, 1);
        gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, 1);
      }
      gl.uniform1f(this.uDash, 0);
    }
    gl.bindVertexArray(null);
    gl.disable(gl.SCISSOR_TEST);
  }
}

function link(gl: WebGL2RenderingContext, vs: string, fs: string): WebGLProgram {
  const shader = (type: number, src: string) => {
    const s = gl.createShader(type)!;
    gl.shaderSource(s, src);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) ?? 'shader');
    return s;
  };
  const p = gl.createProgram()!;
  gl.attachShader(p, shader(gl.VERTEX_SHADER, vs));
  gl.attachShader(p, shader(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) ?? 'link');
  return p;
}
