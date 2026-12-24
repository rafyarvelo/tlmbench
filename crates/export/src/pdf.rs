//! A small PDF writer: pages of text, rules, filled boxes and lines, with its own fonts embedded. It draws nothing the
//! machine provides, so a document looks and prints the same everywhere, and the same input gives the same bytes.
//!
//! Positions are in points (1/72 inch) from the page's top left corner, y down.

mod font;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

pub(crate) use font::Face;

/// Red, green and blue, 0 to 255.
pub(crate) type Rgb = (u8, u8, u8);

/// A page being drawn.
#[derive(Debug, Default)]
struct Page {
    ops: String,
    /// Boxes that go to a place in the document when clicked.
    links: Vec<([f64; 4], usize)>,
}

/// A place a link or a bookmark goes to: a page and how far down it.
#[derive(Clone, Copy, Debug)]
struct Place {
    page: usize,
    y: f64,
}

#[derive(Debug)]
pub(crate) struct Doc {
    width: f64,
    height: f64,
    pages: Vec<Page>,
    /// The page drawn on.
    at: usize,
    /// The glyphs each face used, and a character each stands for.
    used: [BTreeMap<u16, char>; 2],
    places: Vec<Option<Place>>,
    bookmarks: Vec<(String, usize)>,
}

/// A number as PDF writes it: two decimals at most (a thousandth of an inch), no exponent.
fn n(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn rgb(c: Rgb) -> String {
    let part = |v: u8| {
        let s = format!("{:.3}", v as f64 / 255.0);
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    format!("{} {} {}", part(c.0), part(c.1), part(c.2))
}

/// Text outside a page (a title, a bookmark): UTF-16 in hex.
fn text_string(s: &str) -> String {
    let mut out = String::from("<FEFF");
    for u in s.encode_utf16() {
        write!(out, "{u:04X}").unwrap();
    }
    out + ">"
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(data).expect("writing to memory");
    z.finish().expect("writing to memory")
}

impl Doc {
    pub fn new(width: f64, height: f64) -> Doc {
        Doc {
            width,
            height,
            pages: Vec::new(),
            at: 0,
            used: Default::default(),
            places: Vec::new(),
            bookmarks: Vec::new(),
        }
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    /// A new last page, drawn on from now.
    pub fn add_page(&mut self) {
        self.pages.push(Page::default());
        self.at = self.pages.len() - 1;
    }

    /// Draws on page `k` from now (the headers and footers, once the page count is known).
    pub fn go_to(&mut self, k: usize) {
        self.at = k;
    }

    fn op(&mut self, text: &str) {
        let p = &mut self.pages[self.at].ops;
        p.push_str(text);
        p.push('\n');
    }

    fn up(&self, y: f64) -> f64 {
        self.height - y
    }

    /// `text` with its baseline at `y`, starting at `x`.
    pub fn text(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        if text.is_empty() {
            return;
        }
        let font = face.font();
        let mut hex = String::with_capacity(4 * text.len());
        // a space that only kept a line together is a plain one to whoever searches or copies the text
        for c in text.chars().map(|c| if c == '\u{a0}' { ' ' } else { c }) {
            let g = font.glyph(c);
            self.used[face as usize].entry(g).or_insert(if g == 0 { char::REPLACEMENT_CHARACTER } else { c });
            write!(hex, "{g:04X}").unwrap();
        }
        let y = self.up(y);
        self.op(&format!("BT {} rg /F{} {} Tf {} {} Td <{hex}> Tj ET", rgb(color), face as usize, n(size), n(x), n(y)));
    }

    /// `text` ending at `x`.
    pub fn text_right(&mut self, face: Face, size: f64, color: Rgb, x: f64, y: f64, text: &str) {
        let w = face.font().width(text, size);
        self.text(face, size, color, x - w, y, text);
    }

    /// A filled box.
    pub fn fill(&mut self, color: Rgb, x: f64, y: f64, w: f64, h: f64) {
        let y = self.up(y + h);
        self.op(&format!("{} rg {} {} {} {} re f", rgb(color), n(x), n(y), n(w), n(h)));
    }

    /// A box's outline.
    pub fn frame(&mut self, color: Rgb, width: f64, x: f64, y: f64, w: f64, h: f64) {
        let y = self.up(y + h);
        self.op(&format!("{} RG {} w {} {} {} {} re S", rgb(color), n(width), n(x), n(y), n(w), n(h)));
    }

    /// A straight line; `dash`: its dash and gap lengths.
    pub fn line(&mut self, color: Rgb, width: f64, from: (f64, f64), to: (f64, f64), dash: Option<(f64, f64)>) {
        let (y0, y1) = (self.up(from.1), self.up(to.1));
        let d = dash.map(|(a, b)| format!("[{} {}] 0 d ", n(a), n(b))).unwrap_or_default();
        self.op(&format!(
            "q {d}{} RG {} w {} {} m {} {} l S Q",
            rgb(color),
            n(width),
            n(from.0),
            n(y0),
            n(to.0),
            n(y1)
        ));
    }

    /// A line through `points`, broken where one is NaN, drawn only inside the box `clip` (x, y, width, height). A
    /// point alone between two breaks is a dot.
    pub fn trace(&mut self, color: Rgb, width: f64, clip: [f64; 4], points: &[(f64, f64)]) {
        let [cx, cy, cw, ch] = clip;
        let mut path = format!(
            "q {} {} {} {} re W n 1 J 1 j {} RG {} w\n",
            n(cx),
            n(self.up(cy + ch)),
            n(cw),
            n(ch),
            rgb(color),
            n(width)
        );
        for run in points.split(|(_, y)| y.is_nan()).filter(|r| !r.is_empty()) {
            let mut last = String::new();
            for (k, &(x, y)) in run.iter().enumerate() {
                let p = format!("{} {}", n(x), n(self.up(y)));
                if p != last {
                    path.push_str(&p);
                    path.push_str(if k == 0 { " m\n" } else { " l\n" });
                    last = p;
                } else if k + 1 == run.len() && path.ends_with(" m\n") {
                    path.push_str(&format!("{p} l\n")); // one point: a line of no length, which its round cap draws
                }
            }
            if run.len() == 1 {
                path.push_str(&format!("{last} l\n"));
            }
        }
        self.op(&(path + "S Q"));
    }

    /// A place links and bookmarks can name before it is reached (see [`Doc::arrive`]).
    pub fn place(&mut self) -> usize {
        self.places.push(None);
        self.places.len() - 1
    }

    /// Place `k` is here: `y` down the page drawn on.
    pub fn arrive(&mut self, k: usize, y: f64) {
        self.places[k] = Some(Place { page: self.at, y });
    }

    /// A click in this box goes to place `k`.
    pub fn link(&mut self, k: usize, x: f64, y: f64, w: f64, h: f64) {
        let rect = [x, self.up(y + h), x + w, self.up(y)];
        self.pages[self.at].links.push((rect, k));
    }

    /// An entry in the reader's list of bookmarks.
    pub fn bookmark(&mut self, title: &str, place: usize) {
        self.bookmarks.push((title.to_owned(), place));
    }

    /// The file. `made`: when, as PDF writes a date (`D:20261223235959Z`).
    pub fn finish(self, title: &str, creator: &str, made: &str) -> Vec<u8> {
        let mut f = File::default();
        let (catalog, tree, info) = (f.reserve(), f.reserve(), f.reserve());
        let fonts: Vec<usize> = Face::ALL.iter().map(|&face| f.font(face, &self.used[face as usize])).collect();
        let resources = fonts.iter().enumerate().fold(String::new(), |s, (k, id)| s + &format!("/F{k} {id} 0 R "));
        let ids: Vec<usize> = self.pages.iter().map(|_| f.reserve()).collect();
        let place = |k: usize| {
            let p = self.places[k].unwrap_or(Place { page: 0, y: 0.0 });
            format!("[{} 0 R /XYZ 0 {} null]", ids[p.page], n(self.height - p.y))
        };
        for (page, &id) in self.pages.iter().zip(&ids) {
            let content = f.stream("", page.ops.as_bytes());
            let links: Vec<String> = page
                .links
                .iter()
                .map(|(r, k)| {
                    format!(
                        "<</Type/Annot/Subtype/Link/Border[0 0 0]/Rect[{} {} {} {}]/Dest{}>>",
                        n(r[0]),
                        n(r[1]),
                        n(r[2]),
                        n(r[3]),
                        place(*k)
                    )
                })
                .collect();
            let annots = if links.is_empty() { String::new() } else { format!("/Annots[{}]", links.join(" ")) };
            f.set(id, format!(
                "<</Type/Page/Parent {tree} 0 R/MediaBox[0 0 {} {}]/Resources<</Font<<{resources}>>>>/Contents {content} 0 R{annots}>>",
                n(self.width), n(self.height)
            ));
        }
        let kids = ids.iter().map(|i| format!("{i} 0 R")).collect::<Vec<_>>().join(" ");
        f.set(tree, format!("<</Type/Pages/Count {}/Kids[{kids}]>>", ids.len()));
        let outlines = if self.bookmarks.is_empty() {
            String::new()
        } else {
            let root = f.reserve();
            let marks: Vec<usize> = self.bookmarks.iter().map(|_| f.reserve()).collect();
            for (k, (title, at)) in self.bookmarks.iter().enumerate() {
                let prev = if k > 0 { format!("/Prev {} 0 R", marks[k - 1]) } else { String::new() };
                let next = marks.get(k + 1).map(|m| format!("/Next {m} 0 R")).unwrap_or_default();
                f.set(
                    marks[k],
                    format!("<</Title{}/Parent {root} 0 R/Dest{}{prev}{next}>>", text_string(title), place(*at)),
                );
            }
            f.set(
                root,
                format!(
                    "<</Type/Outlines/Count {}/First {} 0 R/Last {} 0 R>>",
                    marks.len(),
                    marks[0],
                    marks[marks.len() - 1]
                ),
            );
            format!("/Outlines {root} 0 R/PageMode/UseOutlines")
        };
        f.set(
            catalog,
            format!("<</Type/Catalog/Pages {tree} 0 R/Lang(en)/ViewerPreferences<</DisplayDocTitle true>>{outlines}>>"),
        );
        f.set(
            info,
            format!(
                "<</Title{}/Creator{}/Producer{}/CreationDate({made})>>",
                text_string(title),
                text_string(creator),
                text_string(creator)
            ),
        );
        f.write(catalog, info)
    }
}

/// The numbered objects of a PDF file.
#[derive(Debug, Default)]
struct File {
    /// Object `k + 1`.
    objects: Vec<Vec<u8>>,
}

impl File {
    fn reserve(&mut self) -> usize {
        self.objects.push(Vec::new());
        self.objects.len()
    }

    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.objects[id - 1] = body.into();
    }

    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    /// A compressed stream; `more`: other entries of its dictionary.
    fn stream(&mut self, more: &str, data: &[u8]) -> usize {
        let packed = deflate(data);
        let mut body = format!("<</Length {}/Filter/FlateDecode{more}>>\nstream\n", packed.len()).into_bytes();
        body.extend(packed);
        body.extend(b"\nendstream");
        self.add(body)
    }

    /// A face with the glyphs `used`, numbered in the page's text by glyph, with what each stands for so that text can
    /// be searched and copied.
    fn font(&mut self, face: Face, used: &BTreeMap<u16, char>) -> usize {
        let font = face.font();
        let subset = font.subset(&used.keys().copied().collect());
        // a subset's name starts with six letters of its own
        let tag: String = blake3::hash(&subset).as_bytes()[..6].iter().map(|b| (b'A' + b % 26) as char).collect();
        let name = format!("{tag}+{}", font.name);
        let file = self.stream(&format!("/Length1 {}", subset.len()), &subset);
        let [x0, y0, x1, y1] = font.bbox;
        let descriptor = self.add(format!(
            "<</Type/FontDescriptor/FontName/{name}/Flags 32/FontBBox[{x0} {y0} {x1} {y1}]/ItalicAngle 0/Ascent {}/Descent {}/CapHeight 698/StemV {}/FontFile2 {file} 0 R>>",
            font.ascent, font.descent, if face == Face::Bold { 130 } else { 84 }
        ));
        let widths: String = used.keys().map(|&g| format!("{g}[{}]", font.advance(g))).collect();
        let cid = self.add(format!(
            "<</Type/Font/Subtype/CIDFontType2/BaseFont/{name}/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/FontDescriptor {descriptor} 0 R/CIDToGIDMap/Identity/DW 0/W[{widths}]>>"
        ));
        let mut map = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo <</Registry (Adobe) /Ordering (UCS) /Supplement 0>> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let pairs: Vec<(&u16, &char)> = used.iter().collect();
        for some in pairs.chunks(100) {
            writeln!(map, "{} beginbfchar", some.len()).unwrap();
            for (g, c) in some {
                writeln!(map, "<{g:04X}> {}", text_string(&c.to_string()).replace("FEFF", "")).unwrap();
            }
            map.push_str("endbfchar\n");
        }
        map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let unicode = self.stream("", map.as_bytes());
        self.add(format!(
            "<</Type/Font/Subtype/Type0/BaseFont/{name}/Encoding/Identity-H/DescendantFonts[{cid} 0 R]/ToUnicode {unicode} 0 R>>"
        ))
    }

    fn write(self, catalog: usize, info: usize) -> Vec<u8> {
        // the second line tells a program that copies files that this one isn't text
        let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut at = Vec::with_capacity(self.objects.len());
        for (k, body) in self.objects.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n", k + 1).bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let id = blake3::hash(&out).to_hex()[..32].to_uppercase();
        let start = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
        for a in &at {
            out.extend(format!("{a:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<</Size {}/Root {catalog} 0 R/Info {info} 0 R/ID[<{id}><{id}>]>>\nstartxref\n{start}\n%%EOF\n",
                at.len() + 1
            )
            .bytes(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_with_a_gap_on_each_side_is_drawn_and_a_gap_breaks_the_line() {
        let drawn = |points: &[(f64, f64)]| {
            let mut d = Doc::new(100.0, 100.0);
            d.add_page();
            d.trace((0, 0, 0), 1.0, [0.0, 0.0, 100.0, 100.0], points);
            let ops = &d.pages[0].ops;
            ops.lines().filter(|l| l.ends_with(" m") || l.ends_with(" l")).map(str::to_owned).collect::<Vec<_>>()
        };
        let gap = (0.0, f64::NAN);
        // a line of no length, which its round ends make a dot; several samples in one place are one too
        assert_eq!(drawn(&[gap, (10.0, 20.0), gap]), ["10 80 m", "10 80 l"]);
        assert_eq!(drawn(&[(10.0, 20.0), (10.0, 20.0), (10.0, 20.0)]), ["10 80 m", "10 80 l"]);
        assert_eq!(
            drawn(&[(1.0, 2.0), (3.0, 4.0), gap, (5.0, 6.0), (7.0, 8.0)]),
            ["1 98 m", "3 96 l", "5 94 m", "7 92 l"]
        );
        assert!(drawn(&[gap, gap]).is_empty());
    }
}
