//! Tier 2 of the decoder plugin guide: a payload plugin. The descriptor (`../descriptor/bench-packets-burst.toml`)
//! frames bench.pkt's packets, checks their CRC and un-gzips them; this plugin only turns one "burst" payload into
//! rows. A descriptor can't do that itself: a burst is one start time and then many samples at their own rate, so
//! one packet becomes many rows.
//!
//! A burst payload, little-endian: `u64 t0_us` (since the logger booted), `u32 rate_hz`, `u16 n`, `u16 reserved`,
//! then `n` × `i16` samples. `params.scale` (default 0.001) turns a sample into g.
//!
//! Power cycles: the logger's clock starts again from zero when it reboots. The host would hold every row after
//! that at the last time it had seen (time never goes backwards in a recording), so the bursts after a reboot would
//! all stack at one instant. This plugin notices the jump back and carries on just after the last sample instead,
//! and counts the boots in a channel of their own. The plugin keeps that state between calls: one instance decodes
//! one file, and its packets come in file order.

wit_bindgen::generate!({ path: "../../../crates/plugin/wit", world: "payload" });

use std::cell::Cell;

/// What a burst holds before its samples.
const HEAD: usize = 16;

thread_local! {
    /// The time of the last row given, in ns on the recording's timeline.
    static LAST_NS: Cell<Option<i64>> = const { Cell::new(None) };
    /// Added to the logger's own time: grows at each reboot so the timeline goes on.
    static OFFSET_NS: Cell<i64> = const { Cell::new(0) };
    /// How many reboots so far.
    static BOOT: Cell<u8> = const { Cell::new(0) };
}

/// A number in the params JSON (`{"scale":0.001}`), if it has one by that name.
fn param(params: &str, key: &str) -> Option<f64> {
    let at = params.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = params[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || "+-.eE".contains(c))).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// One burst's rows appended to `out`: its times on the recording's timeline, its samples in g, its boot number.
fn decode_burst(payload: &[u8], scale: f64, out: &mut (Vec<i64>, Vec<u8>, Vec<u8>)) -> Result<(), String> {
    if payload.len() < HEAD {
        return Err(format!("a burst of {} bytes is shorter than its {HEAD}-byte head", payload.len()));
    }
    let t0_us = u64::from_le_bytes(payload[0..8].try_into().unwrap()) as i64;
    let rate = u32::from_le_bytes(payload[8..12].try_into().unwrap());
    let n = u16::from_le_bytes(payload[12..14].try_into().unwrap()) as usize;
    if rate == 0 {
        return Err("a burst with a rate of 0 Hz".into());
    }
    if payload.len() < HEAD + 2 * n {
        return Err(format!("a burst says {n} samples but holds {}", (payload.len() - HEAD) / 2));
    }
    let step_ns = 1_000_000_000 / rate as i64;
    let mut t0 = t0_us * 1000 + OFFSET_NS.get();
    if let Some(last) = LAST_NS.get()
        && t0 <= last
    {
        // the logger's clock went back: a reboot. Carry on one sample after the last row.
        OFFSET_NS.set(OFFSET_NS.get() + last + step_ns - t0);
        BOOT.set(BOOT.get().saturating_add(1));
        t0 = last + step_ns;
    }
    for (m, s) in payload[HEAD..HEAD + 2 * n].as_chunks::<2>().0.iter().enumerate() {
        let v = i16::from_le_bytes(*s) as f64 * scale;
        out.0.push(t0 + m as i64 * step_ns);
        out.1.extend_from_slice(&(v as f32).to_le_bytes());
        out.2.push(BOOT.get());
    }
    LAST_NS.set(out.0.last().copied().or(LAST_NS.get()));
    Ok(())
}

struct Burst;

impl Guest for Burst {
    fn describe() -> About {
        About {
            name: "burst".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: Some("bench.pkt's vibration bursts: one start time, many samples".into()),
            // a payload plugin is found by the name a descriptor gives (`plugin = "burst"`), not by file names
            files: Vec::new(),
        }
    }

