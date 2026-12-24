//! The report's fonts: IBM Plex Sans Regular and SemiBold as IBM ships them (WOFF 1), unpacked here, measured, and
//! embedded in each PDF with only the glyphs it uses, so a report looks the same on a machine without the font.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::OnceLock;

/// The fonts a page can set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Face {
    Regular,
    Bold,
}

impl Face {
    pub const ALL: [Face; 2] = [Face::Regular, Face::Bold];

    pub fn font(self) -> &'static Font {
        static FONTS: [OnceLock<Font>; 2] = [OnceLock::new(), OnceLock::new()];
        let (woff, name): (&[u8], _) = match self {
            Face::Regular => (include_bytes!("../../fonts/IBMPlexSans-Regular.woff"), "IBMPlexSans"),
            Face::Bold => (include_bytes!("../../fonts/IBMPlexSans-SemiBold.woff"), "IBMPlexSans-SemiBold"),
        };
        FONTS[self as usize].get_or_init(|| Font::read(woff, name).expect("the bundled font reads"))
    }
}

/// A TrueType font, read as far as setting text needs.
#[derive(Debug)]
pub(crate) struct Font {
    pub name: &'static str,
    tables: BTreeMap<[u8; 4], Vec<u8>>,
    /// Character → glyph.
    cmap: BTreeMap<u32, u16>,
    /// Each glyph's advance, in thousandths of the size (the font has 1000 units per em).
    widths: Vec<u16>,
    /// Where each glyph's outline starts in `glyf`, and where the last ends.
    loca: Vec<usize>,
    pub ascent: i16,
    pub descent: i16,
    pub bbox: [i16; 4],
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

impl Font {
    fn read(woff: &[u8], name: &'static str) -> Option<Font> {
        let mut tables = BTreeMap::new();
        // WOFF 1: a 44-byte header, then per table its tag, offset, packed and full length and checksum
        for k in 0..u16_at(woff, 12)? as usize {
            let at = 44 + 20 * k;
            let tag: [u8; 4] = woff.get(at..at + 4)?.try_into().ok()?;
            let (from, packed, full) = (u32_at(woff, at + 4)?, u32_at(woff, at + 8)?, u32_at(woff, at + 12)?);
            let data = woff.get(from..from + packed)?;
            let table = if packed < full {
                let mut out = Vec::with_capacity(full);
                flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).ok()?;
                out
            } else {
                data.to_vec()
            };
            tables.insert(tag, table);
        }
        let (head, hhea, maxp) = (tables.get(b"head")?, tables.get(b"hhea")?, tables.get(b"maxp")?);
        if u16_at(head, 18)? != 1000 {
            return None;
        }
        let glyphs = u16_at(maxp, 4)? as usize;
        let (hmtx, long) = (tables.get(b"hmtx")?, u16_at(hhea, 34)? as usize);
        let widths = (0..glyphs).map(|g| u16_at(hmtx, 4 * g.min(long - 1))).collect::<Option<Vec<_>>>()?;
        let loca = tables.get(b"loca")?;
        let wide = u16_at(head, 50)? == 1;
        let loca = (0..=glyphs)
            .map(|g| if wide { u32_at(loca, 4 * g) } else { u16_at(loca, 2 * g).map(|v| 2 * v as usize) })
            .collect::<Option<Vec<_>>>()?;
        Some(Font {
            name,
            cmap: read_cmap(tables.get(b"cmap")?)?,
            widths,
            loca,
            ascent: i16_at(hhea, 4)?,
            descent: i16_at(hhea, 6)?,
            bbox: [i16_at(head, 36)?, i16_at(head, 38)?, i16_at(head, 40)?, i16_at(head, 42)?],
            tables,
        })
    }

    /// The glyph for `c`: the font's box for a character it doesn't have.
    pub fn glyph(&self, c: char) -> u16 {
        self.cmap.get(&(c as u32)).copied().unwrap_or(0)
    }

    pub fn advance(&self, glyph: u16) -> u16 {
        self.widths.get(glyph as usize).copied().unwrap_or(0)
    }

    /// How wide `text` is at `size` points.
    pub fn width(&self, text: &str, size: f64) -> f64 {
        text.chars().map(|c| self.advance(self.glyph(c)) as f64).sum::<f64>() * size / 1000.0
    }

    fn outline(&self, glyph: u16) -> &[u8] {
        let g = glyph as usize;
        match (self.loca.get(g), self.loca.get(g + 1)) {
            (Some(&a), Some(&b)) => self.tables[b"glyf"].get(a..b).unwrap_or(&[]),
            _ => &[],
        }
    }

    /// The glyphs an accented glyph is made of.
    fn parts(&self, glyph: u16) -> Vec<u16> {
        made_of(self.outline(glyph))
    }

