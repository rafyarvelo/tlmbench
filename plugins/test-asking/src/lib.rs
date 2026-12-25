//! Used by the tests, not a template: a decoder that asks for files and settings of its own (world `asking-decoder`).
//!
//! An `.ask` file is `ASK1` and then `i16` samples at 1 kHz. Its companion file `*.askdef` is text, `name scale`; the
//! optional table (only ever chosen in Settings) is one `f64` added to every value; the settings scale it again, turn
//! its sign and name its unit.

wit_bindgen::generate!({ path: "../../crates/plugin/wit", world: "asking-decoder" });

use std::cell::RefCell;

use tlmbench::plugin::types::{Dtype, FileNeed, Setting, SettingKind};
use tlmbench::plugin::{files, settings, source};

struct State {
    scale: f64,
    add: f64,
    row: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct Asking;

fn whole(id: &str) -> Option<Vec<u8>> {
    let len = files::find(id)?.len;
    let mut out = Vec::new();
    // in pieces, as a big file would be read
    while (out.len() as u64) < len {
        let more = files::read(id, out.len() as u64, 1 << 16);
        if more.is_empty() {
            break;
        }
        out.extend(more);
    }
    Some(out)
}

impl Guest for Asking {
    fn describe() -> About {
        About { name: "asking".into(), version: "1.0.0".into(), description: None, files: vec!["*.ask".into()] }
    }

    fn needs() -> Needs {
        let field = |key: &str, label: &str, help: Option<&str>, kind, default: &str| Setting {
            key: key.into(),
            label: label.into(),
            help: help.map(Into::into),
            kind,
            default: default.into(),
            personal: key == "label",
        };
        Needs {
            files: vec![
                FileNeed {
                    id: "companion".into(),
                    name: "*.askdef".into(),
                    label: "Definition".into(),
                    required: true,
                },
                FileNeed { id: "table".into(), name: String::new(), label: "Offset table".into(), required: false },
            ],
            settings: vec![
                field("gain", "Gain", Some("Multiplies every value"), SettingKind::Number, "1"),
                field("invert", "Turn the sign", None, SettingKind::Toggle, "false"),
                field("unit", "Unit", None, SettingKind::Choice(vec!["V".into(), "mV".into()]), "V"),
                field("label", "Label", None, SettingKind::Text, ""),
            ],
        }
    }

    fn follows_growth() -> bool {
        true
    }

    fn sniff(head: Vec<u8>, _name: String) -> bool {
        // no file or setting is lent for a sniff
        head.starts_with(b"ASK1") && files::find("companion").is_none() && settings::get("gain").is_none()
    }

    fn start() -> Result<Schema, String> {
        if source::read(0, 4) != b"ASK1" {
            return Err("not an ASK1 file".into());
        }
        if files::find("nope").is_some() || !files::read("nope", 0, 9).is_empty() || settings::get("nope").is_some() {
            return Err("it was given what it didn't ask for".into());
        }
        let info = files::find("companion").ok_or("no definition")?;
        let text = String::from_utf8(whole("companion").ok_or("no definition")?).map_err(|e| e.to_string())?;
        let mut words = text.split_whitespace();
        let (Some(name), Some(scale)) = (words.next(), words.next().and_then(|s| s.parse::<f64>().ok())) else {
            return Err(format!("{} should say a name and a scale", info.name));
        };
        let get = |k: &str| settings::get(k).ok_or_else(|| format!("no setting {k}"));
        let gain: f64 = get("gain")?.trim().parse().map_err(|_| "gain isn't a number")?;
        let sign = if get("invert")? == "true" { -1.0 } else { 1.0 };
        let add = whole("table").and_then(|b| Some(f64::from_le_bytes(b.get(..8)?.try_into().ok()?))).unwrap_or(0.0);
        STATE.with(|s| *s.borrow_mut() = Some(State { scale: scale * gain * sign, add, row: 0 }));
        Ok(Schema {
            channels: vec![Channel {
                name: format!("{name}{}", get("label")?),
                unit: Some(get("unit")?),
                dtype: Dtype::F64,
            }],
            timed: true,
        })
    }

    fn next(max_rows: u32) -> Result<Option<Chunk>, String> {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let st = s.as_mut().ok_or("start was not called")?;
            let n = (source::len().saturating_sub(4) / 2).saturating_sub(st.row).min(max_rows as u64);
            if n == 0 {
                return Ok(None);
            }
            let bytes = source::read(4 + st.row * 2, n as u32 * 2);
            let col = bytes
                .chunks_exact(2)
                .flat_map(|b| (i16::from_le_bytes([b[0], b[1]]) as f64 * st.scale + st.add).to_le_bytes())
                .collect();
            let time = (st.row..st.row + n).map(|r| r as i64 * 1_000_000).collect();
            st.row += n;
            Ok(Some(Chunk { rows: n as u32, time, columns: vec![col] }))
        })
    }
}

export!(Asking);
