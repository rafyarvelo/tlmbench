//! The report as one HTML page: the PDF's words, tables and charts, laid out by the browser, light or dark. Everything is
//! in the file and nothing in it runs, so it opens from a disk, a file share or a mail, and prints.

use std::fmt::Write as _;

use tlmbench_store::checks::{CheckSet, Outcome, Verdict};

use super::canvas::{Svg, esc};
use super::layout::{
    UNCHARTED, about_span, asks, date, details, draw_strips, drawing_height, expects, file_verdict, groups_of, kind,
    left_out, not_checked, notes, plural, result, sets_of, starts, subject, thousands, versions, what_file, whole_span,
};
use super::plots::Chart;
use super::{FileData, FileResult, Options};

/// A chart's width in its own units; the page scales it.
const WIDTH: f64 = 560.0;

const STYLE: &str = "\
:root{color-scheme:light dark;--page:#fff;--ink:#141a22;--muted:#56616f;--rule:#d3dae3;--grid:#e7ebf0;--band:#fcdede;--limit:#c0283a;--l1:#0a78ba;--l2:#b36a00;--l3:#b4337f;\
--fail:#b01c2e;--failbg:#fde4e4;--warn:#8a5000;--warnbg:#fff1cf;--pass:#146b48;--passbg:#def4e7;--mark:#0a5f96;--markbg:#e0eef8;--cant:#56616f;--cantbg:#eef1f5}\
@media screen and (prefers-color-scheme:dark){:root{--page:#12161c;--ink:#e6edf3;--muted:#9aa6b4;--rule:#303843;--grid:#232a33;--band:#4a2326;--limit:#ff7b86;--l1:#3a9bdc;--l2:#c98500;--l3:#d55181;\
--fail:#ff9aa2;--failbg:#4a1f24;--warn:#f0c060;--warnbg:#40320f;--pass:#7fd8a6;--passbg:#153a29;--mark:#8cc8f0;--markbg:#17344a;--cant:#a9b4c1;--cantbg:#262d36}}\
*{box-sizing:border-box}body{margin:0;background:var(--page);color:var(--ink);font:14px/1.45 \"IBM Plex Sans\",system-ui,sans-serif}\
main{max-width:960px;margin:0 auto;padding:32px 24px 48px}h1{font-size:26px;line-height:1.2;margin:0}h2{font-size:15px;margin:32px 0 8px}h3{font-size:14px;margin:0}p{margin:0}\
.sub{color:var(--muted);font-size:15px;overflow-wrap:anywhere}.result{margin:16px 0;padding:10px 14px;border-left:4px solid;border-radius:4px}.result b{font-size:18px;margin-right:12px}.result span{color:var(--ink)}.left{margin:0 0 8px}\
dl{display:grid;grid-template-columns:max-content 1fr;gap:2px 20px;margin:0}dt{color:var(--muted)}dd{margin:0;overflow-wrap:anywhere}\
.wide{overflow-x:auto}table{border-collapse:collapse;width:100%;font-size:13px}th{color:var(--muted);font-weight:600;font-size:12px}th,td{text-align:left;vertical-align:top;padding:5px 10px 5px 8px;border-bottom:1px solid var(--rule)}\
td:first-child{min-width:170px}td.v{font-weight:600;white-space:nowrap}td small,.note{display:block;color:var(--muted);font-size:12px}a{color:inherit}\
.fail{color:var(--fail);background:var(--failbg)}.warn{color:var(--warn);background:var(--warnbg)}.pass{color:var(--pass);background:var(--passbg)}.mark{color:var(--mark);background:var(--markbg)}.cant,.err,.na,.off{color:var(--cant);background:var(--cantbg)}\
.file{border-top:1px solid var(--rule);margin-top:40px;padding-top:4px}.file>h2{display:flex;gap:12px;justify-content:space-between;font-size:17px;margin:16px 0 8px;overflow-wrap:anywhere}\
.chip{font-size:12px;font-weight:600;padding:1px 8px;border-radius:4px;white-space:nowrap;align-self:start}figure{margin:20px 0 0;break-inside:avoid}figcaption{margin-bottom:6px}figcaption>div{display:flex;gap:8px;align-items:baseline}figcaption>div>i{margin-left:auto;font-style:normal;color:var(--muted)}\
svg{display:block;width:100%;height:auto;overflow:visible}svg svg{overflow:hidden}svg text{font-family:inherit}\
.sign{display:none}footer{margin-top:40px;color:var(--muted);font-size:12px}\
@media print{@page{margin:14mm}main{max-width:none;padding:0}*{print-color-adjust:exact}tr{break-inside:avoid}.sign{display:flex;gap:18px;margin:56px 0 0;color:var(--muted);font-size:11px}.sign span{flex:1;border-top:1px solid var(--muted);padding-top:3px}}";

fn class(v: Verdict) -> String {
    format!("{v:?}").to_lowercase()
}