    /// A TrueType file with the outlines of `used` only (and what they are made of). Glyph numbers stay as they are.
    pub fn subset(&self, used: &BTreeSet<u16>) -> Vec<u8> {
        let mut keep: BTreeSet<u16> = BTreeSet::from([0]);
        let mut todo: Vec<u16> = used.iter().copied().collect();
        while let Some(g) = todo.pop() {
            if keep.insert(g) {
                todo.extend(self.parts(g));
            }
        }
        // nothing past the last glyph kept is written, which leaves most of the table out
        let glyphs = keep.last().map_or(1, |g| *g as usize + 1);
        let (mut glyf, mut loca) = (Vec::new(), Vec::new());
        for g in 0..glyphs {
            loca.extend((glyf.len() as u32).to_be_bytes());
            if keep.contains(&(g as u16)) {
                glyf.extend(self.outline(g as u16));
                glyf.resize(glyf.len().next_multiple_of(4), 0);
            }
        }
        loca.extend((glyf.len() as u32).to_be_bytes());
        let mut hmtx = Vec::new();
        let old = &self.tables[b"hmtx"];
        let long = u16_at(&self.tables[b"hhea"], 34).unwrap_or(1) as usize;
        for g in 0..glyphs {
            let bearing = if g < long { 4 * g + 2 } else { 4 * long + 2 * (g - long) };
            hmtx.extend(self.advance(g as u16).to_be_bytes());
            hmtx.extend(u16_at(old, bearing).unwrap_or(0).to_be_bytes());
        }
        let patched = |tag: &[u8; 4], at: usize, v: u16| {
            let mut t = self.tables[tag].clone();
            t[at..at + 2].copy_from_slice(&v.to_be_bytes());
            t
        };
        let mut head = patched(b"head", 50, 1);
        head[8..12].fill(0); // the whole file's checksum, which a PDF reader doesn't use
        let mut out: Vec<([u8; 4], Vec<u8>)> = vec![
            (*b"glyf", glyf),
            (*b"head", head),
            (*b"hhea", patched(b"hhea", 34, glyphs as u16)),
            (*b"hmtx", hmtx),
            (*b"loca", loca),
            (*b"maxp", patched(b"maxp", 4, glyphs as u16)),
        ];
        // the hinting programs the outlines call
        for tag in [b"cvt ", b"fpgm", b"prep"] {
            if let Some(t) = self.tables.get(tag) {
                out.push((*tag, t.clone()));
            }
        }
        out.sort_by_key(|(tag, _)| *tag);
        sfnt(&out)
    }
}

