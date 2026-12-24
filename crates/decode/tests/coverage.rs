//! How files are read where only one line of a reader decides: a CSV's time units and column choices, a counter of every
//! integer type, every type in the descriptor form's preview, and packet files that are damaged or start their time over.

use std::path::Path;

use tlmbench_core::Recording;
use tlmbench_decode::csv::{inspect, inspect_file};
use tlmbench_decode::descriptor::{Descriptor, discover};
use tlmbench_decode::preview::preview;
use tlmbench_decode::profile::{ColumnChoice, ColumnKind, ImportProfile, RateChoice, TimeChoice};
use tlmbench_decode::{OpenOptions, open};

const S: i64 = 1_000_000_000;

fn times(r: &dyn Recording) -> Vec<i64> {
    (0..r.info().samples).map(|i| r.time_at(i)).collect()
}

fn values(r: &dyn Recording, name: &str) -> Vec<f64> {
    let c = r.info().channels.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no channel {name}"));
    let (scale, offset) = r.scale_offset(c);
    r.read(c, 0, r.info().samples).to_f64(scale, offset)
}

fn csv(dir: &Path, text: &str, profile: Option<ImportProfile>) -> tlmbench_decode::Result<Box<dyn Recording>> {
    let file = dir.join(format!("{}.csv", blake(text)));
    std::fs::write(&file, text).unwrap();
    open(&file, &OpenOptions { profile, cache_dir: Some(dir.join("cache")), ..Default::default() })
}

fn blake(t: &str) -> usize {
    t.bytes().fold(7usize, |h, b| h.wrapping_mul(31).wrapping_add(b.into()))
}

fn time_in(name: &str, unit: Option<&str>) -> Option<ImportProfile> {
    let time = TimeChoice::Column { name: name.into(), unit: unit.map(Into::into) };
    Some(ImportProfile { time, ..Default::default() })
}

#[test]
fn a_chosen_time_column_is_read_in_the_unit_it_says() {
    let dir = tempfile::tempdir().unwrap();
    let text = "tick,v\n0,1\n1500,2\n4000,3\n";
    for (unit, ns) in [("s", S), ("sec", S), ("Seconds", S), ("ms", 1_000_000), ("us", 1000), ("µs", 1000), ("ns", 1)]
    {
        let r = csv(dir.path(), text, time_in("tick", Some(unit))).unwrap();
        assert_eq!(times(r.as_ref()), [0, 1500 * ns, 4000 * ns], "{unit}");
    }
    let e = csv(dir.path(), text, time_in("tick", Some("fortnights"))).err().unwrap().to_string();
    assert!(e.contains("fortnights"), "{e}");
    let e = csv(dir.path(), text, time_in("tock", None)).err().unwrap().to_string();
    assert!(e.contains("\"tock\""), "{e}");
    // dates as text, chosen though the column's name doesn't say time
    let dates = "logged,v\n2026-01-01T00:00:00Z,1\n2026-01-01T00:00:01.5Z,2\n";
    let r = csv(dir.path(), dates, time_in("logged", Some("iso"))).unwrap();
    assert_eq!(r.time_at(1) - r.time_at(0), 1_500_000_000);
}

#[test]
fn a_time_column_put_aside_and_a_text_column_called_a_number() {
    let dir = tempfile::tempdir().unwrap();
    let text = "time,other,mark\n0,10,1\n1,20,x\n2,30,3\n";
    // another column is the time: the detected one is an ordinary channel again
    let r = csv(dir.path(), text, time_in("other", None)).unwrap();
    assert_eq!(times(r.as_ref()), [10 * S, 20 * S, 30 * S]);
    assert_eq!(values(r.as_ref(), "time"), [0.0, 1.0, 2.0]);
    // no time at all: rows by number, at a rate when one is given
    let p = |rate| Some(ImportProfile { rate, ..Default::default() });
    let r = csv(dir.path(), text, p(RateChoice::Assume { hz: 4.0 })).unwrap();
    assert_eq!((times(r.as_ref()), values(r.as_ref(), "time")), (vec![0, S / 4, S / 2], vec![0.0, 1.0, 2.0]));
    // a column with one odd cell, read as numbers because the person said so: the odd cell is missing, not a label
    let number = ColumnChoice { source: "mark".into(), kind: Some(ColumnKind::Number), ..Default::default() };
    let r = csv(dir.path(), text, Some(ImportProfile { columns: vec![number], ..Default::default() })).unwrap();
    let v = values(r.as_ref(), "mark");
    assert!(v[0] == 1.0 && v[1].is_nan() && v[2] == 3.0, "{v:?}");
}

