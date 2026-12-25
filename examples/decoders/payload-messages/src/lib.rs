//! Tier 2 of the decoder plugin guide, with a companion file: a payload plugin whose format is described by a file that
//! goes with the recording. The descriptor (`../descriptor/bench-messages.toml`) frames bench.msg's packets and names the
//! definition (`companion = "*.msgdef"`, megabytes of text); this plugin reads it once, puts split messages back together
//! and turns the ones asked for into channels.
//!
//! A packet's payload is a piece of a message: `u8 piece`, `u8 pieces`, then the piece's bytes. A whole message is
//! `u16 id`, `u64 time (µs)`, then its fields, little-endian. The definition is text:
//!
//! ```text
//! # a comment
//! MESSAGE 0x0101 ENGINE
//!   FIELD rpm u16 0 0.25 0 rpm        (name, type, byte offset, scale, offset, unit or -)
//! ```
//!
//! `params.show` says which messages to show (`"ENGINE,GPS"`), as it depends on the data. Whether a channel holds its last
//! value between its messages is the person's taste, so that is a setting: the plugin asks for a field in Settings.

wit_bindgen::generate!({ path: "../../../crates/plugin/wit", world: "asking-payload" });

use std::cell::RefCell;
use std::collections::HashMap;

use tlmbench::plugin::types::{FileNeed, Setting, SettingKind};
use tlmbench::plugin::{files, settings};

/// A message's id and time, before its fields.
const HEAD: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
}

#[derive(Debug, PartialEq)]
struct Field {
    name: String,
    kind: Kind,
    at: usize,
    scale: f64,
    offset: f64,
    unit: Option<String>,
}

/// What the definition says of one message, and where its fields' channels start.
#[derive(Debug, PartialEq)]
struct Message {
    name: String,
    fields: Vec<Field>,
    first: usize,
}

#[derive(Default)]
struct State {
    /// The messages shown, by id.
    messages: HashMap<u16, Message>,
    channels: usize,
    hold: bool,
    /// The pieces of a message so far.
    partial: Vec<u8>,
    next_piece: u8,
    /// Each channel's last value.
    last: Vec<f64>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn number(s: &str) -> Option<u16> {
    s.strip_prefix("0x").map_or_else(|| s.parse().ok(), |h| u16::from_str_radix(h, 16).ok())
}

/// The messages of the definition `text` named in `show`, in its order there. Every line is checked, wanted or not, so a
/// damaged definition says which line is wrong rather than decode something else.
fn parse(text: &str, show: &[&str]) -> Result<Vec<(u16, Message)>, String> {
    let mut found: Vec<(u16, Message)> = Vec::new();
    let mut keep = None;
    for (k, line) in text.lines().enumerate() {
        let bad = |what: &str| format!("the definition's line {}: {what}", k + 1);
        let mut w = line.split_ascii_whitespace();
        match w.next() {
            None => {}
            Some(c) if c.starts_with('#') => {}
            Some("MESSAGE") => {
                let id = w.next().and_then(number).ok_or_else(|| bad("a message needs an id"))?;
                let name = w.next().ok_or_else(|| bad("a message needs a name"))?;
                keep = show.contains(&name).then_some(found.len());
                if keep.is_some() {
                    found.push((id, Message { name: name.into(), fields: Vec::new(), first: 0 }));
                }
            }
            Some("FIELD") => {
                let mut next = |what: &str| w.next().ok_or_else(|| bad(what));
                let (name, kind, at) = (next("no name")?, next("no type")?, next("no offset")?);
                let (scale, offset, unit) = (next("no scale")?, next("no offset")?, next("no unit")?);
                let kind = match kind {
                    "u8" => Kind::U8,
                    "i16" => Kind::I16,
                    "u16" => Kind::U16,
                    "i32" => Kind::I32,
                    "u32" => Kind::U32,
                    "f32" => Kind::F32,
                    other => return Err(bad(&format!("no type {other}"))),
                };
                let at = at.parse().map_err(|_| bad("the byte offset isn't a number"))?;
                let scale = scale.parse().map_err(|_| bad("the scale isn't a number"))?;
                let offset = offset.parse().map_err(|_| bad("the offset isn't a number"))?;
                if let Some(m) = keep {
                    let unit = (unit != "-").then(|| unit.to_owned());
                    found[m].1.fields.push(Field { name: name.into(), kind, at, scale, offset, unit });
                }
            }
            Some(other) => return Err(bad(&format!("{other} isn't MESSAGE or FIELD"))),
        }
    }
    for name in show {
        if !found.iter().any(|(_, m)| m.name == *name) {
            return Err(format!("the definition has no message {name}"));
        }
    }
    Ok(found)
}

fn value(f: &Field, body: &[u8]) -> Option<f64> {
    fn take<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
        b.get(at..at + N)?.try_into().ok()
    }
    let raw = match f.kind {
        Kind::U8 => body.get(f.at).copied()? as f64,
        Kind::I16 => i16::from_le_bytes(take(body, f.at)?) as f64,
        Kind::U16 => u16::from_le_bytes(take(body, f.at)?) as f64,
        Kind::I32 => i32::from_le_bytes(take(body, f.at)?) as f64,
        Kind::U32 => u32::from_le_bytes(take(body, f.at)?) as f64,
        Kind::F32 => f32::from_le_bytes(take(body, f.at)?) as f64,
    };
    Some(raw * f.scale + f.offset)
}

