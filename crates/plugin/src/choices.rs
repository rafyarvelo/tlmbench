//! What the person chose for their plugins (the files and settings a plugin asks for): `settings.toml` in their plugins
//! folder, a table per plugin. The app writes it from Settings › Plugins; the CLI and Python read the same file (the
//! one in `--plugins DIR`), so a file decodes alike everywhere.
//!
//! ```toml
//! [telemetry]                                     # the plugin's name
//! settings = { scale = "2.5" }                    # by key; every value is text
//! files = { companion = "/Users/me/v3.def" }      # by id; a relative path starts at the plugins folder
//! ```
//!
//! A plugin that came with a folder is kept apart from one of yours with the same name (`"name@its plugins folder"`), so
//! it never gets a file you chose for yours; and a folder can't bring a `settings.toml` of its own.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use tlmbench_decode::companion::Choice;

pub const FILE: &str = "settings.toml";

type Choices = BTreeMap<String, Choice>;

/// One change at a time: each reads the file, puts its choice in and writes it back.
static WRITING: Mutex<()> = Mutex::new(());

/// The table a plugin's choices are under.
pub(crate) fn key(name: &str, shared: Option<&Path>) -> String {
    match shared {
        Some(dir) => format!("{name}@{}", dir.display()),
        None => name.to_owned(),
    }
}

fn load(dir: &Path) -> Result<Choices, String> {
    let path = dir.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(t) => toml::from_str(&t).map_err(|e| format!("{}: {}", path.display(), e.message())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Choices::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The choice under `key` in the plugins folder `dir`; nothing chosen is an empty one.
pub(crate) fn read(dir: &Path, key: &str) -> Result<Choice, String> {
    let mut c = load(dir)?.remove(key).unwrap_or_default();
    for p in c.files.values_mut() {
        *p = dir.join(&*p);
    }
    Ok(c)
}

/// Writes the choice under `key` (an empty one is taken out). A file that doesn't parse is left as it is.
pub fn write(dir: &Path, key: &str, choice: Choice) -> Result<(), String> {
    let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load(dir)?;
    if choice == Choice::default() {
        all.remove(key);
    } else {
        all.insert(key.to_owned(), choice);
    }
    let (path, tmp) = (dir.join(FILE), dir.join(format!(".{FILE}.tmp")));
    let text = toml::to_string(&all).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&tmp, text))
        .and_then(|()| std::fs::rename(&tmp, &path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_made_at_the_same_moment_are_all_kept() {
        let t = tempfile::tempdir().unwrap();
        std::thread::scope(|s| {
            for i in 0..16 {
                let dir = t.path();
                let settings = BTreeMap::from([("n".to_owned(), i.to_string())]);
                s.spawn(move || write(dir, &format!("p{i}"), Choice { settings, ..Choice::default() }).unwrap());
            }
        });
        for i in 0..16 {
            assert_eq!(read(t.path(), &format!("p{i}")).unwrap().settings["n"], i.to_string());
        }
    }

    #[test]
    fn choices_are_kept_by_plugin_and_a_damaged_file_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let mut c = Choice::default();
        c.settings.insert("scale".into(), "2.5".into());
        c.files.insert("companion".into(), "defs/v3.def".into());
        write(t.path(), "demo", c.clone()).unwrap();
        let other = key("demo", Some(Path::new("/data/.tlmbench/plugins")));
        assert_eq!(read(t.path(), &other).unwrap(), Choice::default(), "a folder's plugin of that name gets nothing");
        write(t.path(), &other, Choice { files: BTreeMap::new(), ..c.clone() }).unwrap();
        let got = read(t.path(), "demo").unwrap();
        assert_eq!(got.settings, c.settings);
        assert_eq!(got.files["companion"], t.path().join("defs/v3.def"), "from the plugins folder");
        write(t.path(), "demo", Choice::default()).unwrap();
        assert_eq!(read(t.path(), "demo").unwrap(), Choice::default());
        assert_eq!(read(t.path(), &other).unwrap().settings["scale"], "2.5");
        std::fs::write(t.path().join(FILE), "not toml [").unwrap();
        assert!(read(t.path(), "demo").unwrap_err().contains(FILE));
        assert!(write(t.path(), "demo", c).is_err());
        assert_eq!(std::fs::read_to_string(t.path().join(FILE)).unwrap(), "not toml [");
    }
}