#[test]
fn the_import_dialog_sees_the_unit_the_rate_and_about_how_many_rows() {
    let of = |text: &str| inspect(text.as_bytes(), text.len() as u64).unwrap();
    for (text, unit, hz) in [
        ("time_us,v\n0,1\n\n2000,2\n4000,3\n", Some("us"), Some(500.0)),
        ("time_ns,v\n0,1\n4000,2\n8000,3\n", Some("ns"), Some(250_000.0)),
        ("time,v\n2026-01-01T00:00:00Z,1\n2026-01-01T00:00:02Z,2\n2026-01-01T00:00:04Z,3\n", Some("iso"), Some(0.5)),
        ("a,b\n5,1\n5,2\n4,3\n", None, None),
    ] {
        let i = of(text);
        assert_eq!((i.time_unit, i.rate_hz, i.rows, i.rows_exact), (unit, hz, 3, true), "{text}");
    }
    // a file longer than what is read: the rows are an estimate, from whole lines only
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("long.csv");
    let mut text = String::from("time,v\n");
    (0..600_000).for_each(|i| text += &format!("{i:06},{:03}\n", i % 1000));
    std::fs::write(&file, &text).unwrap();
    let i = inspect_file(&file).unwrap();
    assert!(!i.rows_exact && (599_000..601_000).contains(&i.rows), "{} rows", i.rows);
    assert_eq!(i.rate_hz, Some(1.0), "the line cut at the end of what was read isn't a time");
    assert!(inspect_file(&dir.path().join("gone.csv")).unwrap_err().to_string().contains("gone.csv"));
}

/// A descriptor of one field of `dtype` that is a wrapping counter of 10 ticks a second, and a u8 channel after it.
fn counter(dtype: &str, size: usize) -> Descriptor {
    Descriptor::parse(&format!(
        "schema = 1\nrecord_size = {}\ntime = {{ source = \"counter\", field = \"n\", clock_hz = 10.0, wraps_at = 100 }}\n\
         fields = [{{ name = \"n\", type = \"{dtype}\", offset = 0 }}, {{ name = \"v\", type = \"u8\", offset = {size} }}]\n",
        size + 1
    ))
    .unwrap()
}

#[test]
fn a_counter_of_any_integer_type_unwraps() {
    let dir = tempfile::tempdir().unwrap();
    for (dtype, size) in [("i8", 1), ("u8", 1), ("i16", 2), ("u16", 2), ("i32", 4), ("u32", 4), ("i64", 8), ("u64", 8)]
    {
        // 0, 25, 50, 75, then around again
        let mut b = Vec::new();
        for k in 0..12u64 {
            b.extend(&(k * 25 % 100).to_le_bytes()[..size]);
            b.push(k as u8);
        }
        let desc = dir.path().join(format!("{dtype}.toml"));
        std::fs::write(&desc, counter(dtype, size).to_toml()).unwrap();
        let file = dir.path().join(format!("{dtype}.bin"));
        std::fs::write(&file, &b).unwrap();
        let opts =
            OpenOptions { descriptor: Some(desc), cache_dir: Some(dir.path().join("cache")), ..Default::default() };
        let r = open(&file, &opts).unwrap();
        let want: Vec<i64> = (0..12).map(|k| k * 5 * S / 2).collect();
        assert_eq!(times(r.as_ref()), want, "{dtype}");
        // the form's preview says the same of the first records
        let p = preview(&b, &counter(dtype, size));
        assert_eq!(
            p.rows.iter().map(|r| r.time.unwrap()).collect::<Vec<_>>(),
            (0..8).map(|k| f64::from(k) * 2.5).collect::<Vec<_>>(),
            "{dtype}"
        );
    }
}