    fn packet_schema(_type_name: String, _params: String) -> Result<Schema, String> {
        // a new file: forget the last one's clock
        LAST_NS.set(None);
        OFFSET_NS.set(0);
        BOOT.set(0);
        Ok(Schema {
            channels: vec![
                Channel { name: "vibration".into(), unit: Some("g".into()), dtype: Dtype::F32 },
                Channel { name: "reboots".into(), unit: None, dtype: Dtype::U8 },
            ],
            timed: true,
        })
    }

    fn decode_packets(_type_name: String, params: String, packets: Vec<Packet>) -> Result<Rows, String> {
        let scale = param(&params, "scale").unwrap_or(0.001);
        let mut out = (Vec::new(), Vec::new(), Vec::new());
        for p in &packets {
            decode_burst(&p.payload, scale, &mut out)?;
        }
        let (time, vibration, reboots) = out;
        Ok(Rows { rows: time.len() as u32, time, columns: vec![vibration, reboots] })
    }

    fn decode_field(
        field: String,
        _params: String,
        _dtype: Dtype,
        _size: u32,
        _count: u32,
        _data: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        Err(format!("burst decodes packet types, not fields (field \"{field}\")"))
    }
}

export!(Burst);

#[cfg(test)]
mod tests {
    use super::*;

    fn burst(t0_us: u64, rate: u32, samples: &[i16]) -> Packet {
        let mut payload = t0_us.to_le_bytes().to_vec();
        payload.extend_from_slice(&rate.to_le_bytes());
        payload.extend_from_slice(&(samples.len() as u16).to_le_bytes());
        payload.extend_from_slice(&[0, 0]);
        for s in samples {
            payload.extend_from_slice(&s.to_le_bytes());
        }
        Packet { header: vec![0; 8], payload }
    }

    fn f32s(b: &[u8]) -> Vec<f32> {
        b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
    }

    #[test]
    fn a_burst_is_many_rows_at_its_own_rate() {
        Burst::packet_schema("burst".into(), "{}".into()).unwrap();
        let rows =
            Burst::decode_packets("burst".into(), r#"{"scale":0.5}"#.into(), vec![burst(1_000, 10_000, &[2, -4, 6])])
                .unwrap();
        assert_eq!(rows.rows, 3);
        assert_eq!(rows.time, [1_000_000, 1_100_000, 1_200_000]);
        assert_eq!(f32s(&rows.columns[0]), [1.0, -2.0, 3.0]);
        assert_eq!(rows.columns[1], [0, 0, 0]);
    }

    #[test]
    fn a_reboot_carries_on_after_the_last_sample() {
        Burst::packet_schema("burst".into(), "{}".into()).unwrap();
        let a = Burst::decode_packets("burst".into(), "{}".into(), vec![burst(5_000_000, 1_000, &[1, 1])]).unwrap();
        assert_eq!(a.time, [5_000_000_000, 5_001_000_000]);
        // the next call, after a reboot: the logger's clock reads 0 again
        let b = Burst::decode_packets(
            "burst".into(),
            "{}".into(),
            vec![burst(0, 1_000, &[1, 1]), burst(5_000, 1_000, &[1])],
        )
        .unwrap();
        assert_eq!(b.time, [5_002_000_000, 5_003_000_000, 5_007_000_000]);
        assert_eq!(b.columns[1], [1, 1, 1]);
        // a new file starts its clock afresh
        Burst::packet_schema("burst".into(), "{}".into()).unwrap();
        let c = Burst::decode_packets("burst".into(), "{}".into(), vec![burst(0, 1_000, &[1])]).unwrap();
        assert_eq!((c.time[0], c.columns[1][0]), (0, 0));
    }

    #[test]
    fn a_cut_burst_is_an_error_that_says_why() {
        Burst::packet_schema("burst".into(), "{}".into()).unwrap();
        let mut p = burst(0, 1_000, &[1, 2, 3]);
        p.payload.truncate(HEAD + 2);
        let e = Burst::decode_packets("burst".into(), "{}".into(), vec![p]).unwrap_err();
        assert_eq!(e, "a burst says 3 samples but holds 1");
    }
}
