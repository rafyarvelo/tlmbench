//! The PDF's pages, and what both formats share: the words, the result, and how a chart is drawn.

use tlmbench_core::Timestamp;
use tlmbench_core::datetime::{RELATIVE_BEFORE, format_duration, format_time, format_utc};
use tlmbench_store::checks::{Check, CheckSet, Kind, Outcome, Severity, Span, Verdict, num};

use super::canvas::Canvas;
use super::plots::{Chart, Line, Strip};
use super::{About, FileData, Options, counted};
use crate::pdf::{Doc, Face, Rgb};

const NS_PER_S: i64 = 1_000_000_000;
pub(super) const INK: Rgb = (20, 26, 34);
pub(super) const MUTED: Rgb = (86, 97, 111);
pub(super) const RULE: Rgb = (211, 218, 227);
pub(super) const GRID: Rgb = (231, 235, 240);
pub(super) const BAND: Rgb = (252, 222, 222);
pub(super) const LIMIT: Rgb = (192, 40, 58);
/// The app's first, second and sixth trace colours on white: the three of them that stay apart for every kind of colour
/// vision.
pub(super) const LINES: [Rgb; 3] = [(10, 120, 186), (179, 106, 0), (180, 51, 127)];

const MARGIN: f64 = 45.0;
const TOP: f64 = 62.0;
const FOOT: f64 = 46.0;
/// Sizes of type, in points.
const BODY: f64 = 8.5;
const SMALL: f64 = 7.0;
/// Baseline to baseline of body text.
const LEAD: f64 = 11.0;

