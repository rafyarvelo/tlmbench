//! The binary reply to a viewport query: traces as `f32` arrays the UI views in place (no parsing), the same over
//! Tauri IPC today and over the daemon's socket and WebSocket later.
//!
//! Little-endian, every array 8-byte aligned so `Float32Array` views need no copy:
//!
//! ```text
//! header (40 B):    magic "TLMV" · u16 version · u16 flags · u32 generation · u32 trace count
//!                   · i64 origin_ns · f64 x_scale_ns · i64 built_until_ns
//! per trace (32 B): u32 channel · u32 n · u32 kind · u32 reduce_us · f32 y_min · f32 y_max · u32 d · u32 0
//!                   · f32 x[n] · f32 y[n] · u32 dashed[d] (padded to 8 bytes)
//! ```
//!
//! Header flags: bit 0, the pyramid is still being built and only samples up to `built_until_ns` are summarized
//! (the UI hatches the rest). Trace kind bits: bit 0 M4 (else raw samples), bit 1 coarse (drawn from whole
//! summaries, replaced by an exact reply), bit 2 answered from the pyramid.
//!
//! A sample's time is `origin_ns + x * x_scale_ns`. With the origin at the viewport's start and the scale at one
//! bucket, x runs over about `0..width_px`, where `f32` is exact enough at any zoom; `f32` can't hold nanoseconds
//! since the epoch. `y_min`/`y_max` cover the samples inside the viewport (NaN when there are none), for autoscale.
//! A NaN in `y` is a gap. With gaps connected there are none; `dashed` lists the points that end a connected
//! stretch (the segment from the point before is drawn dashed). `reduce_us` is how long the core took to reduce the trace (the UI's clocks are too coarse to
//! time it).
//!
//! A batch (the reply to one `view` request: every pane of a tab and the overview, under one generation) frames
//! one such message per entry, each with its own viewport and width:
//!
//! ```text
//! header (16 B):    magic "TLMB" · u16 version · u16 0 · u32 generation · u32 entry count
//! per entry (16 B): u32 id · u32 0 · u32 offset · u32 length   (the entry's TLMV message, from the batch's start)
//! messages:         back to back, each 8-byte aligned
//! ```

use crate::{Timestamp, Trace, TraceKind, Viewport};

pub const MAGIC: &[u8; 4] = b"TLMV";
pub const VERSION: u16 = 3;
pub const HEADER_BYTES: usize = 40;
pub const TRACE_HEADER_BYTES: usize = 32;

/// One channel's trace in a reply.
#[derive(Clone, Debug, PartialEq)]
pub struct WireTrace {
    pub channel: u32,
    pub kind: TraceKind,
    pub coarse: bool,
    pub from_pyramid: bool,
    pub reduce_us: u32,
    pub y_min: f32,
    pub y_max: f32,
    pub x: Vec<f32>,
    pub y: Vec<f32>,
    pub dashed: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub generation: u32,
    pub origin_ns: Timestamp,
    pub x_scale_ns: f64,
    /// Samples after this time aren't summarized yet (None: the pyramid is built, or not started).
    pub built_until: Option<Timestamp>,
    pub traces: Vec<WireTrace>,
}

/// One channel's trace to encode.
#[derive(Clone, Copy, Debug)]
pub struct Out<'a> {
    pub channel: u32,
    pub trace: &'a Trace,
    /// Time the core spent reducing it, in microseconds.
    pub reduce_us: u32,
    pub coarse: bool,
    pub from_pyramid: bool,
    /// Points that end a connected stretch (see the module docs).
    pub dashed: &'a [u32],
}

fn dashed_bytes(d: usize) -> usize {
    (4 * d).next_multiple_of(8)
}

