// A picture of part of the page as it is on screen, for Save the view as an image… (rc.3 test plan 10.4: the image left
// out Gauges and stacked the charts whatever the layout). The panes' own elements are painted in page order, each with
// its background, borders, text, inline SVG (a widget, an icon) and 2D canvases (sparklines, XY, Spectrum), into a
// canvas (PNG) or as SVG elements. The chart canvases that sit over the panes are the caller's to add on top.
//
// It paints what the app's panes use, not every CSS feature: no shadows, gradients or transforms, one radius per box.
// A code widget runs in a sandboxed frame the page can't read; it is drawn as its card with a note.

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What a painter draws, in CSS pixels from the picture's top left. */
export interface Painter {
  fill(b: Box, r: number, color: string): void;
  stroke(b: Box, r: number, color: string, width: number): void;
  line(x1: number, y1: number, x2: number, y2: number, color: string, width: number): void;
  /** `y` is the middle of the line of text. */
  text(s: string, x: number, y: number, font: string, color: string): void;
  clip(b: Box): void;
  unclip(): void;
  /** An inline SVG element, already copied with its computed styles. */
  svg(el: SVGSVGElement, b: Box): void;
  canvas(c: HTMLCanvasElement, b: Box): void;
}

const clear = (c: string) => !c || c === 'transparent' || /rgba\([^)]*,\s*0\)$/.test(c);
const px = (s: string) => parseFloat(s) || 0;
const fontOf = (cs: CSSStyleDeclaration) => `${cs.fontStyle} ${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}`;
const caseOf = (s: string, t: string) => (t === 'uppercase' ? s.toUpperCase() : t === 'lowercase' ? s.toLowerCase() : s);

/** The SVG properties copied onto a widget's elements, so it draws the same outside the page's stylesheet. */
const SVG_PROPS = ['fill', 'stroke', 'stroke-width', 'stroke-dasharray', 'stroke-linecap', 'stroke-linejoin', 'opacity', 'fill-opacity', 'stroke-opacity', 'font-size', 'font-family', 'font-weight', 'text-anchor', 'dominant-baseline', 'visibility'];

/** A copy of an inline SVG that carries its computed styles, sized as on screen. */
export function svgCopy(el: SVGSVGElement, b: Box): SVGSVGElement {
  const copy = el.cloneNode(true) as SVGSVGElement;
  const from = [el, ...el.querySelectorAll('*')];
  const to = [copy, ...copy.querySelectorAll('*')];
  from.forEach((src, k) => {
    const cs = getComputedStyle(src);
    const dst = to[k] as SVGElement;
    const color = cs.color;
    for (const p of SVG_PROPS) {
      let v = cs.getPropertyValue(p);
      if (!v) continue;
      if (v === 'currentcolor' || v === 'currentColor') v = color;
      dst.style.setProperty(p, v);
    }
    if (cs.display === 'none') dst.style.setProperty('display', 'none');
  });
  copy.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
  copy.setAttribute('width', String(b.w));
  copy.setAttribute('height', String(b.h));
  copy.removeAttribute('class');
  return copy;
}

/** Paints `root` and what it holds, from `origin` (client pixels) as the picture's top left. `skip` leaves elements out.
 *  `whole`: what `root` holds is painted past its own box too (a scrolled stack's every pane, not only those in view). */
export function paintDom(root: Element, origin: { x: number; y: number }, p: Painter, skip: (el: Element) => boolean = () => false, whole = false): void {
  const box = (r: DOMRect): Box => ({ x: r.left - origin.x, y: r.top - origin.y, w: r.width, h: r.height });
  const walk = (el: Element) => {
    if (skip(el)) return;
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden' || cs.opacity === '0') return;
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0 && cs.display !== 'contents') return;
    const b = box(r);
    if (el instanceof SVGSVGElement) {
      if (r.width && r.height) p.svg(svgCopy(el, b), b);
      return;
    }
    if (el instanceof SVGElement) return;
    const radius = px(cs.borderTopLeftRadius);
    if (!clear(cs.backgroundColor)) p.fill(b, radius, cs.backgroundColor);
    paintBorders(cs, b, radius, p);
    if (el instanceof HTMLCanvasElement) {
      if (el.width && el.height) p.canvas(el, b);
      return;
    }
    if (el instanceof HTMLIFrameElement) {
      p.text('Code widget (not drawn in images)', b.x + 6, b.y + Math.min(b.h / 2, 14), `11px ${cs.fontFamily}`, cs.color);
      return;
    }
    if (el instanceof HTMLSelectElement) {
      const t = el.selectedOptions[0]?.text ?? '';
      p.text(t, b.x + px(cs.paddingLeft) + px(cs.borderLeftWidth), b.y + b.h / 2, fontOf(cs), cs.color);
      return;
    }
    if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
      const t = el.value || el.placeholder;
      if (t && el.type !== 'checkbox' && el.type !== 'radio' && el.type !== 'range') {
        p.clip(b);
        p.text(t, b.x + px(cs.paddingLeft) + px(cs.borderLeftWidth), b.y + b.h / 2, fontOf(cs), el.value ? cs.color : cs.getPropertyValue('--fg-muted') || cs.color);
        p.unclip();
      }
      return;
    }
    // a swatch drawn by ::before (a chip's colour), at the start of the box and centred on its line
    const pre = getComputedStyle(el, '::before');
    if (pre.content !== 'none' && pre.content !== 'normal' && !clear(pre.backgroundColor) && px(pre.width) > 0 && px(pre.height) > 0) {
      const w = px(pre.width);
      const h = px(pre.height);
      p.fill({ x: b.x + px(cs.borderLeftWidth) + px(cs.paddingLeft) + px(pre.marginLeft), y: b.y + b.h / 2 - h / 2, w, h }, px(pre.borderTopLeftRadius), pre.backgroundColor);
    }
    const clips = (cs.overflowX !== 'visible' || cs.overflowY !== 'visible') && !(whole && el === root);
    if (clips) p.clip(b);
    for (const n of el.childNodes) {
      if (n.nodeType === Node.TEXT_NODE) paintText(n as Text, cs, origin, p);
      else if (n.nodeType === Node.ELEMENT_NODE) walk(n as Element);
    }
    if (clips) p.unclip();
  };
  walk(root);
}