/// A verdict's ink and the tint behind it.
fn colors(v: Verdict) -> (Rgb, Rgb) {
    match v {
        Verdict::Fail => ((176, 28, 46), (253, 228, 228)),
        Verdict::Warn => ((138, 80, 0), (255, 241, 207)),
        Verdict::Pass => ((20, 107, 72), (222, 244, 231)),
        Verdict::Mark => ((10, 95, 150), (224, 238, 248)),
        _ => (MUTED, (238, 241, 245)),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Text

/// `text` in lines at most `width` wide, broken at spaces, else after a separator in a long name, else anywhere.
fn wrap(face: Face, size: f64, text: &str, width: f64) -> Vec<String> {
    let font = face.font();
    let fits = |s: &str| font.width(s, size) <= width;
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    // a dot between two facts stays at the end of a line, never at the start of the next
    let text = text.replace(" · ", "\u{a0}· ");
    for word in text.split([' ', '\n', '\t']).filter(|w| !w.is_empty()) {
        let joined = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
        if fits(&joined) {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            out.push(std::mem::take(&mut line));
        }
        let mut rest = word;
        while !fits(rest) {
            let mut end = 0;
            let mut after = 0;
            for (k, c) in rest.char_indices() {
                let next = k + c.len_utf8();
                if !fits(&rest[..next]) && end > 0 {
                    break;
                }
                end = next;
                if matches!(c, '/' | '_' | '-' | '.' | ',' | '(' | ')') {
                    after = next;
                }
            }
            let cut = if after > 0 && after < rest.len() { after } else { end };
            out.push(rest[..cut].to_owned());
            rest = &rest[cut..];
        }
        line = rest.to_owned();
    }
    if !line.is_empty() || out.is_empty() {
        out.push(line);
    }
    out
}

/// `text`, with its middle left out when it is wider than `width`.
fn shorten(face: Face, size: f64, text: &str, width: f64) -> String {
    let font = face.font();
    if font.width(text, size) <= width {
        return text.to_owned();
    }
    let c: Vec<char> = text.chars().collect();
    let cut = |keep: usize| {
        let head = keep.div_ceil(2);
        format!("{}…{}", c[..head].iter().collect::<String>(), c[c.len() - (keep - head)..].iter().collect::<String>())
    };
    (0..c.len()).rev().map(cut).find(|s| font.width(s, size) <= width).unwrap_or_else(|| "…".into())
}

pub(super) fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {one}s", thousands(n)) }
}

/// "4,218,113"
pub(super) fn thousands(n: usize) -> String {
    let s = n.to_string();
    let first = (s.len() - 1) % 3 + 1;
    let mut out = s[..first].to_owned();
    for k in (first..s.len()).step_by(3) {
        out.push(',');
        out.push_str(&s[k..k + 3]);
    }
    out
}

fn is_date(t: Timestamp) -> bool {
    t.abs() >= RELATIVE_BEFORE
}

/// "2026-10-12 14:03:11" (UTC, to the second)
pub(super) fn date(t: Timestamp) -> String {
    format_utc(t.div_euclid(NS_PER_S) * NS_PER_S).replace('T', " ").replace('Z', "")
}

/// When a recording runs: "2026-10-12 14:03:11 to 15:20:44 UTC (01:17:33)", "0 s to 00:01:00".
fn span_text(a: Timestamp, b: Timestamp) -> String {
    if is_date(a) {
        let (from, to) = (date(a), date(b));
        let to = if from[..10] == to[..10] { &to[11..] } else { &to };
        format!("{from} to {to} UTC ({})", format_duration(b.saturating_sub(a)))
    } else if a == 0 {
        format!("0 s to {}", format_duration(b))
    } else {
        format!("{} to {} ({})", format_time(a), format_time(b), format_duration(b.saturating_sub(a)))
    }
}

/// A moment in a recording that starts at `start`: the clock when it is a date ("16:35:05.1", in UTC as the time span
/// says, with the day when it isn't the first), else the time from the start.
pub(super) fn moment(t: Timestamp, start: Timestamp) -> String {
    if !is_date(t) {
        return format_time(t);
    }
    let ms = t.div_euclid(1_000_000) * 1_000_000;
    let text = format_utc(ms).replace('Z', "");
    let (day, clock) = text.split_once('T').unwrap_or(("", &text));
    let clock = if clock.contains('.') { clock.trim_end_matches('0') } else { clock };
    if day == &date(start)[..10] { clock.to_owned() } else { format!("{day} {clock}") }
}

/// A result's facts, in a recording that starts at `start`. `index`: it has no times, so its moments are sample numbers,
/// as its charts' axis counts them.
pub(super) fn details(o: &Outcome, start: Timestamp, index: bool) -> String {
    if o.verdict == Verdict::Mark && o.count == 0 {
        return "none".into();
    }
    let parts = if index {
        o.details(&|t| format!("sample {}", sample(t)), &|d| plural(sample(d) as usize, "sample"))
    } else {
        o.details(&|t| moment(t, start), &format_duration)
    };
    parts.join(" · ")
}

/// The sample a time stands for in a recording without times: one a second, from 0.
fn sample(t: Timestamp) -> i64 {
    t.div_euclid(NS_PER_S)
}

pub(super) fn about_span(a: &About) -> String {
    match a.span {
        _ if a.index => format!("{}, no times", plural(a.samples, "sample")),
        Some((t0, t1)) => span_text(t0, t1),
        None => "no samples".into(),
    }
}

pub(super) fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{:.1} KB", b / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b / 1e6),
        _ => format!("{:.2} GB", b / 1e9),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Flow

/// The page being filled, from the top down.
struct Flow {
    doc: Doc,
    y: f64,
    /// What the head of a new page says: the report's subject or the file, and its time span.
    head: (String, String),
    /// Each page's.
    heads: Vec<(String, String)>,
}

/// One piece of a table.
struct Cell {
    lines: Vec<(Face, f64, Rgb, String)>,
    tint: Option<Rgb>,
    link: Option<usize>,
}

impl Cell {
    fn new(col: &Col, text: &str) -> Cell {
        Cell::styled(col, Face::Regular, BODY, INK, text)
    }

    fn styled(col: &Col, face: Face, size: f64, color: Rgb, text: &str) -> Cell {
        let lines = if text.is_empty() { Vec::new() } else { wrap(face, size, text, col.width - 2.0 * PAD) };
        Cell { lines: lines.into_iter().map(|l| (face, size, color, l)).collect(), tint: None, link: None }
    }

    fn verdict(col: &Col, v: Verdict, text: &str) -> Cell {
        let (ink, tint) = colors(v);
        let mut c = Cell::styled(col, Face::Bold, BODY, ink, text);
        c.tint = Some(tint);
        c
    }

    /// More text under what is there, smaller and grey.
    fn under(mut self, col: &Col, text: &str) -> Cell {
        self.lines.extend(Cell::styled(col, Face::Regular, SMALL, MUTED, text).lines);
        self
    }

    fn height(&self) -> f64 {
        self.lines.iter().map(Cell::lead).sum::<f64>() + AIR
    }

    /// Baseline to baseline of one of its lines.
    fn lead(l: &(Face, f64, Rgb, String)) -> f64 {
        if l.1 < BODY { LEAD - 1.5 } else { LEAD }
    }

    /// Its lines that fit in `room`, at least one; the rest stay.
    fn take(&mut self, room: f64) -> Cell {
        let mut h = AIR;
        let fit = self.lines.iter().take_while(|l| {
            h += Cell::lead(l);
            h <= room
        });
        let n = fit.count().max(1).min(self.lines.len());
        Cell { lines: self.lines.drain(..n).collect(), tint: self.tint, link: self.link }
    }
}

struct Col {
    head: String,
    width: f64,
}

const PAD: f64 = 4.0;
/// Over and under a cell's lines, together.
const AIR: f64 = 5.0;

fn cols(parts: &[(&str, f64)], width: f64) -> Vec<Col> {
    let all: f64 = parts.iter().map(|p| p.1).sum();
    parts.iter().map(|&(h, w)| Col { head: h.into(), width: w * width / all }).collect()
}

impl Flow {
    fn width(&self) -> f64 {
        self.doc.width() - 2.0 * MARGIN
    }

    fn bottom(&self) -> f64 {
        self.doc.height() - FOOT
    }

    fn new_page(&mut self) {
        self.doc.add_page();
        self.heads.push(self.head.clone());
        self.y = TOP;
    }

    /// Starts a new page unless `h` fits on this one.
    fn need(&mut self, h: f64) {
        if self.y + h > self.bottom() && self.y > TOP {
            self.new_page();
        }
    }

    fn heading(&mut self, text: &str) {
        self.text(Face::Bold, 11.0, INK, text, 15.0);
    }

    /// A paragraph, `lead` from line to line.
    fn text(&mut self, face: Face, size: f64, color: Rgb, text: &str, lead: f64) {
        for l in wrap(face, size, text, self.width()) {
            self.need(lead);
            self.y += lead;
            self.doc.text(face, size, color, MARGIN, self.y - 0.25 * lead, &l);
        }
    }

    /// A row's line of facts: a grey name and what it is.
    fn fact(&mut self, name: &str, text: &str) {
        const NAMES: f64 = 78.0;
        for (k, l) in wrap(Face::Regular, BODY, text, self.width() - NAMES).into_iter().enumerate() {
            self.need(LEAD + 1.0);
            self.y += LEAD + 1.0;
            if k == 0 {
                self.doc.text(Face::Regular, BODY, MUTED, MARGIN, self.y - 3.0, name);
            }
            self.doc.text(Face::Regular, BODY, INK, MARGIN + NAMES, self.y - 3.0, &l);
        }
    }

    fn table(&mut self, cols: &[Col], rows: Vec<Vec<Cell>>) {
        let heads: Vec<Cell> = cols.iter().map(|c| Cell::styled(c, Face::Bold, SMALL, MUTED, &c.head)).collect();
        let head_h = heads.iter().map(Cell::height).fold(0.0, f64::max);
        let height = |r: &[Cell]| r.iter().map(Cell::height).fold(0.0, f64::max);
        // the head stays with the first row
        self.need(head_h + rows.first().map_or(0.0, |r| height(r)));
        self.row(cols, &heads, head_h, MUTED);
        for mut r in rows {
            if self.y + height(&r) > self.bottom() && self.y > TOP + head_h {
                self.new_page();
                self.row(cols, &heads, head_h, MUTED);
            }
            // one that is taller than a page goes on over the next
            while self.y + height(&r) > self.bottom() {
                let room = self.bottom() - self.y;
                let part: Vec<Cell> = r.iter_mut().map(|c| c.take(room)).collect();
                self.row(cols, &part, height(&part), RULE);
                self.new_page();
                self.row(cols, &heads, head_h, MUTED);
            }
            self.row(cols, &r, height(&r), RULE);
        }
    }

    fn row(&mut self, cols: &[Col], cells: &[Cell], h: f64, rule: Rgb) {
        let mut x = MARGIN;
        for (col, c) in cols.iter().zip(cells) {
            if let Some(t) = c.tint {
                self.doc.fill(t, x, self.y, col.width, h);
            }
            let mut y = self.y + 2.5;
            for (face, size, color, text) in &c.lines {
                y += if *size < BODY { LEAD - 1.5 } else { LEAD };
                self.doc.text(*face, *size, *color, x + PAD, y - 2.7, text);
            }
            if let Some(k) = c.link {
                self.doc.link(k, x, self.y, col.width, h);
            }
            x += col.width;
        }
        self.y += h;
        self.doc.line(rule, 0.5, (MARGIN, self.y), (MARGIN + cols.iter().map(|c| c.width).sum::<f64>(), self.y), None);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The report

/// A file's result: the worst of its sets', an error when it couldn't be read, None when no set is for it.
pub(super) fn file_verdict(f: &FileData<'_>) -> Option<Verdict> {
    if f.res.error.is_some() {
        return Some(Verdict::Err);
    }
    f.res.sets.iter().map(|(_, r)| r.rollup.verdict).max_by_key(|v| v.rank())
}

/// The report's result in words, its verdict's colours, and what it counts. "Passed" only when every check that counts
/// ran: one that couldn't run is said here, not only in its row, and so is what the run left out ([`left_out`]).
pub(super) fn result(files: &[FileData<'_>], opts: &Options) -> (Verdict, &'static str, String) {
    let all: Vec<Verdict> = files.iter().flat_map(|f| counted(&f.res)).collect();
    let n = |v: Verdict| all.iter().filter(|x| **x == v).count();
    let unread = files.iter().filter(|f| f.res.error.is_some()).count();
    let (pass, fail, warn, cant) =
        (n(Verdict::Pass), n(Verdict::Fail), n(Verdict::Warn), n(Verdict::Cant) + n(Verdict::Err));
    let (v, word) = if fail > 0 {
        (Verdict::Fail, "Failed")
    } else if cant + unread + opts.unreached + opts.gone.len() > 0 {
        (Verdict::Cant, "Not complete")
    } else if warn > 0 {
        (Verdict::Warn, "Passed with warnings")
    } else if pass > 0 {
        (Verdict::Pass, "Passed")
    } else {
        (Verdict::Na, "Nothing was checked")
    };
    let mut parts = Vec::new();
    if files.len() > 1 {
        let bad = files.iter().filter(|f| file_verdict(f) == Some(Verdict::Fail)).count();
        if bad > 0 {
            parts.push(format!("{} of {} files failed", thousands(bad), thousands(files.len())));
        }
    }
    let ran = pass + fail + warn + cant;
    if ran > 0 {
        parts.push(format!("{} of {} checks passed", thousands(pass), thousands(ran)));
    }
    for (n, what) in [(fail, "failed"), (cant, "couldn't run")] {
        if n > 0 {
            parts.push(format!("{} {what}", thousands(n)));
        }
    }
    if warn > 0 {
        parts.push(plural(warn, "warning"));
    }
    if unread > 0 {
        parts.push(format!("{} couldn't be read", plural(unread, "file")));
    }
    (v, word, parts.join(" · "))
}

/// "sample 3", "samples 3 to 6": a violation in a recording without times ends at the sample after it, an event at its
/// last.
fn samples_of(r: &Span, event: bool) -> String {
    let a = sample(r.start);
    let b = (sample(r.end) - i64::from(!event)).max(a);
    if a == b { format!("sample {a}") } else { format!("samples {a} to {b}") }
}

/// What the run left out, a line for each: the files a stopped run never got to, and sets that have gone since.
pub(super) fn left_out(files: &[FileData<'_>], opts: &Options) -> Vec<String> {
    let mut lines = Vec::new();
    if opts.unreached > 0 {
        let (n, all) = (opts.unreached, files.len() + opts.unreached);
        let verb = if n == 1 { "wasn't" } else { "weren't" };
        lines.push(format!("The run was stopped: {} of {} files {verb} checked.", thousands(n), thousands(all)));
    }
    if !opts.gone.is_empty() {
        let which = if opts.gone.len() == 1 { "The set was" } else { "These sets were" };
        lines.push(format!("Not in this report: {}. {which} renamed or deleted after the run.", opts.gone.join(", ")));
    }
    lines
}

/// What a report is of: its file by name, else the folder.
pub(super) fn subject(files: &[FileData<'_>], folder: &str) -> String {
    match (files, folder) {
        ([one], _) => one.name.clone(),
        (_, "") => plural(files.len(), "file"),
        _ => folder.to_owned(),
    }
}

/// The whole report's span: its file's, or from the first recording's start to the last one's end when they are dates.
pub(super) fn whole_span(files: &[FileData<'_>]) -> Option<String> {
    if let [one] = files {
        return one.about.as_ref().map(about_span);
    }
    let spans: Vec<(i64, i64)> =
        files.iter().filter_map(|f| f.about.as_ref()).filter(|a| !a.index).filter_map(|a| a.span).collect();
    let (a, b) = (spans.iter().map(|s| s.0).min()?, spans.iter().map(|s| s.1).max()?);
    spans.iter().all(|s| is_date(s.0)).then(|| format!("{} to {} UTC", date(a), date(b)))
}

/// Every set in the report, once by name.
pub(super) fn sets_of<'a>(files: &[FileData<'a>]) -> Vec<&'a CheckSet> {
    let mut sets: Vec<&CheckSet> = Vec::new();
    for (s, _) in files.iter().flat_map(|f| f.res.sets) {
        if !sets.iter().any(|x| x.name == s.name) {
            sets.push(s);
        }
    }
    sets
}

/// "CSV, 4.0 MB, 24,000 samples, 28 channels"
pub(super) fn what_file(a: &About) -> String {
    let (samples, channels) = (plural(a.samples, "sample"), plural(a.channels, "channel"));
    format!("{}, {}, {samples}, {channels}", a.format, size_text(a.bytes))
}

/// The files with no results, in a line; empty when there are none.
pub(super) fn not_checked(files: &[FileData<'_>], opts: &Options) -> String {
    let other: Vec<&str> =
        files.iter().filter(|d| d.res.error.is_none() && d.res.sets.is_empty()).map(|d| d.name.as_str()).collect();
    if other.is_empty() {
        return String::new();
    }
    // (with a set gone, whether it was for them isn't known)
    let why = if opts.gone.is_empty() { ", since no set is for them" } else { "" };
    format!("Not checked{why} ({}): {}", other.len(), other.join(", "))
}

/// The groups of the set called `name`, in the order its checks have them: every file's, since two folders can each have
/// a set of one name.
pub(super) fn groups_of<'a>(files: &[FileData<'a>], name: &str) -> Vec<&'a str> {
    let mut groups: Vec<&str> = Vec::new();
    for k in versions(files, name).into_iter().flat_map(|s| &s.checks) {
        if !groups.contains(&k.group.as_str()) {
            groups.push(&k.group);
        }
    }
    groups
}

/// The different sets of one name in the report: one, unless two folders have their own.
pub(super) fn versions<'a>(files: &[FileData<'a>], name: &str) -> Vec<&'a CheckSet> {
    let mut sets: Vec<&CheckSet> = Vec::new();
    for (s, _) in files.iter().flat_map(|f| f.res.sets) {
        if s.name == name && !sets.iter().any(|x| x.checks == s.checks) {
            sets.push(s);
        }
    }
    sets
}