/// A TrueType file of `tables` (sorted by tag).
fn sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let n = tables.len() as u16;
    let log = n.ilog2() as u16;
    let mut out = vec![0, 1, 0, 0];
    for v in [n, 16 << log, log, 16 * n - (16 << log)] {
        out.extend(v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    for (tag, t) in tables {
        let sum = t.chunks(4).fold(0u32, |a, w| {
            let mut b = [0; 4];
            b[..w.len()].copy_from_slice(w);
            a.wrapping_add(u32::from_be_bytes(b))
        });
        out.extend(tag);
        for v in [sum, at as u32, t.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += t.len().next_multiple_of(4);
    }
    for (_, t) in tables {
        out.extend(t);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    out
}

/// The glyphs a composite outline is made of (none for one with its own contours).
fn made_of(b: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    if i16_at(b, 0).is_none_or(|contours| contours >= 0) {
        return out;
    }
    let mut at = 10;
    while let (Some(flags), Some(part)) = (u16_at(b, at), u16_at(b, at + 2)) {
        out.push(part);
        // the arguments are bytes or words, then a scale: one, two or four numbers
        at += 4 + if flags & 1 != 0 { 4 } else { 2 };
        at += if flags & 0x08 != 0 {
            2
        } else if flags & 0x40 != 0 {
            4
        } else if flags & 0x80 != 0 {
            8
        } else {
            0
        };
        if flags & 0x20 == 0 {
            break;
        }
    }
    out
}

/// The Unicode map (format 4: the characters up to U+FFFF).
fn read_cmap(t: &[u8]) -> Option<BTreeMap<u32, u16>> {
    let sub = (0..u16_at(t, 2)? as usize)
        .filter(|k| matches!((u16_at(t, 4 + 8 * k), u16_at(t, 6 + 8 * k)), (Some(0), _) | (Some(3), Some(1))))
        .filter_map(|k| u32_at(t, 8 + 8 * k))
        .find(|&at| u16_at(t, at) == Some(4))?;
    let t = t.get(sub..)?;
    let segs = u16_at(t, 6)? as usize / 2;
    let (ends, starts) = (14, 16 + 2 * segs);
    let (deltas, ranges) = (starts + 2 * segs, starts + 4 * segs);
    let mut map = BTreeMap::new();
    for s in 0..segs {
        let (a, b) = (u16_at(t, starts + 2 * s)?, u16_at(t, ends + 2 * s)?);
        let (delta, range) = (u16_at(t, deltas + 2 * s)?, u16_at(t, ranges + 2 * s)? as usize);
        for c in a..=b {
            let g = if range == 0 {
                c.wrapping_add(delta)
            } else {
                match u16_at(t, ranges + 2 * s + range + 2 * (c - a) as usize) {
                    Some(g) if g != 0 => g.wrapping_add(delta),
                    _ => 0,
                }
            };
            if g != 0 && c != 0xffff {
                map.insert(c as u32, g);
            }
            if c == u16::MAX {
                break;
            }
        }
    }
    Some(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_fonts_read_and_have_what_a_report_writes() {
        for face in Face::ALL {
            let f = face.font();
            for c in "AZaz09 ·×–−→≤≥≠°µΩ²√Δ✓é…".chars() {
                assert_ne!(f.glyph(c), 0, "{} has no {c}", f.name);
            }
            // digits are one width, so numbers line up in a column
            assert!("0123456789".chars().all(|c| f.advance(f.glyph(c)) == 600));
            assert_eq!(f.width("00", 10.0), 12.0);
            assert_eq!(f.glyph('漢'), 0);
        }
    }

    #[test]
    fn a_subset_keeps_the_glyphs_used_and_their_parts() {
        let f = Face::Regular.font();
        let e = f.glyph('é');
        let parts = f.parts(e);
        assert!(parts.len() >= 2, "é is made of e and an accent: {parts:?}");
        let used = BTreeSet::from([e]);
        let sub = f.subset(&used);
        assert_eq!(&sub[..4], &[0, 1, 0, 0]);
        assert!(sub.len() < 40_000, "{} bytes", sub.len());
        // read back: the tables where the directory says, é's own outline whole
        let table = |tag: &[u8; 4]| {
            let k = (0..u16_at(&sub, 4).unwrap() as usize).find(|k| &sub[12 + 16 * k..][..4] == tag).unwrap();
            let (at, len) = (u32_at(&sub, 12 + 16 * k + 8).unwrap(), u32_at(&sub, 12 + 16 * k + 12).unwrap());
            &sub[at..at + len]
        };
        let (glyf, loca) = (table(b"glyf"), table(b"loca"));
        for g in parts.iter().chain([&e]) {
            let (a, b) = (u32_at(loca, 4 * *g as usize).unwrap(), u32_at(loca, 4 * *g as usize + 4).unwrap());
            assert!(glyf[a..b].starts_with(f.outline(*g)) && b > a);
        }
        // a glyph not used has no outline
        let z = f.glyph('A') as usize;
        assert_eq!(u32_at(loca, 4 * z), u32_at(loca, 4 * z + 4));
    }

    #[test]
    fn the_parts_of_a_glyph_are_found_past_every_kind_of_placement() {
        let words = |w: &[u16]| w.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let more = 0x20;
        // minus one contour and a box, then per part its flags, its glyph, its offsets (one word as bytes, two as
        // words) and a scale of one, two or four numbers
        let b = words(&[
            0xffff,
            0,
            0,
            0,
            0, //
            more | 0x08,
            11,
            0,
            9, //
            more | 0x40 | 1,
            12,
            0,
            0,
            9,
            9, //
            more | 0x80,
            13,
            0,
            9,
            9,
            9,
            9, //
            0,
            14,
            0, //
            0,
            99,
            0, // past the last part
        ]);
        assert_eq!(made_of(&b), [11, 12, 13, 14]);
        // an outline of its own, and one cut short
        assert!(made_of(&words(&[2, 0, 0, 0, 0, 0, 7])).is_empty() && made_of(&[]).is_empty());
        let f = Face::Regular.font();
        assert!(f.outline(u16::MAX).is_empty() && f.advance(u16::MAX) == 0);
    }

    #[test]
    fn a_character_map_reads_ranges_with_their_own_glyph_list() {
        let words = |w: &[u16]| w.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        // one table (Unicode) at byte 12: format 4, two segments: A to C through a list that has no B, and the end mark
        let t = words(&[0, 1, 0, 3, 0, 12, 4, 0, 0, 4, 0, 0, 0, 67, 0xffff, 0, 65, 0xffff, 0, 1, 4, 0, 5, 0, 6]);
        assert_eq!(read_cmap(&t), Some(BTreeMap::from([(65, 5), (67, 6)])));
        assert_eq!(read_cmap(&words(&[0, 1, 1, 0, 0, 12, 4])), None);
    }
}