/// The report. `folder`: the name of the folder the files are named from.
pub(crate) fn draw(files: &[FileData<'_>], folder: &str, opts: &Options) -> String {
    let one = files.len() == 1;
    let subject = subject(files, folder);
    let (v, word, counts) = result(files, opts);
    let sets = sets_of(files);
    let mut x = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Check report: {0}</title><style>{STYLE}</style></head><body><main><h1>Check report</h1><p class=\"sub\">{0}</p>\
         <p class=\"result {1}\"><b>{word}</b><span>{2}</span></p>",
        esc(&subject),
        class(v),
        esc(&counts)
    );
    for l in left_out(files, opts) {
        let _ = write!(x, "<p class=\"left\"><b>{}</b></p>", esc(&l));
    }
    x += "<dl>";
    if !one {
        fact(&mut x, "Files", &thousands(files.len()));
        if let Some(t) = whole_span(files) {
            fact(&mut x, "Time span", &t);
        }
    } else {
        if !folder.is_empty() {
            fact(&mut x, "Folder", folder);
        }
        facts(&mut x, &files[0]);
    }
    let names: Vec<&str> = sets.iter().map(|s| s.name.as_str()).collect();
    fact(&mut x, if names.len() == 1 { "Check set" } else { "Check sets" }, &names.join(", "));
    fact(&mut x, "Report made", &format!("{} UTC by {}", date(opts.made), opts.by));
    x += "</dl>";
    let sign = "<div class=\"sign\"><span>Name</span><span>Signature</span><span>Date</span></div>";
    if one {
        tables(&mut x, &files[0], true);
        x += sign;
        charts(&mut x, &files[0]);
    } else {
        for s in &sets {
            grid(&mut x, s, files, sets.len() > 1);
        }
        unread(&mut x, files, opts);
        x += sign;
        for s in sets.iter().flat_map(|s| versions(files, &s.name)) {
            what_was_checked(&mut x, s);
        }
        for (k, f) in files.iter().enumerate().filter(|(_, f)| f.res.error.is_none() && !f.res.sets.is_empty()) {
            let v = file_verdict(f).unwrap_or(Verdict::Na);
            let _ = write!(
                x,
                "<section class=\"file\" id=\"f{k}\"><h2>{}<span class=\"chip {}\">{}</span></h2><dl>",
                esc(&f.name),
                class(v),
                v.word()
            );
            facts(&mut x, f);
            x += "</dl>";
            tables(&mut x, f, false);
            charts(&mut x, f);
            x += "</section>";
        }
    }
    let _ =
        writeln!(x, "<footer>Check report · {} UTC · {}</footer></main></body></html>", date(opts.made), esc(&opts.by));
    x
}

fn fact(x: &mut String, name: &str, text: &str) {
    let _ = write!(x, "<dt>{name}</dt><dd>{}</dd>", esc(text));
}

fn facts(x: &mut String, f: &FileData<'_>) {
    if let Some(a) = &f.about {
        fact(x, "Time span", &about_span(a));
        fact(x, "File", &what_file(a));
        fact(x, "BLAKE3", &a.blake3);
    } else if let Some(e) = &f.error {
        fact(x, "Couldn't be read", e);
    }
    if let Some(e) = &f.uncharted {
        fact(x, "No charts", &format!("{UNCHARTED}: {e}"));
    }
}

/// The start of a table: its title and its head.
fn head(x: &mut String, title: &str, cols: &[String]) {
    if !title.is_empty() {
        let _ = write!(x, "<h2>{}</h2>", esc(title));
    }
    *x += "<div class=\"wide\"><table><thead><tr>";
    for c in cols {
        let _ = write!(x, "<th>{}</th>", esc(c));
    }
    *x += "</tr></thead><tbody>";
}

/// The place in a file's own export where `o` first goes wrong: the viewer shows that span (`#show=start,end`).
fn first(res: &FileResult<'_>, o: &Outcome) -> Option<String> {
    let r = o.runs.first().filter(|_| matches!(o.verdict, Verdict::Fail | Verdict::Warn))?;
    Some(format!("{}/index.html#show={},{}", res.view?, r.start, r.end))
}

fn cell(x: &mut String, v: Verdict, text: &str, link: Option<String>) {
    let text = match link {
        Some(l) => format!("<a href=\"{}\">{}</a>", esc(&l), esc(text)),
        None => esc(text),
    };
    let _ = write!(x, "<td class=\"v {}\">{text}</td>", class(v));
}

