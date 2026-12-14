//! An opened recording: what it holds, and its channels reduced for a viewport.

use std::fmt::Debug;
use std::path::PathBuf;

use serde::Serialize;

use crate::chunks::{Chunk, Held};
use crate::gaps::GapIndex;
use crate::mask::{Mask, Masked};
use crate::pyramid::{self, Pyramid, Stats, Summary};
use crate::{Column, Samples, TimeIndex, Times, Timestamp, Trace, Value, Viewport};

/// Where a recording's sample times come from.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TimeSource {
    /// A timestamp per sample, from this column or field.
    Column { name: String },
    /// A fixed sample rate: nothing is stored per sample.
    Rate { hz: f64 },
    /// No time at all: the x axis is the sample number (one per second of "time" until a rate is given).
    Index,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelInfo {
    pub name: String,
    pub unit: Option<String>,
    /// Stored type: f32, f64, i16, …
    pub dtype: &'static str,
    /// A group label from an import profile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// A text channel's texts: value `k` shows as `labels[k]` (a CSV text column, D-ingest-12).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecordingInfo {
    pub path: PathBuf,
    /// Format name, e.g. "tlmbench reference" or "CSV".
    pub format: String,
    /// The packet type, for a file that opens as one recording per type (`flight.bin · gps`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub samples: usize,
    pub time: TimeSource,
    /// First and last sample times (None when there are no samples).
    pub t_first: Option<Timestamp>,
    pub t_last: Option<Timestamp>,
    pub channels: Vec<ChannelInfo>,
    /// Columns or fields that hold no plottable numbers (text, for now), left out of `channels`.
    pub skipped: Vec<String>,
    /// What a person should know about how the file was read (time that goes backwards, for one): shown when it opens.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// A computation over one channel, run with its concrete time and sample types (see [`Channels::dispatch`]).
pub trait ChannelOp {
    type Out;
    fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Self::Out;
}

/// A computation over a recording's sample times.
pub trait TimesOp {
    type Out;
    fn run<T: Times + ?Sized>(self, times: &T) -> Self::Out;
}

/// What a decoder implements: its channels as concrete types. Every `Channels` is a [`Recording`].
pub trait Channels: Send + Sync + Debug {
    /// What the recording holds (the [`Recording::info`] of every `Channels`).
    fn describe(&self) -> &RecordingInfo;

    /// Runs `op` over channel `channel`'s stored values (before scale and offset).
    fn dispatch<O: ChannelOp>(&self, channel: usize, op: O) -> O::Out;

    /// [`Channels::dispatch`], reading values through the chunks in `held` where a decoder stores the channel other
    /// than as a contiguous array (see [`Channels::chunked`]).
    fn dispatch_held<O: ChannelOp>(&self, channel: usize, _held: &Held, op: O) -> O::Out {
        self.dispatch(channel, op)
    }

    /// Whether channel `channel` is stored other than as a contiguous native array (interleaved, big-endian or
    /// misaligned), so queries read it faster from decoded chunks.
    fn chunked(&self, _channel: usize) -> bool {
        false
    }

    /// Chunks `chunks` of each of `channels` (chunked ones), decoded: `out[i][j]` is chunk `chunks.start + j` of
    /// `channels[i]`. A decoder reads each block of records once for every channel.
    fn decode_chunks(&self, channels: &[usize], chunks: std::ops::Range<usize>) -> Vec<Vec<Chunk>> {
        assert!(channels.is_empty() || chunks.is_empty(), "this decoder has no chunked channels");
        channels.iter().map(|_| Vec::new()).collect()
    }

    /// Gives a time column its chunk index (see [`TimeIndex`]): searches for a time then read one chunk of it.
    /// Decoders without a time column ignore it.
    fn set_time_index(&self, _index: TimeIndex) {}

    /// Runs `op` over the sample times.
    fn dispatch_times<O: TimesOp>(&self, op: O) -> O::Out;

    /// The scale and offset applied to channel `channel`'s stored values: shown = stored × scale + offset.
    fn transform(&self, _channel: usize) -> (f64, f64) {
        (1.0, 0.0)
    }

    /// Bytes that identify how the source is decoded (format and descriptor), for cache keys.
    fn layout_id(&self) -> Vec<u8>;

    /// The samples of channel `channel` a person called missing (see [`crate::adjust`]); none unless adjusted.
    fn missing_mask(&self, _channel: usize) -> Mask {
        Mask::default()
    }

    /// Hints that samples in `ranges` will be read soon: a decoder reading a cold file can fetch them all at once
    /// (in parallel) rather than fault them in one by one.
    fn prefetch(&self, _ranges: &[std::ops::Range<usize>]) {}

    /// Level-4 summaries of samples `start..end` of every channel (`start` a multiple of 256). A decoder whose
    /// channels are interleaved overrides this to read the block once for all of them.
    fn summarize_all(&self, start: usize, end: usize) -> Vec<Vec<Summary>> {
        struct Op(usize, usize);
        impl ChannelOp for Op {
            type Out = Vec<Summary>;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Vec<Summary> {
                pyramid::summarize(times, values, self.0, self.1)
            }
        }
        (0..self.describe().channels.len()).map(|c| self.dispatch(c, Op(start, end))).collect()
    }
}

/// A recording opened for reading. Every channel shares the recording's sample times. Values returned are
/// shown values (scale and offset applied) unless a method says otherwise.
pub trait Recording: Send + Sync + Debug {
    fn info(&self) -> &RecordingInfo;

    /// Channel `channel` reduced for `vp` from its raw samples.
    fn trace(&self, channel: usize, vp: Viewport) -> Trace {
        self.view(channel, vp, None, &[], &Held::default())
    }

    /// Channel `channel` reduced for `vp`, from its pyramid when given (the same result, faster), with the line
    /// broken before each sample in `breaks`. Raw samples are read through `held` where it holds them.
    fn view(&self, channel: usize, vp: Viewport, pyr: Option<&Pyramid>, breaks: &[usize], held: &Held) -> Trace;

    /// Channel `channel` reduced for `vp` from its raw samples with those in `mask` missing, the line also broken
    /// after each excluded run. Reads every sample in view: the pyramid can't tell which of its samples are left.
    fn view_masked(&self, channel: usize, vp: Viewport, mask: &Mask, breaks: &[usize], held: &Held) -> Trace;

    /// [`Recording::stats`] of samples `a..b` without those in `mask`: the pyramid answers each kept stretch.
    fn stats_masked(&self, channel: usize, pyr: &Pyramid, a: usize, b: usize, mask: &Mask, held: &Held) -> Stats;

    /// A coarse view from the pyramid alone (see [`pyramid::m4_coarse`]): drawn first, then replaced by
    /// [`Recording::view`].
    fn view_coarse(&self, channel: usize, vp: Viewport, pyr: &Pyramid, breaks: &[usize], held: &Held) -> Trace;

    /// A first view from the summaries alone, reading no sample (see [`pyramid::m4_summaries`]): for views whose
    /// pixels are too narrow for [`Recording::view_coarse`], drawn first, then replaced by [`Recording::view`].
    fn view_summaries(&self, channel: usize, vp: Viewport, pyr: &Pyramid, breaks: &[usize]) -> Trace {
        struct Of<'a, R: ?Sized>(&'a R);
        impl<R: Recording + ?Sized> Times for Of<'_, R> {
            fn len(&self) -> usize {
                self.0.info().samples
            }
            fn at(&self, i: usize) -> Timestamp {
                self.0.time_at(i)
            }
            fn lower_bound(&self, t: Timestamp) -> usize {
                self.0.lower_bound(t)
            }
        }
        transformed(pyramid::m4_summaries(&Of(self), pyr, vp, breaks), self.scale_offset(channel))
    }

    /// Level-4 summaries of the stored values of samples `start..end` (see [`pyramid::summarize`]).
    fn summarize(&self, channel: usize, start: usize, end: usize) -> Vec<Summary>;

    /// See [`Channels::prefetch`].
    fn prefetch(&self, ranges: &[std::ops::Range<usize>]);

    /// [`Recording::summarize`] for every channel at once (see [`Channels::summarize_all`]).
    fn summarize_all(&self, start: usize, end: usize) -> Vec<Vec<Summary>>;

    /// Exact statistics of samples `a..b` (shown values), with raw edges read through `held`.
    fn stats(&self, channel: usize, pyr: &Pyramid, a: usize, b: usize, held: &Held) -> Stats;

    /// Shown value of sample `i`, read through `held`.
    fn value_at(&self, channel: usize, i: usize, held: &Held) -> f64;

    /// Stored values of samples `start..end` of channel `channel` (before scale and offset), in their own type.
    fn read(&self, channel: usize, start: usize, end: usize) -> Column;

    /// [`Recording::read`] through `held` where it holds the samples (chunks decoded once for several channels, see
    /// [`Recording::decode_chunks`]); a recording that holds no chunks reads in place.
    fn read_held(&self, channel: usize, start: usize, end: usize, held: &Held) -> Column {
        let _ = held;
        self.read(channel, start, end)
    }

    /// Times of samples `start..end`.
    fn read_times(&self, start: usize, end: usize) -> Vec<Timestamp>;

    /// Channel `channel`'s scale and offset: shown = stored × scale + offset.
    fn scale_offset(&self, channel: usize) -> (f64, f64);

    /// See [`Channels::chunked`].
    fn chunked(&self, channel: usize) -> bool;

    /// See [`Channels::set_time_index`].
    fn set_time_index(&self, index: TimeIndex);

    /// The chunk index of the sample times (see [`TimeIndex`]); empty for fixed-rate times.
    fn time_index(&self) -> TimeIndex;

    /// See [`Channels::decode_chunks`].
    fn decode_chunks(&self, channels: &[usize], chunks: std::ops::Range<usize>) -> Vec<Vec<Chunk>>;

    fn time_at(&self, i: usize) -> Timestamp;

    /// Index of the first sample at or after `t`.
    fn lower_bound(&self, t: Timestamp) -> usize;

    /// The gap index of the sample times (empty for fixed-rate times).
    fn gap_index(&self) -> GapIndex;

    /// Extends `gaps` over the samples from `from` on (see [`GapIndex::extend`]): a recording that grew.
    fn extend_gap_index(&self, gaps: &mut GapIndex, from: usize);

    /// See [`Channels::layout_id`].
    fn layout_id(&self) -> Vec<u8>;

    /// See [`Channels::missing_mask`].
    fn missing_mask(&self, _channel: usize) -> Mask {
        Mask::default()
    }
}