#[test]
fn the_form_previews_every_type_in_both_byte_orders() {
    let types = [
        ("i8", 1),
        ("i16", 2),
        ("i32", 4),
        ("i64", 8),
        ("u8", 1),
        ("u16", 2),
        ("u32", 4),
        ("u64", 8),
        ("f32", 4),
        ("f64", 8),
    ];
    for big in [false, true] {
        let (mut fields, mut record, mut at) = (Vec::new(), Vec::new(), 0);
        for (t, size) in types {
            fields.push(format!("{{ name = \"{t}\", type = \"{t}\", offset = {at} }}"));
            let minus = !t.starts_with('u');
            let mut b = match t {
                "f32" => (-1.5f32).to_le_bytes().to_vec(),
                "f64" => (-1.5f64).to_le_bytes().to_vec(),
                _ => (if minus { -3i64 } else { 3 }).to_le_bytes()[..size].to_vec(),
            };
            if big {
                b.reverse();
            }
            record.extend(b);
            at += size;
        }
        let d = Descriptor::parse(&format!(
            "schema = 1\nendian = \"{}\"\nrecord_size = {at}\nfields = [{}]\n",
            if big { "big" } else { "little" },
            fields.join(", ")
        ))
        .unwrap();
        let p = preview(&record, &d);
        let want = [-3.0, -3.0, -3.0, -3.0, 3.0, 3.0, 3.0, 3.0, -1.5, -1.5].map(Some);
        assert_eq!((p.rows.len(), &p.rows[0].values[..]), (1, &want[..]), "big: {big}");
    }
}

#[test]
fn the_form_reads_a_time_in_seconds_with_its_fraction_and_points_packet_types_to_the_file() {
    let d = Descriptor::parse(
        "schema = 1\nrecord_size = 9\ntime = { source = \"field\", field = \"t\", unit = \"s\" }\n\
         fields = [{ name = \"t\", type = \"f64\", offset = 0 }, { name = \"v\", type = \"u8\", offset = 8 }]\n",
    )
    .unwrap();
    let b: Vec<u8> = [0.25f64, 1.75].iter().flat_map(|t| [t.to_le_bytes().to_vec(), vec![9]].concat()).collect();
    let p = preview(&b, &d);
    assert_eq!(p.rows.iter().map(|r| r.time).collect::<Vec<_>>(), [Some(0.25), Some(1.75)]);
    let d = Descriptor::parse(
        "schema = 1\n[packets]\nsync = \"A55A\"\nheader_size = 3\nid = { offset = 2, type = \"u8\" }\n\
         [[packet_types]]\nid = 1\nname = \"a\"\nrecord_size = 1\nfields = [{ name = \"v\", type = \"u8\", offset = 3 }]\n",
    )
    .unwrap();
    let p = preview(&[0xA5, 0x5A, 1, 7], &d);
    assert!(p.rows.is_empty() && p.error.unwrap().contains("each opens as its own recording"));
}

#[test]
fn a_descriptor_says_what_is_wrong_with_it() {
    let e = |body: &str| {
        let text = format!("schema = 1\nrecord_size = 8\n{body}");
        match Descriptor::parse(&text).and_then(|d| d.validate()) {
            Err(e) => e.to_string(),
            Ok(()) => panic!("accepted: {body}"),
        }
    };
    let field = |name: &str, t: &str, at: u32| format!("{{ name = \"{name}\", type = \"{t}\", offset = {at} }}");
    assert!(e("").contains("no fields"));
    let x = e(&format!("sequence = \"v\"\nfields = [{}]", field("v", "f32", 0)));
    assert!(x.contains("must be an integer type"), "{x}");
    let x = e(&format!("time = {{ source = \"field\", field = \"t\" }}\nfields = [{}]", field("t", "u32", 0)));
    assert!(x.contains("no channels"), "{x}");
    let x = e(&format!("fields = [{}]", field("v", "f64", 4)));
    assert!(x.contains("f64 at offset 4") && x.contains("runs past"), "{x}");
    let x = e("fields = [{ name = \"v\", type = \"f32\", offset = 4, plugin = \"p\", size = 6 }]");
    assert!(x.contains("6 bytes at offset 4"), "{x}");
}

#[test]
fn a_descriptor_that_does_not_read_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let decoders = dir.path().join(".tlmbench/decoders");
    // one that isn't a descriptor and one that can't be read as a file, both before the one that claims the file
    std::fs::create_dir_all(decoders.join("a.toml")).unwrap();
    std::fs::write(decoders.join("b.toml"), "schema = ").unwrap();
    let good =
        "schema = 1\nfiles = [\"*.bin\"]\nrecord_size = 1\nfields = [{ name = \"v\", type = \"u8\", offset = 0 }]\n";
    std::fs::write(decoders.join("c.toml"), good).unwrap();
    let found = discover(&dir.path().join("x.bin"), &dir.path().join("cache"));
    assert_eq!(found, Some(decoders.join("c.toml")));
    assert_eq!(discover(&dir.path().join("x.dat"), &dir.path().join("cache")), None);
}