impl State {
    /// Takes a packet's piece: the whole message once its last piece is here. A piece out of turn drops what it had.
    fn piece(&mut self, payload: &[u8]) -> Option<Vec<u8>> {
        let [piece, pieces, bytes @ ..] = payload else { return None };
        if *piece == 0 {
            self.partial.clear();
        } else if *piece != self.next_piece {
            self.next_piece = 0;
            return None;
        }
        self.partial.extend_from_slice(bytes);
        self.next_piece = piece + 1;
        (piece + 1 == *pieces).then(|| {
            self.next_piece = 0;
            std::mem::take(&mut self.partial)
        })
    }

    /// A whole message's row: its time, and every channel's value now (none: missing).
    fn row(&mut self, message: &[u8]) -> Option<(i64, Vec<f64>)> {
        let id = u16::from_le_bytes(message.get(..2)?.try_into().ok()?);
        let us = u64::from_le_bytes(message.get(2..HEAD)?.try_into().ok()?);
        let m = self.messages.get(&id)?;
        if !self.hold {
            self.last.fill(f64::NAN);
        }
        for (k, f) in m.fields.iter().enumerate() {
            self.last[m.first + k] = value(f, &message[HEAD..]).unwrap_or(f64::NAN);
        }
        Some((us as i64 * 1000, self.last.clone()))
    }

    fn rows(&mut self, packets: &[Packet]) -> Rows {
        let mut time = Vec::new();
        let mut columns = vec![Vec::new(); self.channels];
        for p in packets {
            let Some((t, values)) = self.piece(&p.payload).and_then(|m| self.row(&m)) else { continue };
            time.push(t);
            for (c, v) in columns.iter_mut().zip(values) {
                c.extend_from_slice(&v.to_le_bytes());
            }
        }
        Rows { rows: time.len() as u32, time, columns }
    }

    /// Ready for a new file whose definition is `text`: its channels, named `MESSAGE.field`.
    fn begin(&mut self, text: &str, params: &str, hold: bool) -> Result<Vec<Channel>, String> {
        let show = param(params, "show").ok_or("params.show says which messages to show, like \"ENGINE,GPS\"")?;
        let show: Vec<&str> = show.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        *self = State { hold, ..State::default() };
        let mut channels = Vec::new();
        for (id, mut m) in parse(text, &show)? {
            m.first = channels.len();
            channels.extend(m.fields.iter().map(|f| Channel {
                name: format!("{}.{}", m.name, f.name),
                unit: f.unit.clone(),
                dtype: Dtype::F64,
            }));
            self.messages.insert(id, m);
        }
        self.channels = channels.len();
        self.last = vec![f64::NAN; self.channels];
        Ok(channels)
    }
}

/// A text in the params JSON (`{"show":"ENGINE,GPS"}`), if it has one by that name.
fn param<'a>(params: &'a str, key: &str) -> Option<&'a str> {
    let at = params.find(&format!("\"{key}\""))? + key.len() + 2;
    params[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
}

struct Messages;

impl Guest for Messages {
    fn describe() -> About {
        About {
            name: "messages".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: Some("Messages in pieces, read as a definition file says".into()),
            files: Vec::new(),
        }
    }

    fn needs() -> Needs {
        Needs {
            // the descriptor's `companion` stands for this one; asked for here too, so Settings offers to choose it
            files: vec![FileNeed {
                id: "companion".into(),
                name: "*.msgdef".into(),
                label: "Message definition".into(),
                required: true,
            }],
            settings: vec![Setting {
                key: "hold".into(),
                label: "Hold values between messages".into(),
                help: Some("Off: a channel has a value only where its own message came.".into()),
                kind: SettingKind::Toggle,
                default: "true".into(),
                personal: true, // a taste: never shared with a folder
            }],
        }
    }