function paintBorders(cs: CSSStyleDeclaration, b: Box, radius: number, p: Painter): void {
  const side = (w: string, s: string, c: string) => (px(w) > 0 && s !== 'none' && s !== 'hidden' && !clear(c) ? px(w) : 0);
  const t = side(cs.borderTopWidth, cs.borderTopStyle, cs.borderTopColor);
  const r = side(cs.borderRightWidth, cs.borderRightStyle, cs.borderRightColor);
  const bt = side(cs.borderBottomWidth, cs.borderBottomStyle, cs.borderBottomColor);
  const l = side(cs.borderLeftWidth, cs.borderLeftStyle, cs.borderLeftColor);
  if (t && t === r && t === bt && t === l && cs.borderTopColor === cs.borderLeftColor && cs.borderTopColor === cs.borderBottomColor && cs.borderTopColor === cs.borderRightColor) {
    p.stroke({ x: b.x + t / 2, y: b.y + t / 2, w: b.w - t, h: b.h - t }, Math.max(0, radius - t / 2), cs.borderTopColor, t);
    return;
  }
  if (t) p.line(b.x, b.y + t / 2, b.x + b.w, b.y + t / 2, cs.borderTopColor, t);
  if (bt) p.line(b.x, b.y + b.h - bt / 2, b.x + b.w, b.y + b.h - bt / 2, cs.borderBottomColor, bt);
  if (l) p.line(b.x + l / 2, b.y, b.x + l / 2, b.y + b.h, cs.borderLeftColor, l);
  if (r) p.line(b.x + b.w - r / 2, b.y, b.x + b.w - r / 2, b.y + b.h, cs.borderRightColor, r);
}

/** A text node, a line at a time: one piece when it fits on a line, else word by word where each word sits. */
function paintText(n: Text, cs: CSSStyleDeclaration, origin: { x: number; y: number }, p: Painter): void {
  const s = n.data;
  if (!s.trim()) return;
  const font = fontOf(cs);
  const range = document.createRange();
  range.selectNodeContents(n);
  const rects = range.getClientRects();
  if (!rects.length) return;
  if (rects.length === 1) {
    // measured without the white space around it, which lays out as a space or nothing
    const a = s.search(/\S/);
    const z = s.trimEnd().length;
    range.setStart(n, a);
    range.setEnd(n, z);
    const r = range.getBoundingClientRect();
    p.text(caseOf(s.slice(a, z).replace(/\s+/g, ' '), cs.textTransform), r.left - origin.x, r.top - origin.y + r.height / 2, font, cs.color);
    return;
  }
  const re = /\S+/g;
  for (let m = re.exec(s); m; m = re.exec(s)) {
    range.setStart(n, m.index);
    range.setEnd(n, m.index + m[0].length);
    const r = range.getBoundingClientRect();
    if (r.width) p.text(caseOf(m[0], cs.textTransform), r.left - origin.x, r.top - origin.y + r.height / 2, font, cs.color);
  }
}