/// Files down, the set's groups across.
fn grid(x: &mut String, set: &CheckSet, files: &[FileData<'_>], many: bool) {
    let groups = groups_of(files, &set.name);
    let info = |g: &str| set.info_groups.iter().any(|i| i == g);
    let mut cols = vec!["File".to_owned(), "Result".into()];
    cols.extend(groups.iter().map(|g| if info(g) { format!("{g} (info only)") } else { g.to_string() }));
    head(x, &if many { format!("Results by file: {}", set.name) } else { "Results by file".into() }, &cols);
    for (k, f) in files.iter().enumerate() {
        let Some((s, r)) = f.res.sets.iter().find(|(s, _)| s.name == set.name) else { continue };
        let bad = |g: Option<&str>| {
            let rows = s.checks.iter().zip(&r.outcomes).filter(|(c, _)| g.is_none_or(|g| c.group == g));
            rows.filter_map(|(_, o)| first(&f.res, o)).next()
        };
        let _ = write!(x, "<tr><td><a href=\"#f{k}\">{}</a></td>", esc(&f.name));
        cell(x, r.rollup.verdict, r.rollup.verdict.word(), bad(None));
        for g in &groups {
            match r.rollup.groups.iter().find(|x| x.name == *g) {
                Some(g) if g.verdict == Verdict::Mark => cell(x, g.verdict, &plural(g.events, "event"), None),
                Some(gr) => cell(x, gr.verdict, gr.verdict.word(), bad(Some(g))),
                None => *x += "<td></td>",
            }
        }
        *x += "</tr>";
    }
    *x += "</tbody></table></div>";
}

/// The files with no results: those that couldn't be read, and those no set is for.
fn unread(x: &mut String, files: &[FileData<'_>], opts: &Options) {
    let bad: Vec<_> = files.iter().filter_map(|d| d.error.as_ref().map(|e| (&d.name, e))).collect();
    if !bad.is_empty() {
        head(x, "Files that couldn't be read", &["File".into(), "Why".into()]);
        for (n, e) in bad {
            let _ = write!(x, "<tr><td>{}</td><td>{}</td></tr>", esc(n), esc(e));
        }
        *x += "</tbody></table></div>";
    }
    let _ = write!(x, "<p class=\"note\">{}</p>", esc(&not_checked(files, opts)));
}

fn info(set: &CheckSet, group: &str) -> &'static str {
    if set.info_groups.iter().any(|g| g == group) { "<small>info only</small>" } else { "" }
}

/// A set's checks, once for all the files.
fn what_was_checked(x: &mut String, set: &CheckSet) {
    let cols = ["Check", "Group", "Condition", "Severity"].map(str::to_owned);
    head(x, &format!("What was checked: {}", set.name), &cols);
    for k in &set.checks {
        let _ = write!(
            x,
            "<tr><td>{}</td><td>{}{}</td><td>{}</td><td>{}</td></tr>",
            esc(&k.name),
            esc(&k.group),
            info(set, &k.group),
            esc(&expects(k)),
            if k.enabled { kind(k) } else { "Turned off" }
        );
    }
    *x += "</tbody></table></div>";
}

/// Every check of a file with its result; `full`: with what each expects too (a report of one file, where no other
/// table says it).
fn tables(x: &mut String, f: &FileData<'_>, full: bool) {
    let (start, index) = starts(f);
    let cols = ["Check", "Group", "Result", "Details"].map(str::to_owned);
    for (set, r) in f.res.sets {
        let title = match (full, f.res.sets.len() > 1) {
            (true, _) => format!("Results: {}", set.name),
            (_, true) => set.name.clone(),
            _ => String::new(),
        };
        head(x, &title, &cols);
        for (k, o) in set.checks.iter().zip(&r.outcomes) {
            let under = if full { format!("<small>{}</small>", esc(&expects(k))) } else { String::new() };
            let _ = write!(x, "<tr><td>{}{under}</td><td>{}{}</td>", esc(&k.name), esc(&k.group), info(set, &k.group));
            cell(x, o.verdict, o.verdict.word(), first(&f.res, o));
            let _ = write!(x, "<td>{}</td></tr>", esc(&details(o, start, index)));
        }
        *x += "</tbody></table></div>";
    }
    if !f.res.not_for.is_empty() {
        let _ = write!(x, "<p class=\"note\">Not for this file: {}</p>", esc(&f.res.not_for.join(", ")));
    }
}

fn charts(x: &mut String, f: &FileData<'_>) {
    if !f.charts.is_empty() {
        *x += "<h2>Charts</h2>";
    }
    for c in &f.charts {
        chart(x, c, f.res.sets.len() > 1);
    }
}

/// `many`: the file has several sets, so the chart says which it is from.
fn chart(x: &mut String, c: &Chart, many: bool) {
    let from = if many { format!("{} › {}", c.set, c.check.group) } else { c.check.group.clone() };
    let (v, words) = (c.result.verdict, details(&c.result, c.full.0, c.index));
    let _ = write!(
        x,
        "<figure><figcaption><div><span class=\"chip {}\">{}</span><h3>{}</h3><i>{}</i></div>{}<small class=\"note\">{}</small></figcaption>",
        class(v),
        v.word(),
        esc(&c.check.name),
        esc(&from),
        esc(&words),
        esc(&asks(&c.check))
    );
    if c.strips.is_empty() {
        *x += "<p class=\"note\">Nothing to draw: it reads no channel of this recording.</p></figure>";
        return;
    }
    let mut d = Svg::default();
    draw_strips(&mut d, c, 0.0, 0.0, WIDTH);
    *x += &d.finish(WIDTH, drawing_height(c), &format!("{}: {}. {words}", c.check.name, v.word()));
    let _ = write!(x, "<p class=\"note\">{}</p></figure>", esc(&notes(c)));
}