/// Encodes traces reduced for `vp`. `built_until`: see [`Reply::built_until`].
pub fn encode(generation: u32, vp: Viewport, built_until: Option<Timestamp>, traces: &[Out]) -> Vec<u8> {
    let origin = vp.t0;
    let scale = vp.bucket_ns() as f64;
    let size = HEADER_BYTES
        + traces.iter().map(|o| TRACE_HEADER_BYTES + 8 * o.trace.len() + dashed_bytes(o.dashed.len())).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&u16::from(built_until.is_some()).to_le_bytes());
    out.extend_from_slice(&generation.to_le_bytes());
    out.extend_from_slice(&(traces.len() as u32).to_le_bytes());
    out.extend_from_slice(&origin.to_le_bytes());
    out.extend_from_slice(&scale.to_le_bytes());
    out.extend_from_slice(&built_until.unwrap_or(i64::MAX).to_le_bytes());
    for &Out { channel, trace: t, reduce_us, coarse, from_pyramid, dashed } in traces {
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for (&ts, &y) in t.t.iter().zip(&t.y) {
            if !y.is_nan() && (vp.t0..vp.t1).contains(&ts) {
                lo = lo.min(y);
                hi = hi.max(y);
            }
        }
        if lo > hi {
            (lo, hi) = (f32::NAN, f32::NAN);
        }
        out.extend_from_slice(&channel.to_le_bytes());
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        let kind = u32::from(t.kind == TraceKind::M4) | u32::from(coarse) << 1 | u32::from(from_pyramid) << 2;
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&reduce_us.to_le_bytes());
        out.extend_from_slice(&lo.to_le_bytes());
        out.extend_from_slice(&hi.to_le_bytes());
        out.extend_from_slice(&(dashed.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for &ts in &t.t {
            out.extend_from_slice(&(((ts as i128 - origin as i128) as f64 / scale) as f32).to_le_bytes());
        }
        for &y in &t.y {
            out.extend_from_slice(&y.to_le_bytes());
        }
        for &d in dashed {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out.resize(out.len() + dashed_bytes(dashed.len()) - 4 * dashed.len(), 0);
    }
    debug_assert_eq!(out.len(), size);
    out
}

/// Decodes a reply (tests, and Rust clients of the daemon later).
pub fn decode(b: &[u8]) -> Option<Reply> {
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    let f32_at = |o: usize| Some(f32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if b.get(..4)? != MAGIC || u16::from_le_bytes(b.get(4..6)?.try_into().ok()?) != VERSION {
        return None;
    }
    let generation = u32_at(8)?;
    let count = u32_at(12)? as usize;
    let origin_ns = i64::from_le_bytes(b.get(16..24)?.try_into().ok()?);
    let x_scale_ns = f64::from_le_bytes(b.get(24..32)?.try_into().ok()?);
    let building = u16::from_le_bytes(b.get(6..8)?.try_into().ok()?) & 1 == 1;
    let until = i64::from_le_bytes(b.get(32..40)?.try_into().ok()?);
    let mut traces = Vec::with_capacity(count.min(1024));
    let mut o = HEADER_BYTES;
    for _ in 0..count {
        let n = u32_at(o + 4)? as usize;
        let d = u32_at(o + 24)? as usize;
        let floats = |at: usize| (0..n).map(|i| f32_at(at + 4 * i)).collect::<Option<Vec<f32>>>();
        traces.push(WireTrace {
            channel: u32_at(o)?,
            kind: if u32_at(o + 8)? & 1 == 1 { TraceKind::M4 } else { TraceKind::Raw },
            coarse: u32_at(o + 8)? & 2 != 0,
            from_pyramid: u32_at(o + 8)? & 4 != 0,
            reduce_us: u32_at(o + 12)?,
            y_min: f32_at(o + 16)?,
            y_max: f32_at(o + 20)?,
            x: floats(o + TRACE_HEADER_BYTES)?,
            y: floats(o + TRACE_HEADER_BYTES + 4 * n)?,
            dashed: (0..d).map(|i| u32_at(o + TRACE_HEADER_BYTES + 8 * n + 4 * i)).collect::<Option<Vec<u32>>>()?,
        });
        o += TRACE_HEADER_BYTES + 8 * n + dashed_bytes(d);
    }
    let built_until = building.then_some(until);
    (o == b.len()).then_some(Reply { generation, origin_ns, x_scale_ns, built_until, traces })
}

pub const BATCH_MAGIC: &[u8; 4] = b"TLMB";
pub const BATCH_VERSION: u16 = 1;
pub const BATCH_HEADER_BYTES: usize = 16;
pub const BATCH_ENTRY_BYTES: usize = 16;

/// The replies of one batch, by entry id, in request order.
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub generation: u32,
    pub entries: Vec<(u32, Reply)>,
}

/// Frames encoded replies (see [`encode`]) as one batch: `(id, message)` per entry.
pub fn encode_batch(generation: u32, entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let table = BATCH_HEADER_BYTES + BATCH_ENTRY_BYTES * entries.len();
    let mut out = Vec::with_capacity(table + entries.iter().map(|(_, m)| m.len().next_multiple_of(8)).sum::<usize>());
    out.extend_from_slice(BATCH_MAGIC);
    out.extend_from_slice(&BATCH_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&generation.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut at = table;
    for (id, m) in entries {
        for v in [*id, 0, at as u32, m.len() as u32] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        at += m.len().next_multiple_of(8);
    }
    for (_, m) in entries {
        out.extend_from_slice(m);
        out.resize(out.len().next_multiple_of(8), 0);
    }
    out
}

/// Decodes a batch and every reply in it.
pub fn decode_batch(b: &[u8]) -> Option<Batch> {
    let u32_at = |o: usize| Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?));
    if b.get(..4)? != BATCH_MAGIC || u16::from_le_bytes(b.get(4..6)?.try_into().ok()?) != BATCH_VERSION {
        return None;
    }
    let (generation, count) = (u32_at(8)?, u32_at(12)? as usize);
    let mut entries = Vec::with_capacity(count.min(1024));
    for k in 0..count {
        let e = BATCH_HEADER_BYTES + BATCH_ENTRY_BYTES * k;
        let (id, at, len) = (u32_at(e)?, u32_at(e + 8)? as usize, u32_at(e + 12)? as usize);
        if !at.is_multiple_of(8) {
            return None;
        }
        entries.push((id, decode(b.get(at..at.checked_add(len)?)?)?));
    }
    Some(Batch { generation, entries })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RateTimes, Times, m4};

    #[test]
    fn round_trip() {
        let n = 100_001;
        let times = RateTimes::from_rate(1_767_225_600_000_000_000, 10_000.0, n);
        let values: Vec<f32> = (0..n).map(|i| if i == 500 { f32::NAN } else { (i as f32 * 0.01).sin() }).collect();
        let vp = Viewport { t0: times.at(10), t1: times.at(90_000), width_px: 777, raw_max: 0 };
        let a = m4(&times, &values, vp);
        let raw_vp = Viewport { t0: times.at(10), t1: times.at(30), width_px: 777, raw_max: 0 };
        let b = m4(&times, &values, raw_vp);
        let outs = [
            Out { channel: 3, trace: &a, reduce_us: 1234, coarse: true, from_pyramid: true, dashed: &[] },
            Out { channel: 9, trace: &b, reduce_us: 5, coarse: false, from_pyramid: false, dashed: &[1, 2, 5] },
        ];
        let bytes = encode(42, vp, Some(vp.t0 + 99), &outs);
        assert_eq!(bytes.len() % 8, 0);
        let r = decode(&bytes).unwrap();
        assert_eq!((r.generation, r.origin_ns, r.x_scale_ns), (42, vp.t0, vp.bucket_ns() as f64));
        assert_eq!(r.built_until, Some(vp.t0 + 99));
        assert_eq!((&r.traces[0].dashed[..], &r.traces[1].dashed[..]), (&[][..], &[1, 2, 5][..]));
        assert!(r.traces[0].coarse && r.traces[0].from_pyramid && !r.traces[1].coarse && !r.traces[1].from_pyramid);
        assert_eq!(r.traces.len(), 2);
        let w = &r.traces[0];
        assert_eq!((w.channel, w.kind, w.reduce_us, w.x.len()), (3, TraceKind::M4, 1234, a.len()));
        // times come back to within a bucket's millionth
        for (x, &t) in w.x.iter().zip(&a.t) {
            let back = r.origin_ns as f64 + *x as f64 * r.x_scale_ns;
            assert!((back - t as f64).abs() <= r.x_scale_ns * 1e-3, "{back} vs {t}");
        }
        assert!(w.y.iter().zip(&a.y).all(|(p, q)| p == q || (p.is_nan() && q.is_nan())));
        assert!(w.y_min >= -1.0 && w.y_max <= 1.0 && w.y_min < w.y_max);
        assert_eq!(r.traces[1].kind, TraceKind::Raw);
        assert_eq!(r.traces[1].y, b.y);
    }

    #[test]
    fn batch_round_trip() {
        let times = RateTimes::from_rate(1_767_225_600_000_000_000, 1000.0, 50_000);
        let values: Vec<f32> = (0..50_000).map(|i| (i as f32 * 0.02).cos()).collect();
        let (a, b) = (
            Viewport { t0: times.at(100), t1: times.at(40_000), width_px: 640, raw_max: 0 },
            Viewport { t0: times.at(100), t1: times.at(40_000), width_px: 311, raw_max: 0 },
        );
        let whole = Viewport { t0: times.at(0), t1: times.at(49_999) + 1, width_px: 1200, raw_max: 0 };
        let (ta, tb, tw) = (m4(&times, &values, a), m4(&times, &values, b), m4(&times, &values, whole));
        let one = |vp, t: &Trace, ch| {
            let out = Out { channel: ch, trace: t, reduce_us: 7, coarse: false, from_pyramid: true, dashed: &[] };
            encode(9, vp, None, &[out])
        };
        // the second pane has three channels: odd lengths keep every message 8-byte aligned anyway
        let three = encode(
            9,
            b,
            Some(b.t0 + 5),
            &[0, 1, 2].map(|ch| Out {
                channel: ch,
                trace: &tb,
                reduce_us: 1,
                coarse: true,
                from_pyramid: false,
                dashed: &[],
            }),
        );
        let parts = vec![(1, one(a, &ta, 4)), (2, three), (u32::MAX, one(whole, &tw, 4))];
        let bytes = encode_batch(9, &parts);
        assert_eq!(bytes.len() % 8, 0);
        let got = decode_batch(&bytes).unwrap();
        assert_eq!(got.generation, 9);
        let ids: Vec<u32> = got.entries.iter().map(|e| e.0).collect();
        assert_eq!(ids, [1, 2, u32::MAX]);
        for ((_, r), (_, m)) in got.entries.iter().zip(&parts) {
            assert_eq!(Some(r), decode(m).as_ref());
        }
        assert_eq!(got.entries[1].1.traces.len(), 3);
        assert_eq!(got.entries[1].1.x_scale_ns, b.bucket_ns() as f64);
        assert_eq!(got.entries[2].1.traces[0].y.len(), tw.len());
        assert_eq!(decode_batch(&encode_batch(3, &[])), Some(Batch { generation: 3, entries: vec![] }));
        assert!(decode_batch(&bytes[..bytes.len() - 8]).is_none());
        assert!(decode_batch(&parts[0].1).is_none(), "a lone reply isn't a batch");
    }

    /// A small batch kept as a file: the app's UI tests decode it with wire.ts and their fake core must encode the
    /// same bytes from the same traces (app/ui/tests/t_wire.mjs). `TLMBENCH_BLESS=1` rewrites it after a format change.
    #[test]
    fn golden_batch() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/wire-batch.bin");
        let t0 = 1_767_225_600_000_000_123;
        let pane = Viewport { t0, t1: t0 + 10_000, width_px: 4, raw_max: 0 };
        let m4 = Trace {
            kind: TraceKind::M4,
            bucket_ns: pane.bucket_ns(),
            t: vec![t0 - 500, t0, t0 + 2500, t0 + 7499, t0 + 10_000],
            y: vec![1.5, -2.0, f32::NAN, 3.25, 0.5],
        };
        let raw = Trace {
            kind: TraceKind::Raw,
            bucket_ns: pane.bucket_ns(),
            t: vec![t0 + 1000, t0 + 9000],
            y: vec![-1.0, 1.0],
        };
        let ov = Viewport { t0: 0, t1: 1000, width_px: 3, raw_max: 0 };
        let flat = Trace { kind: TraceKind::Raw, bucket_ns: ov.bucket_ns(), t: vec![0, 999], y: vec![4.0, 4.0] };
        let bytes = encode_batch(
            7,
            &[
                (
                    0,
                    encode(
                        7,
                        pane,
                        Some(t0 + 5000),
                        &[
                            Out {
                                channel: 2,
                                trace: &m4,
                                reduce_us: 11,
                                coarse: true,
                                from_pyramid: true,
                                dashed: &[],
                            },
                            Out {
                                channel: 5,
                                trace: &raw,
                                reduce_us: 3,
                                coarse: false,
                                from_pyramid: false,
                                dashed: &[1, 2, 3],
                            },
                        ],
                    ),
                ),
                (
                    u32::MAX,
                    encode(
                        7,
                        ov,
                        None,
                        &[Out {
                            channel: 0,
                            trace: &flat,
                            reduce_us: 1,
                            coarse: false,
                            from_pyramid: true,
                            dashed: &[],
                        }],
                    ),
                ),
            ],
        );
        if std::env::var_os("TLMBENCH_BLESS").is_some() {
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).expect("the fixture (TLMBENCH_BLESS=1 writes it)"), bytes);
    }

    #[test]
    fn rejects_truncated_or_foreign_bytes() {
        let bytes = encode(1, Viewport { t0: 0, t1: 10, width_px: 10, raw_max: 0 }, None, &[]);
        assert_eq!(decode(&bytes).map(|r| r.built_until), Some(None));
        assert!(decode(&bytes[..39]).is_none());
        assert!(decode(b"NOPE").is_none());
    }

    /// A reply of two traces, one with dashed points, and a batch of two of them.
    fn sample_bytes() -> (Vec<u8>, Vec<u8>) {
        let vp = Viewport { t0: 1_000, t1: 2_000, width_px: 4, raw_max: 0 };
        let t = Trace {
            kind: TraceKind::Raw,
            bucket_ns: vp.bucket_ns(),
            t: vec![1_100, 1_500, 1_900],
            y: vec![1.0, 2.0, 3.0],
        };
        let one = encode(
            5,
            vp,
            Some(1_700),
            &[
                Out { channel: 1, trace: &t, reduce_us: 2, coarse: false, from_pyramid: false, dashed: &[1] },
                Out { channel: 2, trace: &t, reduce_us: 3, coarse: true, from_pyramid: true, dashed: &[] },
            ],
        );
        let batch = encode_batch(5, &[(7, one.clone()), (8, one.clone())]);
        (one, batch)
    }

    #[test]
    fn a_reply_cut_anywhere_is_refused() {
        let (one, _) = sample_bytes();
        assert!(decode(&one).is_some());
        for n in 0..one.len() {
            assert!(decode(&one[..n]).is_none(), "{n} of {} bytes", one.len());
        }
        // a stray byte after the last trace is refused too
        let mut more = one.clone();
        more.push(0);
        assert!(decode(&more).is_none());
    }

    #[test]
    fn a_reply_of_another_version_is_refused() {
        let (mut one, _) = sample_bytes();
        one[4] = VERSION as u8 + 1;
        assert!(decode(&one).is_none());
    }

    #[test]
    fn a_reply_that_promises_more_traces_than_it_holds_is_refused() {
        let (mut one, _) = sample_bytes();
        one[12] = 3; // the trace count
        assert!(decode(&one).is_none());
    }

    #[test]
    fn a_batch_cut_anywhere_or_with_a_bad_entry_is_refused() {
        let (one, batch) = sample_bytes();
        assert_eq!(decode_batch(&batch).map(|b| b.entries.len()), Some(2));
        for n in 0..batch.len() {
            assert!(decode_batch(&batch[..n]).is_none(), "{n} of {} bytes", batch.len());
        }
        // another version
        let mut v = batch.clone();
        v[4] = BATCH_VERSION as u8 + 1;
        assert!(decode_batch(&v).is_none());
        // an entry that does not start on an 8-byte boundary
        let mut unaligned = batch.clone();
        let at = u32::from_le_bytes(unaligned[24..28].try_into().unwrap()) + 4;
        unaligned[24..28].copy_from_slice(&at.to_le_bytes());
        assert!(decode_batch(&unaligned).is_none());
        // an entry that runs past the end
        let mut long = batch.clone();
        long[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_batch(&long).is_none());
        // an entry that is not a reply
        let mut junk = batch.clone();
        let at = u32::from_le_bytes(junk[24..28].try_into().unwrap()) as usize;
        junk[at] = b'X';
        assert!(decode_batch(&junk).is_none());
        assert_eq!(decode(&one).map(|r| r.traces.len()), Some(2));
    }

    #[test]
    fn the_range_with_no_real_value_has_a_nan_range_and_a_trace_outside_the_view_is_left_out_of_it() {
        let vp = Viewport { t0: 1_000, t1: 2_000, width_px: 4, raw_max: 0 };
        let t = Trace {
            kind: TraceKind::Raw,
            bucket_ns: vp.bucket_ns(),
            t: vec![500, 1_500, 2_500, 1_600],
            y: vec![-100.0, f32::NAN, 100.0, f32::NAN],
        };
        let r = decode(&encode(
            1,
            vp,
            None,
            &[Out { channel: 0, trace: &t, reduce_us: 0, coarse: false, from_pyramid: false, dashed: &[] }],
        ))
        .unwrap();
        // the only samples in view are gaps, and the two real ones are outside it
        assert!(r.traces[0].y_min.is_nan() && r.traces[0].y_max.is_nan());
        assert_eq!(r.built_until, None);
        let t = Trace {
            kind: TraceKind::Raw,
            bucket_ns: vp.bucket_ns(),
            t: vec![500, 1_500, 2_500],
            y: vec![-100.0, 4.0, 100.0],
        };
        let r = decode(&encode(
            1,
            vp,
            None,
            &[Out { channel: 0, trace: &t, reduce_us: 0, coarse: false, from_pyramid: false, dashed: &[] }],
        ))
        .unwrap();
        assert_eq!((r.traces[0].y_min, r.traces[0].y_max), (4.0, 4.0), "the autoscale range covers the view only");
    }
}