/// A packet: sync, the payload's length, its bytes.
fn packet(payload: &[u8]) -> Vec<u8> {
    [&[0xEB, 0x90][..], &(payload.len() as u16).to_le_bytes(), payload].concat()
}

const TIMED: &str = "schema = 1\nrecord_size = 5\ntime = { source = \"field\", field = \"t\", unit = \"ms\" }\n\
                     fields = [{ name = \"t\", type = \"u32\", offset = 4 }, { name = \"v\", type = \"u8\", offset = 8 }]\n\
                     [packets]\nsync = \"EB90\"\nheader_size = 4\nlength = { offset = 2, type = \"u16\" }\n";

fn record(ms: u32, v: u8) -> Vec<u8> {
    [&ms.to_le_bytes()[..], &[v]].concat()
}

fn packets(dir: &Path, name: &str, toml: &str, bytes: &[u8]) -> Box<dyn Recording> {
    let (desc, file) = (dir.join(format!("{name}.toml")), dir.join(format!("{name}.bin")));
    std::fs::write(&desc, toml).unwrap();
    std::fs::write(&file, bytes).unwrap();
    open_packets(dir, name)
}

/// Opens what `packets` wrote. It isn't written again: a recording keeps its file mapped, and Windows refuses to write one
/// that is; it would also be a new file to the cache, whose kept index would then not be read.
fn open_packets(dir: &Path, name: &str) -> Box<dyn Recording> {
    let (desc, file) = (dir.join(format!("{name}.toml")), dir.join(format!("{name}.bin")));
    open(&file, &OpenOptions { descriptor: Some(desc), cache_dir: Some(dir.join("cache")), ..Default::default() })
        .unwrap()
}

#[test]
fn a_packet_that_does_not_decompress_is_left_out_and_said() {
    let dir = tempfile::tempdir().unwrap();
    let toml = format!("{TIMED}compression = \"zstd\"\n");
    let whole = |ms: u32| packet(&zstd::encode_all(&record(ms, ms as u8)[..], 3).unwrap());
    let mut bytes = [whole(1), whole(2)].concat();
    bytes.extend(packet(b"not zstd at all"));
    bytes.extend([1, 2, 3]); // and noise before the next one's sync word
    bytes.extend(whole(4));
    let r = packets(dir.path(), "z", &toml, &bytes);
    assert_eq!(
        (times(r.as_ref()), values(r.as_ref(), "v")),
        (vec![1_000_000, 2_000_000, 4_000_000], vec![1.0, 2.0, 4.0])
    );
    let notes = r.info().notes.join(" ");
    assert!(notes.contains("1 packet"), "{notes}");
    // the same through the form, which shows the whole ones
    let p = preview(&bytes, &Descriptor::parse(&toml).unwrap());
    assert_eq!(p.rows.len(), 3);
}

#[test]
fn a_packet_logger_that_starts_its_time_over_goes_on_after_and_is_laid_out_apart() {
    let dir = tempfile::tempdir().unwrap();
    let run = |from: u32| (0..50).flat_map(move |k| packet(&record(from + k * 10, k as u8))).collect::<Vec<u8>>();
    let once = packets(dir.path(), "once", TIMED, &run(1000));
    let twice = packets(dir.path(), "twice", TIMED, &[run(1000), run(0)].concat());
    let t = times(twice.as_ref());
    assert_eq!(t.len(), 100);
    assert!(t.windows(2).all(|w| w[0] < w[1]), "the second run is after the first: {t:?}");
    assert_eq!(t[51] - t[50], 10_000_000);
    // a time in the second run is found there, through the same search a view makes
    for i in [0, 49, 50, 51, 99] {
        assert_eq!(twice.lower_bound(t[i]), i);
        assert_eq!(twice.lower_bound(t[i] - 1), i);
    }
    assert_eq!(twice.lower_bound(t[99] + 1), 100);
    assert_ne!(once.layout_id(), twice.layout_id(), "its summaries aren't the ones of a file read without a restart");
    // read again, from its kept index
    let again = open_packets(dir.path(), "twice");
    assert_eq!(times(again.as_ref()), t);
    assert!(again.info().notes.iter().any(|n| n.contains("back")), "{:?}", again.info().notes);
}
