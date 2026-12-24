//! What a chart is drawn on: a page of the PDF, or an SVG in the HTML report. Both have the same marks in the same
//! places; the SVG names its colours, so that the page's light and dark schemes each give them theirs.

use std::fmt::Write as _;

use super::layout::{BAND, GRID, INK, LIMIT, LINES, MUTED, RULE};
use crate::pdf::{Doc, Face, Rgb};

/// `s` as text or an attribute's value in HTML.
pub(super) fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub(crate) trait Canvas {
    fn fill(&mut self, color: Rgb, x: f64, y: f64, w: f64, h: f64);
    fn frame(&mut self, color: Rgb, width: f64, x: f64, y: f64, w: f64, h: f64);
    fn line(&mut self, color: Rgb, width: f64, from: (f64, f64), to: (f64, f64), dash: Option<(f64, f64)>);
    fn trace(&mut self, color: Rgb, width: f64, clip: [f64; 4], points: &[(f64, f64)]);
    fn text(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str);
    fn text_right(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str);
    /// What the pointer reads over a box (nothing on paper).
    fn tip(&mut self, _area: [f64; 4], _text: &str) {}
}

impl Canvas for Doc {
    fn fill(&mut self, color: Rgb, x: f64, y: f64, w: f64, h: f64) {
        Doc::fill(self, color, x, y, w, h);
    }
    fn frame(&mut self, color: Rgb, width: f64, x: f64, y: f64, w: f64, h: f64) {
        Doc::frame(self, color, width, x, y, w, h);
    }
    fn line(&mut self, color: Rgb, width: f64, from: (f64, f64), to: (f64, f64), dash: Option<(f64, f64)>) {
        Doc::line(self, color, width, from, to, dash);
    }
    fn trace(&mut self, color: Rgb, width: f64, clip: [f64; 4], points: &[(f64, f64)]) {
        Doc::trace(self, color, width, clip, points);
    }
    fn text(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        Doc::text(self, face, size, color, x, y, text);
    }
    fn text_right(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        Doc::text_right(self, face, size, color, x, y, text);
    }
}

/// One drawing, in points.
#[derive(Debug, Default)]
pub(crate) struct Svg {
    body: String,
}

/// A colour by its name on the page (`--ink`), so that it changes with the scheme.
fn name(c: Rgb) -> &'static str {
    let named = [
        (INK, "ink"),
        (MUTED, "muted"),
        (RULE, "rule"),
        (GRID, "grid"),
        (BAND, "band"),
        (LIMIT, "limit"),
        (LINES[0], "l1"),
        (LINES[1], "l2"),
        (LINES[2], "l3"),
        ((255, 255, 255), "page"),
    ];
    named.iter().find(|(k, _)| *k == c).map_or("markbg", |(_, n)| n)
}

/// A place, to a tenth of a point.
fn n(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or_else(|| s.clone(), str::to_owned)
}

impl Svg {
    /// The drawing as an element that fills the page's width; `label` says what it shows.
    pub fn finish(self, width: f64, height: f64, label: &str) -> String {
        format!(
            "<svg viewBox=\"0 0 {} {}\" role=\"img\" aria-label=\"{}\">{}</svg>",
            n(width),
            n(height),
            esc(label),
            self.body
        )
    }

    fn words(&mut self, face: Face, size: f64, color: Rgb, (x, y): (f64, f64), text: &str, end: &str) {
        let bold = if face == Face::Bold { " font-weight=\"600\"" } else { "" };
        let _ = write!(
            self.body,
            "<text x=\"{}\" y=\"{}\" font-size=\"{size}\"{bold}{end} fill=\"var(--{})\">{}</text>",
            n(x),
            n(y),
            name(color),
            esc(text)
        );
    }
}

impl Canvas for Svg {
    fn fill(&mut self, color: Rgb, x: f64, y: f64, w: f64, h: f64) {
        let (x, y, w, h) = (n(x), n(y), n(w), n(h));
        let _ = write!(
            self.body,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"var(--{})\"/>",
            name(color)
        );
    }

    fn frame(&mut self, color: Rgb, width: f64, x: f64, y: f64, w: f64, h: f64) {
        let (x, y, w, h) = (n(x), n(y), n(w), n(h));
        let _ = write!(
            self.body,
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"none\" stroke=\"var(--{})\" stroke-width=\"{width}\"/>",
            name(color)
        );
    }

    fn line(&mut self, color: Rgb, width: f64, from: (f64, f64), to: (f64, f64), dash: Option<(f64, f64)>) {
        let dash = dash.map(|(a, b)| format!(" stroke-dasharray=\"{a} {b}\"")).unwrap_or_default();
        let _ = write!(
            self.body,
            "<path d=\"M{} {}L{} {}\" stroke=\"var(--{})\" stroke-width=\"{width}\"{dash}/>",
            n(from.0),
            n(from.1),
            n(to.0),
            n(to.1),
            name(color)
        );
    }

    fn trace(&mut self, color: Rgb, width: f64, clip: [f64; 4], points: &[(f64, f64)]) {
        let mut path = String::new();
        for run in points.split(|(_, y)| y.is_nan()).filter(|r| !r.is_empty()) {
            let (mut last, mut marks) = (String::new(), 0);
            for &(x, y) in run {
                let p = format!("{} {}", n(x), n(y));
                if p != last {
                    path.push(if marks == 0 { 'M' } else { 'L' });
                    path.push_str(&p);
                    marks += 1;
                    last = p;
                }
            }
            // a point alone is a line of no length, which its round ends make a dot
            if marks == 1 {
                path.push_str("h0");
            }
        }
        let [x, y, w, h] = clip.map(n);
        let _ = write!(
            self.body,
            "<svg x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" viewBox=\"{x} {y} {w} {h}\"><path d=\"{path}\" fill=\"none\" stroke=\"var(--{})\" stroke-width=\"{width}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/></svg>",
            name(color)
        );
    }

    fn text(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        self.words(face, size, color, (x, y), text, "");
    }

    fn text_right(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        self.words(face, size, color, (x, y), text, " text-anchor=\"end\"");
    }

    fn tip(&mut self, [x, y, w, h]: [f64; 4], text: &str) {
        let _ = write!(
            self.body,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"transparent\"><title>{}</title></rect>",
            n(x),
            n(y),
            n(w),
            n(h),
            esc(text)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_breaks_at_a_gap_and_a_point_alone_is_a_dot() {
        let mut d = Svg::default();
        let gap = (0.0, f64::NAN);
        d.trace(LINES[0], 1.0, [0.0, 0.0, 9.0, 9.0], &[(1.0, 2.0), (3.04, 4.0), gap, (5.0, 6.0), (5.01, 6.0), gap]);
        assert!(d.body.contains("d=\"M1 2L3 4M5 6h0\"") && d.body.contains("stroke=\"var(--l1)\""), "{}", d.body);
    }

    #[test]
    fn a_name_with_marks_in_it_stays_text() {
        let mut d = Svg::default();
        d.text(Face::Bold, 7.0, INK, 0.0, 0.0, "a<b> & \"c\"");
        d.tip([0.0; 4], "<script>");
        let svg = d.finish(10.0, 5.5, "x\"y");
        assert!(
            svg.contains(">a&lt;b&gt; &amp; &quot;c&quot;</text>") && svg.contains("<title>&lt;script&gt;</title>")
        );
        assert!(svg.starts_with("<svg viewBox=\"0 0 10 5.5\" role=\"img\" aria-label=\"x&quot;y\">"), "{svg}");
    }
}