/** A painter into a 2D canvas context; inline SVG is drawn from images loaded first (`preload`). */
export class CanvasPainter implements Painter {
  constructor(
    private c: CanvasRenderingContext2D,
    private images: Map<string, HTMLImageElement>,
  ) {}
  private round(b: Box, r: number) {
    this.c.beginPath();
    if (r > 0 && this.c.roundRect) this.c.roundRect(b.x, b.y, b.w, b.h, Math.min(r, b.w / 2, b.h / 2));
    else this.c.rect(b.x, b.y, b.w, b.h);
  }
  fill(b: Box, r: number, color: string) {
    this.c.fillStyle = color;
    this.round(b, r);
    this.c.fill();
  }
  stroke(b: Box, r: number, color: string, width: number) {
    this.c.strokeStyle = color;
    this.c.lineWidth = width;
    this.round(b, r);
    this.c.stroke();
  }
  line(x1: number, y1: number, x2: number, y2: number, color: string, width: number) {
    this.c.strokeStyle = color;
    this.c.lineWidth = width;
    this.c.beginPath();
    this.c.moveTo(x1, y1);
    this.c.lineTo(x2, y2);
    this.c.stroke();
  }
  text(s: string, x: number, y: number, font: string, color: string) {
    this.c.font = font;
    this.c.fillStyle = color;
    this.c.textBaseline = 'middle';
    this.c.textAlign = 'left';
    this.c.fillText(s, x, y);
  }
  clip(b: Box) {
    this.c.save();
    this.c.beginPath();
    this.c.rect(b.x, b.y, b.w, b.h);
    this.c.clip();
  }
  unclip() {
    this.c.restore();
  }
  svg(el: SVGSVGElement, b: Box) {
    const img = this.images.get(el.outerHTML);
    if (img) this.c.drawImage(img, b.x, b.y, b.w, b.h);
  }
  canvas(cv: HTMLCanvasElement, b: Box) {
    this.c.drawImage(cv, b.x, b.y, b.w, b.h);
  }
}

/** Loads each inline SVG `paintDom` will meet as an image, keyed by its copy's markup (a canvas draws SVG only so). */
export async function preloadSvg(root: Element, origin: { x: number; y: number }, skip: (el: Element) => boolean = () => false): Promise<Map<string, HTMLImageElement>> {
  const marks: string[] = [];
  paintDom(root, origin, { ...NOOP, svg: (el) => marks.push(el.outerHTML) }, skip);
  const out = new Map<string, HTMLImageElement>();
  await Promise.all(
    [...new Set(marks)].map(
      (m) =>
        new Promise<void>((ok) => {
          const img = new Image();
          img.onload = () => (out.set(m, img), ok());
          img.onerror = () => ok();
          img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(m)}`;
        }),
    ),
  );
  return out;
}

const NOOP: Painter = { fill() {}, stroke() {}, line() {}, text() {}, clip() {}, unclip() {}, svg() {}, canvas() {} };

const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const n2 = (n: number) => String(Math.round(n * 100) / 100);

/** A painter that writes SVG elements. */
export class SvgPainter implements Painter {
  out: string[] = [];
  private clips = 0;
  constructor(private prefix = 'c') {}
  fill(b: Box, r: number, color: string) {
    this.out.push(`<rect x="${n2(b.x)}" y="${n2(b.y)}" width="${n2(b.w)}" height="${n2(b.h)}"${r ? ` rx="${n2(Math.min(r, b.w / 2, b.h / 2))}"` : ''} fill="${esc(color)}"/>`);
  }
  stroke(b: Box, r: number, color: string, width: number) {
    this.out.push(`<rect x="${n2(b.x)}" y="${n2(b.y)}" width="${n2(b.w)}" height="${n2(b.h)}"${r ? ` rx="${n2(Math.min(r, b.w / 2, b.h / 2))}"` : ''} fill="none" stroke="${esc(color)}" stroke-width="${n2(width)}"/>`);
  }
  line(x1: number, y1: number, x2: number, y2: number, color: string, width: number) {
    this.out.push(`<path d="M${n2(x1)} ${n2(y1)}L${n2(x2)} ${n2(y2)}" stroke="${esc(color)}" stroke-width="${n2(width)}"/>`);
  }
  text(s: string, x: number, y: number, font: string, color: string) {
    const m = /^(\S+) (\S+) (\S+) (.*)$/.exec(font);
    const [style, weight, size, family] = m ? [m[1], m[2], m[3], m[4]] : ['normal', '400', '12px', 'sans-serif'];
    this.out.push(`<text x="${n2(x)}" y="${n2(y)}" dominant-baseline="central" font-family="${esc(family)}" font-size="${esc(size)}"${weight !== '400' && weight !== 'normal' ? ` font-weight="${esc(weight)}"` : ''}${style !== 'normal' ? ` font-style="${esc(style)}"` : ''} fill="${esc(color)}" xml:space="preserve">${esc(s)}</text>`);
  }
  clip(b: Box) {
    const id = `${this.prefix}${this.clips++}`;
    this.out.push(`<clipPath id="${id}"><rect x="${n2(b.x)}" y="${n2(b.y)}" width="${n2(b.w)}" height="${n2(b.h)}"/></clipPath><g clip-path="url(#${id})">`);
  }
  unclip() {
    this.out.push('</g>');
  }
  svg(el: SVGSVGElement, b: Box) {
    const c = el.cloneNode(true) as SVGSVGElement;
    c.removeAttribute('xmlns');
    c.setAttribute('x', n2(b.x));
    c.setAttribute('y', n2(b.y));
    this.out.push(new XMLSerializer().serializeToString(c).replace(/ xmlns="http:\/\/www\.w3\.org\/2000\/svg"/, ''));
  }
  canvas(cv: HTMLCanvasElement, b: Box) {
    try {
      this.out.push(`<image x="${n2(b.x)}" y="${n2(b.y)}" width="${n2(b.w)}" height="${n2(b.h)}" href="${cv.toDataURL('image/png')}"/>`);
    } catch {
      /* a canvas the page may not read */
    }
  }
}