/// The report as a PDF, and its page count. `folder`: the name of the folder the files are in.
pub(crate) fn draw(files: &[FileData<'_>], folder: &str, opts: &Options) -> (Vec<u8>, usize) {
    let (w, h) = opts.paper.points();
    let one = files.len() == 1;
    let subject = subject(files, folder);
    let whole = whole_span(files);
    let head = (subject.clone(), whole.clone().unwrap_or_default());
    let mut f = Flow { doc: Doc::new(w, h), y: 0.0, head, heads: Vec::new() };
    f.new_page();

    // the first page: what this is, the result, the facts
    f.y = TOP - 14.0;
    f.text(Face::Bold, 20.0, INK, "Check report", 26.0);
    f.text(Face::Regular, 12.0, MUTED, &subject, 16.0);
    f.y += 8.0;
    let (v, word, counts) = result(files, opts);
    let (ink, tint) = colors(v);
    f.doc.fill(tint, MARGIN, f.y, f.width(), 28.0);
    f.doc.fill(ink, MARGIN, f.y, 3.0, 28.0);
    f.doc.text(Face::Bold, 13.0, ink, MARGIN + 12.0, f.y + 18.5, word);
    let at = MARGIN + 12.0 + Face::Bold.font().width(word, 13.0) + 12.0;
    let room = MARGIN + f.width() - 8.0 - at;
    f.doc.text(Face::Regular, 9.0, INK, at, f.y + 18.0, &shorten(Face::Regular, 9.0, &counts, room));
    f.y += 34.0;
    for l in left_out(files, opts) {
        f.text(Face::Bold, 9.0, INK, &l, 12.0);
    }
    let sets = sets_of(files);
    if one {
        if !folder.is_empty() {
            f.fact("Folder", folder);
        }
        facts(&mut f, &files[0]);
    } else {
        f.fact("Files", &thousands(files.len()));
        if let Some(t) = &whole {
            f.fact("Time span", t);
        }
    }
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    f.fact(if names.len() == 1 { "Check set" } else { "Check sets" }, &names.join(", "));
    f.fact("Report made", &format!("{} UTC by {}", date(opts.made), opts.by));

    let places: Vec<usize> = files.iter().map(|_| f.doc.place()).collect();
    if one {
        f.doc.arrive(places[0], 0.0);
        file_tables(&mut f, &files[0], true);
        sign(&mut f);
    } else {
        for s in &sets {
            grid(&mut f, s, files, &places, sets.len() > 1);
        }
        unchecked(&mut f, files, opts);
        sign(&mut f);
        for s in sets.iter().flat_map(|s| versions(files, &s.name)) {
            what_was_checked(&mut f, s);
        }
    }

    // each file's part
    for (file, &place) in files.iter().zip(&places) {
        let checked = file.res.error.is_none() && !file.res.sets.is_empty();
        if !one {
            // (every file has its place, or a link to it would go nowhere)
            if !checked {
                f.doc.arrive(place, f.y);
                continue;
            }
            f.head = (file.name.clone(), file.about.as_ref().map(about_span).unwrap_or_default());
            let rows = file.res.sets.iter().map(|(s, _)| s.checks.len()).sum::<usize>().min(8) as f64;
            f.need(100.0 + 16.0 * rows);
            // a page that starts with this file says so in its head
            if f.y <= TOP
                && let Some(h) = f.heads.last_mut()
            {
                *h = f.head.clone();
            }
            f.y += if f.y > TOP { 16.0 } else { 0.0 };
            f.doc.arrive(place, f.y - 6.0);
            let v = file_verdict(file).unwrap_or(Verdict::Na);
            let word = v.word();
            let (ink, tint) = colors(v);
            let ww = Face::Bold.font().width(word, 9.0) + 12.0;
            f.doc.fill(tint, MARGIN + f.width() - ww, f.y + 1.0, ww, 14.0);
            f.doc.text(Face::Bold, 9.0, ink, MARGIN + f.width() - ww + 6.0, f.y + 11.2, word);
            let title = shorten(Face::Bold, 12.0, &file.name, f.width() - ww - 10.0);
            f.doc.text(Face::Bold, 12.0, INK, MARGIN, f.y + 12.0, &title);
            f.y += 18.0;
            facts(&mut f, file);
            file_tables(&mut f, file, false);
        }
        for (k, c) in file.charts.iter().enumerate() {
            chart(&mut f, c, k == 0, file.res.sets.len() > 1);
        }
        f.doc.bookmark(&file.name, place);
    }

    // heads and feet, now that the pages are counted
    let pages = f.doc.pages();
    let right = MARGIN + f.width();
    for k in 0..pages {
        f.doc.go_to(k);
        let (name, span) = f.heads[k].clone();
        if k > 0 {
            let sw = Face::Regular.font().width(&span, 8.0);
            let name = shorten(Face::Bold, 8.0, &name, f.width() - sw - 16.0);
            f.doc.text(Face::Bold, 8.0, INK, MARGIN, 38.0, &name);
            f.doc.text_right(Face::Regular, 8.0, MUTED, right, 38.0, &span);
            f.doc.line(RULE, 0.5, (MARGIN, 44.0), (right, 44.0), None);
        }
        let y = h - 26.0;
        f.doc.text(
            Face::Regular,
            SMALL,
            MUTED,
            MARGIN,
            y,
            &format!("Check report · {} UTC · {}", date(opts.made), opts.by),
        );
        f.doc.text_right(Face::Regular, SMALL, MUTED, right, y, &format!("Page {} of {pages}", k + 1));
    }
    (f.doc.finish(&format!("Check report: {subject}"), &opts.by, &pdf_date(opts.made)), pages)
}

/// `D:20261223235959Z`
fn pdf_date(t: Timestamp) -> String {
    format!("D:{}Z", date(t).chars().filter(char::is_ascii_digit).collect::<String>())
}

fn facts(f: &mut Flow, file: &FileData<'_>) {
    let Some(a) = &file.about else {
        if let Some(e) = &file.error {
            f.fact("Couldn't be read", e);
        }
        uncharted(f, file);
        return;
    };
    f.fact("Time span", &about_span(a));
    f.fact("File", &what_file(a));
    // names the exact file the results are for
    f.fact("BLAKE3", &a.blake3);
    uncharted(f, file);
}

fn uncharted(f: &mut Flow, file: &FileData<'_>) {
    if let Some(e) = &file.uncharted {
        f.fact("No charts", &format!("{UNCHARTED}: {e}"));
    }
}

/// Said of a file that has its results and nothing drawn.
pub(super) const UNCHARTED: &str = "The file couldn't be read again for them";

/// A line to sign on, kept whole.
fn sign(f: &mut Flow) {
    f.need(56.0);
    f.y += 44.0;
    let (w, gap) = (f.width(), 18.0);
    let mut x = MARGIN;
    for (what, part) in [("Name", 0.36), ("Signature", 0.40), ("Date", 0.24)] {
        let part = part * (w - 2.0 * gap);
        f.doc.line(MUTED, 0.6, (x, f.y), (x + part, f.y), None);
        f.doc.text(Face::Regular, SMALL, MUTED, x, f.y + 9.0, what);
        x += part + gap;
    }
    f.y += 14.0;
}

/// Files down, the set's groups across.
fn grid(f: &mut Flow, set: &CheckSet, files: &[FileData<'_>], places: &[usize], many: bool) {
    let groups = groups_of(files, &set.name);
    let rows: Vec<_> = files
        .iter()
        .zip(places)
        .filter_map(|(d, &p)| d.res.sets.iter().find(|(s, _)| s.name == set.name).map(|(_, r)| (d, p, r)))
        .collect();
    // as many groups as fit side by side, then the rest under them
    const ACROSS: usize = 6;
    for (n, some) in groups.chunks(ACROSS).enumerate() {
        f.need(70.0);
        f.y += 10.0;
        let title = if many { format!("Results by file: {}", set.name) } else { "Results by file".into() };
        f.heading(&if n == 0 { title } else { format!("{title} (more groups)") });
        let heads: Vec<String> = some
            .iter()
            .map(|g| if set.info_groups.iter().any(|i| i == g) { format!("{g} (info only)") } else { g.to_string() })
            .collect();
        let mut parts = vec![("File", 2.6), ("Result", 1.0)];
        parts.extend(heads.iter().map(|g| (g.as_str(), 1.0)));
        // a set of a few groups doesn't stretch them across the page
        let share = (parts.iter().map(|p| p.1).sum::<f64>() / 7.6).min(1.0);
        let cs = cols(&parts, f.width() * share);
        let table = rows
            .iter()
            .map(|(d, place, r)| {
                let mut file = Cell::new(&cs[0], &d.name);
                file.link = Some(*place);
                let mut row = vec![file, Cell::verdict(&cs[1], r.rollup.verdict, r.rollup.verdict.word())];
                for (g, c) in some.iter().zip(&cs[2..]) {
                    row.push(match r.rollup.groups.iter().find(|x| x.name == *g) {
                        Some(g) if g.verdict == Verdict::Mark => {
                            Cell::verdict(c, g.verdict, &plural(g.events, "event"))
                        }
                        Some(g) => Cell::verdict(c, g.verdict, g.verdict.word()),
                        None => Cell::new(c, ""),
                    });
                }
                row
            })
            .collect();
        f.table(&cs, table);
    }
}

/// The files with no results: those that couldn't be read, and those no set is for.
fn unchecked(f: &mut Flow, files: &[FileData<'_>], opts: &Options) {
    let bad: Vec<_> = files.iter().filter_map(|d| d.error.as_ref().map(|e| (&d.name, e))).collect();
    if !bad.is_empty() {
        f.need(60.0);
        f.y += 10.0;
        f.heading("Files that couldn't be read");
        let cs = cols(&[("File", 2.6), ("Why", 5.0)], f.width());
        let rows = bad.iter().map(|(n, e)| vec![Cell::new(&cs[0], n), Cell::new(&cs[1], e)]).collect();
        f.table(&cs, rows);
    }
    let other = not_checked(files, opts);
    if !other.is_empty() {
        f.y += 6.0;
        f.text(Face::Regular, BODY, MUTED, &other, LEAD);
    }
}

/// The line over a chart: "Expects battery_v > 12", "Marks where temp > 40".
pub(super) fn asks(k: &Check) -> String {
    format!("{} {}", if k.kind == Kind::Rule { "Marks where" } else { "Expects" }, expects(k))
}

/// What a check expects, in the set's words: "battery_v > 12 when armed · grace 0.5 s".
pub(super) fn expects(k: &Check) -> String {
    let mut t = k.expect.trim().to_owned();
    if let Some(w) = k.when.as_deref().map(str::trim).filter(|w| !w.is_empty()) {
        t += &format!(" when {w}");
    }
    for (secs, what) in [(k.grace, "grace"), (k.settle, "settle")] {
        if secs > 0.0 {
            t += &format!(" · {what} {} s", num(secs));
        }
    }
    if k.missing == tlmbench_store::checks::Missing::Fail {
        t += " · missing values fail";
    }
    if k.first_only {
        t += " · first only";
    }
    t
}

pub(super) fn kind(k: &Check) -> &'static str {
    match (k.kind, k.severity) {
        (Kind::Rule, _) => "Marks",
        (_, Severity::Warn) => "Warn",
        _ => "Fail",
    }
}

/// A set's checks, once for all the files.
fn what_was_checked(f: &mut Flow, set: &CheckSet) {
    f.need(70.0);
    f.y += 14.0;
    f.heading(&format!("What was checked: {}", set.name));
    let cs = cols(&[("Check", 2.4), ("Group", 1.2), ("Condition", 3.6), ("Severity", 0.9)], f.width());
    let rows = set
        .checks
        .iter()
        .map(|k| {
            let group = Cell::new(&cs[1], &k.group);
            let info = set.info_groups.contains(&k.group);
            vec![
                Cell::new(&cs[0], &k.name),
                if info { group.under(&cs[1], "info only") } else { group },
                Cell::new(&cs[2], &expects(k)),
                Cell::new(&cs[3], if k.enabled { kind(k) } else { "Turned off" }),
            ]
        })
        .collect();
    f.table(&cs, rows);
}

/// When a file starts, and whether its times are sample numbers.
pub(super) fn starts(f: &FileData<'_>) -> (Timestamp, bool) {
    f.about.as_ref().map_or((0, false), |a| (a.span.map_or(0, |s| s.0), a.index))
}

/// Every check of a file with its result; `full`: with what each expects too (a report of one file, where no other
/// table says it).
fn file_tables(f: &mut Flow, file: &FileData<'_>, full: bool) {
    let many = file.res.sets.len() > 1;
    let (start, index) = starts(file);
    for (set, r) in file.res.sets {
        f.need(60.0);
        f.y += if full { 12.0 } else { 6.0 };
        if many || full {
            f.heading(&if full { format!("Results: {}", set.name) } else { set.name.clone() });
        }
        let cs = cols(&[("Check", 2.7), ("Group", 1.2), ("Result", 1.0), ("Details", 3.5)], f.width());
        let rows = set
            .checks
            .iter()
            .zip(&r.outcomes)
            .map(|(k, o)| {
                let name = Cell::new(&cs[0], &k.name);
                let group = Cell::new(&cs[1], &k.group);
                let info = set.info_groups.contains(&k.group);
                vec![
                    if full { name.under(&cs[0], &expects(k)) } else { name },
                    if info { group.under(&cs[1], "info only") } else { group },
                    Cell::verdict(&cs[2], o.verdict, o.verdict.word()),
                    Cell::new(&cs[3], &details(o, start, index)),
                ]
            })
            .collect();
        f.table(&cs, rows);
    }
    if !file.res.not_for.is_empty() {
        f.y += 3.0;
        f.text(Face::Regular, SMALL, MUTED, &format!("Not for this file: {}", file.res.not_for.join(", ")), LEAD);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Charts

/// Where `t` is across `span`: 0 at its start, 1 at its end.
fn across(t: Timestamp, span: (Timestamp, Timestamp)) -> f64 {
    let from = |a: Timestamp| (t as i128 - a as i128) as f64;
    from(span.0) / (span.1 as i128 - span.0 as i128) as f64
}

/// Room for the numbers beside a chart, and between it and its close-up.
const GUTTER: f64 = 40.0;
const GAP: f64 = 12.0;

/// `many`: the file has several sets, so the chart says which it is from.
fn chart(f: &mut Flow, c: &Chart, first: bool, many: bool) {
    let words = details(&c.result, c.full.0, c.index);
    let expects = asks(&c.check);
    let lines = wrap(Face::Regular, 8.0, &words, f.width()).len() + wrap(Face::Regular, 8.0, &expects, f.width()).len();
    let whole = 14.0 + 10.5 * lines as f64 + drawing_height(c) + 5.0;
    f.need(whole + if first { 22.0 } else { 12.0 });
    if first {
        f.y += 10.0;
        f.heading("Charts");
    }
    f.y += 8.0;

    let (ink, tint) = colors(c.result.verdict);
    let word = c.result.verdict.word();
    let ww = Face::Bold.font().width(word, 8.0) + 8.0;
    f.doc.fill(tint, MARGIN, f.y + 1.0, ww, 12.0);
    f.doc.text(Face::Bold, 8.0, ink, MARGIN + 4.0, f.y + 9.8, word);
    let from = if many { format!("{} › {}", c.set, c.check.group) } else { c.check.group.clone() };
    let from = shorten(Face::Regular, 8.0, &from, 0.4 * f.width());
    let fw = Face::Regular.font().width(&from, 8.0);
    f.doc.text_right(Face::Regular, 8.0, MUTED, MARGIN + f.width(), f.y + 10.0, &from);
    let name = shorten(Face::Bold, 9.5, &c.check.name, f.width() - ww - fw - 18.0);
    f.doc.text(Face::Bold, 9.5, INK, MARGIN + ww + 6.0, f.y + 10.2, &name);
    f.y += 14.0;
    f.text(Face::Regular, 8.0, INK, &words, if words.is_empty() { 0.0 } else { 10.5 });
    f.text(Face::Regular, 8.0, MUTED, &expects, 10.5);
    f.y += 4.0;
    if c.strips.is_empty() {
        f.text(Face::Regular, SMALL, MUTED, "Nothing to draw: it reads no channel of this recording.", 10.0);
        return;
    }

    // (a condition longer than a page leaves its chart to the next)
    f.need(drawing_height(c));
    let width = f.width();
    draw_strips(&mut f.doc, c, MARGIN, f.y, width);
    f.y += drawing_height(c);
    let notes = notes(c);
    if !notes.is_empty() {
        f.text(Face::Regular, SMALL, MUTED, &notes, 9.0);
    }
}

/// What a chart leaves out, in words.
pub(super) fn notes(c: &Chart) -> String {
    let mut notes = Vec::new();
    if c.result.count > c.result.runs.len() && !c.result.runs.is_empty() {
        notes.push(format!("The first {} of {} are marked.", c.result.runs.len(), thousands(c.result.count)));
    }
    if !c.left_out.is_empty() {
        notes.push(format!("It also reads {}.", c.left_out.join(", ")));
    }
    notes.join(" ")
}

/// How high strip `k` is: the first is what the check is about, the others are there to explain it. Three charts fit on
/// a page.
fn plot_height(k: usize, strips: usize) -> f64 {
    match (k, strips) {
        (0, 1) => 84.0,
        (0, _) => 62.0,
        _ => 30.0,
    }
}

/// How high a chart's drawing is: its strips, each with its name and a little air, and the time axis.
pub(super) fn drawing_height(c: &Chart) -> f64 {
    let n = c.strips.len();
    (0..n).map(|k| 11.0 + plot_height(k, n) + 3.0).sum::<f64>() - 3.0 + 13.0
}

/// A chart's strips with their time axis, from `(x, y)` across `width`: the whole recording, and the close-up beside it.
pub(super) fn draw_strips(d: &mut dyn Canvas, c: &Chart, x: f64, mut y: f64, width: f64) {
    let x0 = x + GUTTER;
    let room = width - GUTTER;
    let detail_w = if c.detail.is_some() { 0.32 * room } else { 0.0 };
    let full_w = if c.detail.is_some() { room - detail_w - GAP } else { room };
    let x1 = x0 + full_w + GAP;
    for (k, s) in c.strips.iter().enumerate() {
        let (lo, hi) = range(s);
        legend(d, s, x0, y, full_w);
        if let (0, Some(_)) = (k, c.detail) {
            let worst = c.result.worst_t.is_some() || c.result.at.is_some();
            let what = if worst { "Close-up at the worst" } else { "Close-up at the first" };
            d.text(Face::Regular, SMALL, MUTED, x1, y + 8.0, what);
        }
        y += 11.0;
        let h = plot_height(k, c.strips.len());
        plot(d, c, s, [x0, y, full_w, h], c.full, (lo, hi), &|l| &l.full, true);
        if let Some(span) = c.detail {
            plot(d, c, s, [x1, y, detail_w, h], span, (lo, hi), &|l| l.detail.as_ref().unwrap_or(&l.full), false);
            // where the close-up is, on the whole recording
            let at = |t: i64| x0 + across(t, c.full) * full_w;
            let (a, b) = (at(span.0), at(span.1).max(at(span.0) + 1.5));
            d.frame(MUTED, 0.5, a, y, b - a, h);
        }
        y += h + 3.0;
    }
    y -= 3.0;
    time_axis(d, c, x0, y, full_w, c.full);
    if let Some(span) = c.detail {
        time_axis(d, c, x1, y, detail_w, span);
    }
}

/// A strip's lines by name, each with its colour when there are several.
fn legend(d: &mut dyn Canvas, s: &Strip, x: f64, y: f64, width: f64) {
    let unit = s.unit.as_deref().filter(|u| !u.is_empty()).map(|u| format!(" ({u})")).unwrap_or_default();
    let each = width / s.lines.len() as f64;
    let mut x = x;
    for (l, color) in s.lines.iter().zip(LINES) {
        d.line(color, 1.5, (x, y + 5.6), (x + 9.0, y + 5.6), None);
        let name = shorten(Face::Regular, 7.5, &format!("{}{unit}", l.name), each - 20.0);
        d.text(Face::Regular, 7.5, INK, x + 12.0, y + 8.0, &name);
        x += Face::Regular.font().width(&name, 7.5) + 24.0;
    }
}

/// The values a strip shows: its lines' and its limits', with a little room.
fn range(s: &Strip) -> (f64, f64) {
    let values = s.lines.iter().flat_map(|l| l.full.y.iter().chain(l.detail.iter().flat_map(|d| d.y.iter())));
    let all = values.map(|&v| v as f64).chain(s.limits.iter().copied()).filter(|v| v.is_finite());
    let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    if lo > hi {
        return (0.0, 1.0);
    }
    let pad = if hi > lo { 0.07 * (hi - lo) } else { (0.1 * hi.abs()).max(0.5) };
    (lo - pad, hi + pad)
}

/// The round step nearest above `rough`: 1, 2 or 5 times a power of ten.
fn round_step(rough: f64) -> f64 {
    let p = 10f64.powi(rough.log10().floor() as i32);
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * p).find(|s| *s >= rough * 0.999).unwrap_or(10.0 * p)
}

/// Round values over `lo..hi`, about `count` of them and at least two, as text.
fn value_ticks(lo: f64, hi: f64, count: f64) -> Vec<(f64, String)> {
    let mut step = round_step((hi - lo) / count);
    if !(step > 0.0 && step.is_finite()) {
        return Vec::new();
    }
    for _ in 0..4 {
        if (hi / step).floor() - (lo / step).ceil() >= 1.0 {
            break;
        }
        step = round_step(step * 0.4);
    }
    let most = lo.abs().max(hi.abs());
    let digits = (-step.log10().floor()).max(0.0) as usize;
    let first = (lo / step).ceil() as i64;
    (first..=(hi / step).floor() as i64)
        .map(|k| {
            let v = k as f64 * step;
            let text = if most >= 1e6 || digits > 5 {
                format!("{v:.1e}").replace(".0e", "e")
            } else {
                format!("{v:.digits$}")
            };
            (v, text)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn plot(
    d: &mut dyn Canvas,
    c: &Chart,
    s: &Strip,
    area: [f64; 4],
    span: (Timestamp, Timestamp),
    (lo, hi): (f64, f64),
    trace: &dyn Fn(&Line) -> &tlmbench_core::Trace,
    numbers: bool,
) {
    let [x, y, w, h] = area;
    let at = |t: Timestamp| x + across(t, span) * w;
    let up = |v: f64| y + (hi - v) / (hi - lo) * h;
    // the violations, under everything; a short one is still seen
    let tint = if c.result.verdict == Verdict::Mark { colors(Verdict::Mark).1 } else { BAND };
    for r in &c.result.runs {
        let (a, b) = (at(r.start).max(x), at(r.end).min(x + w));
        if b >= x && a <= x + w && b >= a {
            d.fill(tint, a.min(x + w - 1.0), y, (b - a).max(1.0), h);
        }
    }
    let ticks = if s.labels.is_empty() {
        value_ticks(lo, hi, h / 20.0)
    } else {
        // a text channel's axis is its texts, every one that fits
        let every = (s.labels.len() as f64 / (h / 9.0)).ceil().max(1.0) as usize;
        s.labels.iter().enumerate().step_by(every).map(|(k, l)| (k as f64, l.clone())).collect()
    };
    for (v, text) in ticks.iter().filter(|(v, _)| *v >= lo && *v <= hi) {
        d.line(GRID, 0.4, (x, up(*v)), (x + w, up(*v)), None);
        if numbers {
            let text = shorten(Face::Regular, 6.5, text, GUTTER - 6.0);
            d.text_right(Face::Regular, 6.5, MUTED, x - 4.0, up(*v) + 2.2, &text);
        }
    }
    for (l, color) in s.lines.iter().zip(LINES) {
        let t = trace(l);
        // an infinite value goes off the edge it is past; a missing one breaks the line
        let edge = |y1: f64| if y1.is_nan() { y1 } else { y1.clamp(y - 5.0, y + h + 5.0) };
        let mut points: Vec<(f64, f64)> = t.t.iter().zip(&t.y).map(|(&t, &v)| (at(t), edge(up(v as f64)))).collect();
        trim(&mut points, x, x + w);
        d.trace(color, 0.7, area, &points);
    }
    for &v in &s.limits {
        d.line(LIMIT, 0.7, (x, up(v)), (x + w, up(v)), Some((3.0, 2.0)));
        if numbers {
            // over the line, or under it at the top, on white so that the trace doesn't cross it
            let text = format!("limit {}", num(v));
            let tw = Face::Regular.font().width(&text, 6.5);
            let ty = if up(v) - 9.0 < y { up(v) + 7.5 } else { up(v) - 2.5 };
            d.fill((255, 255, 255), x + 2.0, ty - 5.8, tw + 3.0, 7.2);
            d.text(Face::Regular, 6.5, LIMIT, x + 3.5, ty, &text);
        }
    }
    d.frame(RULE, 0.5, x, y, w, h);
    for r in &c.result.runs {
        let (a, b) = (at(r.start).max(x), at(r.end).min(x + w));
        if b >= x && a <= x + w && b >= a {
            let tip = if c.index {
                samples_of(r, c.result.verdict == Verdict::Mark)
            } else {
                let (from, to) = (moment(r.start, c.full.0), moment(r.end, c.full.0));
                format!("{from} to {to} ({})", format_duration(r.end.saturating_sub(r.start)))
            };
            d.tip([a.min(x + w - 2.0), y, (b - a).max(2.0), h], &tip);
        }
    }
}

/// Brings a line's ends in to `x0` and `x1`: a trace has the nearest sample on each side of its span, which can be far
/// off the page.
fn trim(points: &mut [(f64, f64)], x0: f64, x1: f64) {
    let n = points.len();
    let cut =
        |out: (f64, f64), next: (f64, f64), x: f64| (x, out.1 + (next.1 - out.1) * (x - out.0) / (next.0 - out.0));
    if n >= 2 && points[0].0 < x0 && points[1].0 > x0 {
        points[0] = cut(points[0], points[1], x0);
    }
    if n >= 2 && points[n - 1].0 > x1 && points[n - 2].0 < x1 {
        points[n - 1] = cut(points[n - 1], points[n - 2], x1);
    }
}

/// Steps a time axis can take, in seconds, from a second up.
const STEPS: [i64; 19] =
    [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 10_800, 21_600, 43_200, 86_400, 172_800];

/// Round times over `span`, about `count` of them.
fn time_ticks(span: (Timestamp, Timestamp), count: f64, index: bool) -> Vec<(Timestamp, String)> {
    let rough = (span.1 as f64 - span.0 as f64) / 1e9 / count;
    let step = if rough <= 1.0 {
        (round_step(rough) * 1e9).round() as i64
    } else {
        let s = STEPS.iter().copied().find(|&s| s as f64 >= rough);
        s.unwrap_or_else(|| (round_step(rough / 86_400.0) * 86_400.0) as i64) * NS_PER_S
    }
    .max(1);
    let first = span.0.div_euclid(step) + i64::from(span.0.rem_euclid(step) != 0);
    let digits = if step >= NS_PER_S { 0 } else { (-(step as f64 / 1e9).log10().floor()) as usize };
    let clock = is_date(span.0);
    let end = span.0.abs().max(span.1.abs());
    let (minutes, hours) = (end >= 60 * NS_PER_S, end >= 3600 * NS_PER_S);
    (first..=span.1.div_euclid(step))
        .map(|k| {
            let t = k * step;
            let text = if index {
                (t / NS_PER_S).to_string()
            } else if clock || minutes {
                let sign = if t < 0 { "−" } else { "" };
                let a = t.abs();
                let sod = if clock { a.div_euclid(NS_PER_S).rem_euclid(86_400) } else { a / NS_PER_S };
                let (h, m, s) = (sod / 3600, sod / 60 % 60, sod % 60);
                let frac = (a.rem_euclid(NS_PER_S) as f64 / 1e9 * 10f64.powi(digits as i32)).round() as i64;
                let frac = if digits > 0 { format!(".{frac:0digits$}") } else { String::new() };
                if clock && step >= 86_400 * NS_PER_S {
                    date(t)[5..10].to_owned()
                } else if clock && step >= 60 * NS_PER_S {
                    format!("{h:02}:{m:02}")
                } else if clock || hours {
                    format!("{sign}{h:02}:{m:02}:{s:02}{frac}")
                } else {
                    format!("{sign}{m:02}:{s:02}{frac}")
                }
            } else {
                format!("{:.digits$} s", t as f64 / 1e9)
            };
            (t, text)
        })
        .collect()
}

fn time_axis(d: &mut dyn Canvas, c: &Chart, x: f64, y: f64, w: f64, span: (Timestamp, Timestamp)) {
    let at = |t: Timestamp| x + across(t, span) * w;
    let font = Face::Regular.font();
    let mut last = f64::NEG_INFINITY;
    for (t, text) in time_ticks(span, w / 62.0, c.index) {
        let tw = font.width(&text, 6.5);
        d.line(MUTED, 0.5, (at(t), y), (at(t), y + 2.5), None);
        // kept inside the plot's edges, and clear of the one before
        let from = (at(t) - tw / 2.0).clamp(x, x + w - tw);
        if from > last + 6.0 {
            d.text(Face::Regular, 6.5, MUTED, from, y + 9.5, &text);
            last = from + tw;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_wraps_at_spaces_then_separators_and_loses_nothing() {
        assert_eq!(wrap(Face::Regular, 8.0, "1× · 4.2 s", 20.0), ["1×\u{a0}·", "4.2 s"]);
        let w = wrap(Face::Regular, 8.0, "the battery stays above twelve volts", 60.0);
        assert!(w.len() > 1 && w.join(" ") == "the battery stays above twelve volts");
        let name = "flights/2026/very_long_recording_name_without_a_space-0001.csv";
        let w = wrap(Face::Regular, 8.0, name, 60.0);
        assert!(w.len() > 1 && w.concat() == name && w[0].ends_with(['/', '_']), "{w:?}");
        assert!(w.iter().all(|l| Face::Regular.font().width(l, 8.0) <= 60.0));
        // narrower than one letter still ends
        assert_eq!(wrap(Face::Regular, 8.0, "abc", 1.0).concat(), "abc");
        let s = shorten(Face::Bold, 8.0, name, 80.0);
        assert!(s.contains('…') && s.ends_with("csv") && s.starts_with("fli"), "{s}");
    }

    #[test]
    fn ticks_are_round() {
        let t = |lo, hi, n| value_ticks(lo, hi, n).into_iter().map(|t| t.1).collect::<Vec<_>>();
        assert_eq!(t(10.8, 13.2, 4.0), ["11", "12", "13"]);
        assert_eq!(t(-0.12, 0.31, 4.0), ["0.0", "0.2"]);
        assert_eq!(t(0.0, 4.0e6, 2.0), ["0e0", "2e6", "4e6"]);
        assert!(t(1.0, 1.0, 4.0).is_empty(), "no range, no ticks (and no endless loop)");
        let s = NS_PER_S;
        let t = |a: i64, b: i64, n| time_ticks((a, b), n, false).into_iter().map(|t| t.1).collect::<Vec<_>>();
        assert_eq!(t(0, 20 * s, 4.0), ["0 s", "5 s", "10 s", "15 s", "20 s"]);
        assert_eq!(t(0, 90 * s, 3.0), ["00:00", "00:30", "01:00", "01:30"]);
        assert_eq!(t(0, 7200 * s, 4.0), ["00:00:00", "00:30:00", "01:00:00", "01:30:00", "02:00:00"]);
        assert_eq!(t(70 * s, 71 * s, 2.0), ["01:10.0", "01:10.5", "01:11.0"]);
        // a date's axis is the UTC clock
        let day = 1_760_277_791 * s; // 2025-10-12T14:03:11Z
        assert_eq!(t(day, day + 3600 * s, 4.0), ["14:15", "14:30", "14:45", "15:00"]);
    }

    #[test]
    fn a_line_ends_at_the_plots_edges_whatever_is_past_them() {
        let mut p = vec![(-90.0, 0.0), (10.0, 10.0), (20.0, 5.0), (120.0, 105.0)];
        trim(&mut p, 0.0, 100.0);
        assert_eq!(p, [(0.0, 9.0), (10.0, 10.0), (20.0, 5.0), (100.0, 85.0)]);
        // times further apart than an i64 of nanoseconds holds still have places
        assert_eq!(across(0, (i64::MIN + 1, i64::MAX)), 0.5);
        assert!(time_ticks((i64::MIN + 1, i64::MAX), 4.0, false).len() < 10);
    }

    #[test]
    fn spans_read_as_people_write_them() {
        let s = NS_PER_S;
        let day = 1_760_277_791 * s;
        assert_eq!(span_text(day, day + 90 * s), "2025-10-12 14:03:11 to 14:04:41 UTC (00:01:30)");
        assert_eq!(span_text(0, 60 * s), "0 s to 00:01:00");
        assert_eq!(span_text(5 * s, 65 * s), "+5 s to +00:01:05 (00:01:00)");
        assert_eq!(moment(day + 100_000_000, day), "14:03:11.1");
        assert_eq!(moment(day + 86_400 * s, day), "2025-10-13 14:03:11");
        assert_eq!(moment(12 * s, 0), "+12 s");
        assert_eq!(thousands(1_234_567), "1,234,567");
        let sizes = [12, 4_200, 2_500_000, 3_200_000_000].map(size_text);
        assert_eq!(sizes, ["12 bytes", "4.2 KB", "2.5 MB", "3.20 GB"]);
        assert_eq!(pdf_date(day), "D:20251012140311Z");
    }

    #[test]
    fn a_span_without_times_reads_in_samples() {
        let of = |a: i64, b: i64, event| samples_of(&Span { start: a * NS_PER_S, end: b * NS_PER_S }, event);
        assert_eq!([of(3, 4, false), of(3, 7, false)], ["sample 3", "samples 3 to 6"]);
        assert_eq!([of(3, 3, true), of(3, 7, true)], ["sample 3", "samples 3 to 7"]);
    }

    #[test]
    fn a_strip_with_nothing_to_show_still_has_a_scale() {
        let empty = Strip { lines: Vec::new(), unit: None, limits: Vec::new(), labels: Vec::new() };
        assert_eq!(range(&empty), (0.0, 1.0));
        // a flat line isn't on an edge, whatever its size
        let at = |v: f64| range(&Strip { lines: Vec::new(), unit: None, limits: vec![v], labels: Vec::new() });
        assert_eq!((at(0.0), at(-200.0)), ((-0.5, 0.5), (-220.0, -180.0)));
        assert_eq!(at(f64::INFINITY), (0.0, 1.0));
    }
}
