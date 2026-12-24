//! A plugin's settings as a folder shares them: `.tlmbench/plugin-settings/<plugin>.toml`, written by Share. Values only:
//! never a file or where one is, nor a setting its plugin calls personal. The page's core (`crates/web`) includes this
//! file as source, so nothing here reads a disk.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The folder in a `.tlmbench/` that holds them.
pub const DIR: &str = "plugin-settings";

const SCHEMA: u32 = 1;

/// `.tlmbench/plugin-settings/<plugin>.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginSettings {
    /// The file format's version: `1`.
    pub schema: u32,
    /// The plugin's name, as Settings › Plugins lists it.
    pub plugin: String,
    /// Its settings by key: text, a number, or `true` and `false`. They win over a person's own while their folder is used.
    #[serde(default, deserialize_with = "values")]
    pub settings: BTreeMap<String, String>,
}

/// A value as a person writes it (`gain = 2.5`, `hold = true`) or as the app does (always text).
fn values<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Text(String),
        Toggle(bool),
        Whole(i64),
        Number(f64),
    }
    let map = BTreeMap::<String, Value>::deserialize(d)?;
    let text = |v| match v {
        Value::Text(s) => s,
        Value::Toggle(b) => b.to_string(),
        Value::Whole(n) => n.to_string(),
        Value::Number(x) => x.to_string(),
    };
    Ok(map.into_iter().map(|(k, v)| (k, text(v))).collect())
}

impl PluginSettings {
    pub fn new(plugin: &str, settings: BTreeMap<String, String>) -> Self {
        Self { schema: SCHEMA, plugin: plugin.to_owned(), settings }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let f: Self = toml::from_str(text).map_err(|e| e.message().to_owned())?;
        match f.schema {
            SCHEMA if f.plugin.is_empty() => Err("plugin: needs the plugin's name".into()),
            SCHEMA => Ok(f),
            n => Err(format!("plugin settings schema {n} isn't supported (this version reads {SCHEMA})")),
        }
    }

    /// The same settings always read the same: keys in order, every value as text.
    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("plugin settings serialize")
    }

    /// Its file's name: the plugin's, in lower case, letters and digits joined by dashes.
    pub fn file_name(&self) -> String {
        let s: String =
            self.plugin.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        format!("{}.toml", if s.is_empty() { "plugin" } else { &s })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_as_a_person_writes_them_and_always_write_the_same() {
        let by_hand =
            "schema = 1\nplugin = \"My Format\"\n[settings]\nunit = \"mV\"\ngain = 2.5\nhold = true\nrate = 100\n";
        let f = PluginSettings::parse(by_hand).unwrap();
        let got: Vec<_> = f.settings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(got, [("gain", "2.5"), ("hold", "true"), ("rate", "100"), ("unit", "mV")]);
        assert_eq!(f.file_name(), "my-format.toml");
        let text = f.to_toml();
        assert!(text.contains("gain = \"2.5\""), "{text}");
        assert_eq!(PluginSettings::parse(&text).unwrap(), f);
        assert_eq!(PluginSettings::new("../..", BTreeMap::new()).file_name(), "plugin.toml", "never a path");
    }

    #[test]
    fn a_file_that_isnt_one_says_why() {
        let e = |t: &str| PluginSettings::parse(t).unwrap_err();
        assert!(e("schema = 2\nplugin = \"a\"").contains("schema 2 isn't supported"));
        assert!(e("schema = 1\nplugin = \"\"").contains("needs the plugin's name"));
        assert!(e("schema = 1\nplugin = \"a\"\nfiles = { x = \"/etc/passwd\" }").contains("unknown field"));
        assert!(!e("schema = 1\nplugin = \"a\"\nsettings = { x = [1] }").is_empty());
    }
}
