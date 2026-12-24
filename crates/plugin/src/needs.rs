//! What a plugin asks for besides the recording (`needs`, the `files` and `settings` interfaces of `wit/tlmbench.wit`):
//! the host's side of both interfaces, and reading what a plugin asks for when it loads.

use tlmbench_decode::companion::{Field, FieldKind, Need, Needs};
use wasmtime::Store;
use wasmtime::component::{ComponentType, HasSelf, Instance, Lift, Linker, TypedFunc};

use crate::wasm::{self, Host, Limits};

mod bindings {
    // the two interfaces alone: the worlds' own bindings are in `decoder.rs` and `payload.rs`
    wasmtime::component::bindgen!({
        path: "wit/tlmbench.wit",
        inline: "package tlmbench:host; world lends { import tlmbench:plugin/files@0.1.0; import tlmbench:plugin/settings@0.1.0; }",
        world: "tlmbench:host/lends",
    });
}
pub use bindings::tlmbench::plugin::files;
use bindings::tlmbench::plugin::settings;

impl files::Host for Host {
    fn find(&mut self, id: String) -> Option<files::Info> {
        self.lent.file(&id).map(|c| files::Info { name: c.name().to_owned(), len: c.bytes().len() as u64 })
    }
    fn read(&mut self, id: String, offset: u64, len: u32) -> Vec<u8> {
        self.lent.file(&id).map(|c| c.read(offset, len as usize).to_vec()).unwrap_or_default()
    }
}

impl settings::Host for Host {
    fn get(&mut self, key: String) -> Option<String> {
        self.lent.setting(&key).map(str::to_owned)
    }
}

/// Offers both interfaces to a plugin, whichever world it was built for (one that doesn't import them never sees them).
pub(crate) fn add_to_linker(l: &mut Linker<Host>) -> wasmtime::Result<()> {
    files::add_to_linker::<Host, HasSelf<Host>>(l, |h| h)?;
    settings::add_to_linker::<Host, HasSelf<Host>>(l, |h| h)
}

#[derive(ComponentType, Lift)]
#[component(record)]
struct WitFile {
    id: String,
    name: String,
    label: String,
    required: bool,
}

#[derive(ComponentType, Lift)]
#[component(variant)]
enum WitKind {
    #[component(name = "text")]
    Text,
    #[component(name = "number")]
    Number,
    #[component(name = "toggle")]
    Toggle,
    #[component(name = "choice")]
    Choice(Vec<String>),
}

#[derive(ComponentType, Lift)]
#[component(record)]
struct WitSetting {
    key: String,
    label: String,
    help: Option<String>,
    kind: WitKind,
    default: String,
    personal: bool,
}

#[derive(ComponentType, Lift)]
#[component(record)]
struct WitNeeds {
    files: Vec<WitFile>,
    settings: Vec<WitSetting>,
}

/// What the plugin asks for: nothing when it was built for a world without `needs`.
pub(crate) fn of(store: &mut Store<Host>, instance: &Instance, limits: Limits) -> Result<Needs, String> {
    if instance.get_func(&mut *store, "needs").is_none() {
        return Ok(Needs::default());
    }
    let f: TypedFunc<(), (WitNeeds,)> =
        instance.get_typed_func(&mut *store, "needs").map_err(|e| format!("its needs don't read: {e}"))?;
    wasm::arm(store, limits);
    let (n,) = f.call(&mut *store, ()).map_err(|e| wasm::describe_error(e, "needs"))?;
    let needs = Needs {
        files: n
            .files
            .into_iter()
            .map(|f| Need { id: f.id, name: f.name, label: f.label, required: f.required })
            .collect(),
        settings: n
            .settings
            .into_iter()
            .map(|s| Field {
                key: s.key,
                label: s.label,
                help: s.help,
                kind: match s.kind {
                    WitKind::Text => FieldKind::Text,
                    WitKind::Number => FieldKind::Number,
                    WitKind::Toggle => FieldKind::Toggle,
                    WitKind::Choice(c) => FieldKind::Choice(c),
                },
                default: s.default,
                personal: s.personal,
            })
            .collect(),
    };
    needs.check()?;
    Ok(needs)
}