/// A channel's stored values of samples `.0` to `.1` (end excluded), in their own type ([`Recording::read`]).
struct ReadOp(usize, usize);

impl ChannelOp for ReadOp {
    type Out = Column;
    fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, _: &T, values: &S) -> Column {
        match values.slice(self.0, self.1) {
            Some(s) => Value::column(s.to_vec()),
            None => Value::column(values.range(self.0, self.1).collect()),
        }
    }
}

impl<C: Channels> Recording for C {
    fn info(&self) -> &RecordingInfo {
        Channels::describe(self)
    }

    fn view(&self, channel: usize, vp: Viewport, pyr: Option<&Pyramid>, breaks: &[usize], held: &Held) -> Trace {
        struct Op<'a> {
            vp: Viewport,
            pyr: Option<&'a Pyramid<'a>>,
            breaks: &'a [usize],
        }
        impl ChannelOp for Op<'_> {
            type Out = Trace;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Trace {
                match self.pyr {
                    Some(p) => pyramid::m4(times, values, p, self.vp, self.breaks),
                    None => crate::m4_breaking(times, values, self.vp, self.breaks),
                }
            }
        }
        let trace = self.dispatch_held(channel, held, Op { vp, pyr, breaks });
        transformed(trace, self.transform(channel))
    }

    fn view_masked(&self, channel: usize, vp: Viewport, mask: &Mask, breaks: &[usize], held: &Held) -> Trace {
        struct Op<'a> {
            vp: Viewport,
            mask: &'a Mask,
            breaks: &'a [usize],
        }
        impl ChannelOp for Op<'_> {
            type Out = Trace;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Trace {
                let masked = Masked { values, mask: self.mask };
                let (lo, hi) = (times.lower_bound(self.vp.t0), times.lower_bound(self.vp.t1));
                let mut breaks = self.breaks.to_vec();
                breaks.extend(self.mask.breaks(lo, hi));
                breaks.sort_unstable();
                breaks.dedup();
                crate::m4_breaking(times, &masked, self.vp, &breaks)
            }
        }
        let trace = self.dispatch_held(channel, held, Op { vp, mask, breaks });
        transformed(trace, self.transform(channel))
    }

    fn stats_masked(&self, channel: usize, pyr: &Pyramid, a: usize, b: usize, mask: &Mask, held: &Held) -> Stats {
        struct Op<'a>(&'a Pyramid<'a>, usize, usize, &'a Mask);
        impl ChannelOp for Op<'_> {
            type Out = Summary;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Summary {
                let Op(pyr, a, b, mask) = self;
                let kept = mask.kept(a, b);
                let mut acc: Option<Summary> = None;
                for r in kept {
                    let s = pyramid::summary_of_range(times, values, pyr, r.start, r.end);
                    acc = Some(acc.map_or(s, |x| x.merge(&s)));
                }
                // everything excluded: a summary of no samples
                acc.unwrap_or_else(|| Summary::of(times, &Masked { values, mask }, a, b))
            }
        }
        let (scale, offset) = self.transform(channel);
        Stats::from(self.dispatch_held(channel, held, Op(pyr, a, b, mask))).transformed(scale, offset)
    }

    fn view_coarse(&self, channel: usize, vp: Viewport, pyr: &Pyramid, breaks: &[usize], held: &Held) -> Trace {
        struct Op<'a> {
            vp: Viewport,
            pyr: &'a Pyramid<'a>,
            breaks: &'a [usize],
        }
        impl ChannelOp for Op<'_> {
            type Out = Trace;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Trace {
                pyramid::m4_coarse(times, values, self.pyr, self.vp, self.breaks)
            }
        }
        let trace = self.dispatch_held(channel, held, Op { vp, pyr, breaks });
        transformed(trace, self.transform(channel))
    }

    fn summarize(&self, channel: usize, start: usize, end: usize) -> Vec<Summary> {
        struct Op(usize, usize);
        impl ChannelOp for Op {
            type Out = Vec<Summary>;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Vec<Summary> {
                pyramid::summarize(times, values, self.0, self.1)
            }
        }
        self.dispatch(channel, Op(start, end))
    }

    fn summarize_all(&self, start: usize, end: usize) -> Vec<Vec<Summary>> {
        Channels::summarize_all(self, start, end)
    }

    fn prefetch(&self, ranges: &[std::ops::Range<usize>]) {
        Channels::prefetch(self, ranges)
    }

    fn stats(&self, channel: usize, pyr: &Pyramid, a: usize, b: usize, held: &Held) -> Stats {
        struct Op<'a>(&'a Pyramid<'a>, usize, usize);
        impl ChannelOp for Op<'_> {
            type Out = Summary;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Summary {
                pyramid::summary_of_range(times, values, self.0, self.1, self.2)
            }
        }
        let (scale, offset) = self.transform(channel);
        Stats::from(self.dispatch_held(channel, held, Op(pyr, a, b))).transformed(scale, offset)
    }

    fn value_at(&self, channel: usize, i: usize, held: &Held) -> f64 {
        struct Op(usize);
        impl ChannelOp for Op {
            type Out = f64;
            fn run<T: Times + ?Sized, S: Samples + ?Sized>(self, _: &T, values: &S) -> f64 {
                values.get(self.0).to_f64()
            }
        }
        let (scale, offset) = self.transform(channel);
        self.dispatch_held(channel, held, Op(i)) * scale + offset
    }

    fn read(&self, channel: usize, start: usize, end: usize) -> Column {
        self.dispatch(channel, ReadOp(start, end))
    }

    fn read_held(&self, channel: usize, start: usize, end: usize, held: &Held) -> Column {
        self.dispatch_held(channel, held, ReadOp(start, end))
    }

    fn read_times(&self, start: usize, end: usize) -> Vec<Timestamp> {
        struct Op(usize, usize);
        impl TimesOp for Op {
            type Out = Vec<Timestamp>;
            fn run<T: Times + ?Sized>(self, times: &T) -> Vec<Timestamp> {
                (self.0..self.1).map(|i| times.at(i)).collect()
            }
        }
        self.dispatch_times(Op(start, end))
    }

    fn scale_offset(&self, channel: usize) -> (f64, f64) {
        self.transform(channel)
    }

    fn chunked(&self, channel: usize) -> bool {
        Channels::chunked(self, channel)
    }

    fn decode_chunks(&self, channels: &[usize], chunks: std::ops::Range<usize>) -> Vec<Vec<Chunk>> {
        Channels::decode_chunks(self, channels, chunks)
    }

    fn set_time_index(&self, index: TimeIndex) {
        Channels::set_time_index(self, index)
    }

    fn time_index(&self) -> TimeIndex {
        struct Op;
        impl TimesOp for Op {
            type Out = TimeIndex;
            fn run<T: Times + ?Sized>(self, times: &T) -> TimeIndex {
                TimeIndex::build(times)
            }
        }
        match Channels::describe(self).time {
            TimeSource::Rate { .. } | TimeSource::Index => TimeIndex::default(),
            TimeSource::Column { .. } => self.dispatch_times(Op),
        }
    }

    fn time_at(&self, i: usize) -> Timestamp {
        struct Op(usize);
        impl TimesOp for Op {
            type Out = Timestamp;
            fn run<T: Times + ?Sized>(self, times: &T) -> Timestamp {
                times.at(self.0)
            }
        }
        self.dispatch_times(Op(i))
    }

    fn lower_bound(&self, t: Timestamp) -> usize {
        struct Op(Timestamp);
        impl TimesOp for Op {
            type Out = usize;
            fn run<T: Times + ?Sized>(self, times: &T) -> usize {
                times.lower_bound(self.0)
            }
        }
        self.dispatch_times(Op(t))
    }

    fn gap_index(&self) -> GapIndex {
        struct Op;
        impl TimesOp for Op {
            type Out = GapIndex;
            fn run<T: Times + ?Sized>(self, times: &T) -> GapIndex {
                GapIndex::build(times)
            }
        }
        match Channels::describe(self).time {
            TimeSource::Rate { .. } | TimeSource::Index => GapIndex::default(),
            TimeSource::Column { .. } => self.dispatch_times(Op),
        }
    }

    fn extend_gap_index(&self, gaps: &mut GapIndex, from: usize) {
        struct Op<'a>(&'a mut GapIndex, usize);
        impl TimesOp for Op<'_> {
            type Out = ();
            fn run<T: Times + ?Sized>(self, times: &T) {
                self.0.extend(times, self.1)
            }
        }
        if let TimeSource::Column { .. } = Channels::describe(self).time {
            self.dispatch_times(Op(gaps, from));
        }
    }

    fn missing_mask(&self, channel: usize) -> Mask {
        Channels::missing_mask(self, channel)
    }

    fn layout_id(&self) -> Vec<u8> {
        Channels::layout_id(self)
    }
}

/// Applies a channel's scale and offset to a trace's values.
fn transformed(mut trace: Trace, (scale, offset): (f64, f64)) -> Trace {
    if scale != 1.0 || offset != 0.0 {
        for y in &mut trace.y {
            *y = (*y as f64 * scale + offset) as f32;
        }
    }
    trace
}