    fn packet_schema(_type_name: String, params: String) -> Result<Schema, String> {
        // once per file: the definition is read and parsed here, and every batch after uses what came of it
        let def = files::find("companion").ok_or("no message definition")?;
        let text = String::from_utf8(files::read("companion", 0, def.len as u32))
            .map_err(|_| format!("{} isn't text", def.name))?;
        let hold = settings::get("hold").as_deref() != Some("false");
        let channels = STATE.with(|s| s.borrow_mut().begin(&text, &params, hold))?;
        Ok(Schema { channels, timed: true })
    }

    fn decode_packets(_type_name: String, _params: String, packets: Vec<Packet>) -> Result<Rows, String> {
        Ok(STATE.with(|s| s.borrow_mut().rows(&packets)))
    }

    fn decode_field(
        field: String,
        _params: String,
        _dtype: Dtype,
        _size: u32,
        _count: u32,
        _data: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        Err(format!("messages decodes packet types, not fields (field \"{field}\")"))
    }
}

export!(Messages);

#[cfg(test)]
mod tests {
    use super::*;

    const DEF: &str = "# bench\nMESSAGE 0x0101 ENGINE\n  FIELD rpm u16 0 0.25 0 rpm\n  FIELD temp i16 2 0.1 -40 degC\n\
                       MESSAGE 0x0102 OTHER\n  FIELD x u8 0 1 0 -\nMESSAGE 0x0103 GPS\n  FIELD alt f32 0 1 0 m\n";
    const SHOW: &str = r#"{"show":"ENGINE,GPS"}"#;

    fn message(id: u16, us: u64, body: &[u8]) -> Vec<u8> {
        [&id.to_le_bytes()[..], &us.to_le_bytes(), body].concat()
    }

    fn pieces(m: &[u8], n: usize) -> Vec<Packet> {
        let size = m.len().div_ceil(n);
        m.chunks(size)
            .enumerate()
            .map(|(k, c)| Packet { header: vec![0; 8], payload: [&[k as u8, n as u8], c].concat() })
            .collect()
    }

    fn f64s(b: &[u8]) -> Vec<f64> {
        b.as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c)).collect()
    }

    #[test]
    fn split_messages_come_together_as_the_definition_says() {
        let mut s = State::default();
        let names: Vec<String> = s.begin(DEF, SHOW, true).unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["ENGINE.rpm", "ENGINE.temp", "GPS.alt"]);
        let engine = message(0x0101, 5, &[&4000u16.to_le_bytes()[..], &900i16.to_le_bytes()].concat());
        let gps = message(0x0103, 9, &120.5f32.to_le_bytes());
        let mut packets = pieces(&engine, 2);
        // the batch ends inside the second message
        packets.extend(pieces(&message(0x0102, 6, &[1]), 1));
        let mut rest = pieces(&gps, 3);
        packets.push(rest.remove(0));
        let a = s.rows(&packets);
        assert_eq!((a.rows, &a.time[..]), (1, &[5000i64][..]));
        assert_eq!((f64s(&a.columns[0]), f64s(&a.columns[1])), (vec![1000.0], vec![50.0]));
        let b = s.rows(&rest);
        assert_eq!((b.time[0], f64s(&b.columns[2]), f64s(&b.columns[0])), (9000, vec![120.5], vec![1000.0]));
        // not held: only the message's own channels have a value
        s.begin(DEF, SHOW, false).unwrap();
        let c = s.rows(&[pieces(&engine, 1), pieces(&gps, 1)].concat());
        assert!(f64s(&c.columns[0])[1].is_nan() && f64s(&c.columns[2])[0].is_nan());
    }

    #[test]
    fn a_lost_piece_drops_its_message_only() {
        let mut s = State::default();
        s.begin(DEF, SHOW, true).unwrap();
        let m = |us| message(0x0101, us, &[0, 0, 0, 0]);
        let mut p = pieces(&m(1), 3);
        p.remove(1);
        p.extend(pieces(&m(2), 3));
        assert_eq!(s.rows(&p).time, [2000]);
    }

    #[test]
    fn a_damaged_definition_says_where() {
        let say = |text: &str| parse(text, &["A"]).unwrap_err();
        assert_eq!(say("MESSAGE 1 A\n  FIELD x u12 0 1 0 -"), "the definition's line 2: no type u12");
        assert_eq!(say("NONSENSE"), "the definition's line 1: NONSENSE isn't MESSAGE or FIELD");
        assert_eq!(say("MESSAGE 1 B"), "the definition has no message A");
    }
}
