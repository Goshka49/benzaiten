//! The template that the interface changes, and the form in which it is told. The
//! commands of the interface are in `commands.rs`.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, Context, Result};
use benzaiten::meta::Value;
use benzaiten::settings::{self, Schema};
use benzaiten::template::{self, Asset, Draft};
use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use crate::lock;

const SAMPLES: [(&str, &str); 2] = [
    ("en", include_str!("../samples/example-en.md")),
    ("fr", include_str!("../samples/example-fr.md")),
];

/// Office documents can go as deep as the conversions.
const STACK: usize = 64 * 1024 * 1024;

/// Value of a setting in JSON, with its keys in the order of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Json(pub Value);

impl Serialize for Json {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Value::Null => to.serialize_unit(),
            Value::Bool(value) => to.serialize_bool(*value),
            Value::Text(text) | Value::Typst(text) => to.serialize_str(text),
            Value::List(items) => to.collect_seq(items.iter().map(|item| Json(item.clone()))),
            Value::Map(map) => {
                let mut out = to.serialize_map(Some(map.len()))?;
                for (key, value) in map {
                    out.serialize_entry(key, &Json(value.clone()))?;
                }
                out.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(JsonVisitor).map(Json)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a setting")
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::Text(value.to_string()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(Json(item)) = seq.next_element()? {
            items.push(item);
        }
        Ok(Value::List(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Value, A::Error> {
        let mut map = Vec::new();
        while let Some((key, Json(value))) = from.next_entry::<String, Json>()? {
            map.push((key, value));
        }
        Ok(Value::Map(map))
    }
}

/// `settings::Schema` in JSON.
pub struct Keys(Vec<(&'static str, Schema)>);

pub fn schema() -> Keys {
    Keys(settings::schema())
}

impl Serialize for Keys {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        serialize_keys(&self.0, to)
    }
}

fn serialize_keys<S: Serializer>(keys: &[(&str, Schema)], to: S) -> Result<S::Ok, S::Error> {
    to.collect_map(keys.iter().map(|(name, schema)| (name, Shape(schema))))
}

struct Shape<'a>(&'a Schema);

impl Serialize for Shape<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        struct Inner<'a>(&'a [(&'static str, Schema)]);
        impl Serialize for Inner<'_> {
            fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                serialize_keys(self.0, to)
            }
        }
        let schema = self.0;
        let mut out = to.serialize_map(None)?;
        out.serialize_entry("kind", schema.kind)?;
        out.serialize_entry("false", &schema.or_false)?;
        out.serialize_entry("flag", &schema.or_flag)?;
        out.serialize_entry("text", &schema.or_text)?;
        if !schema.keys.is_empty() {
            out.serialize_entry("keys", &Inner(&schema.keys))?;
        }
        out.end()
    }
}

/// What the interface knows of the open template.
#[derive(Debug, Serialize)]
pub struct State {
    pub name: String,
    pub origin: &'static str,
    pub path: PathBuf,
    /// Working copy: the template to give in a request.
    pub folder: PathBuf,
    pub code: bool,
    pub dirty: bool,
    /// `None` when `template.yaml` cannot be read, for the reason in `error`.
    pub settings: Option<Json>,
    pub error: Option<String>,
    pub texts: Vec<Text>,
    pub files: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Text {
    pub name: String,
    pub text: String,
}

impl State {
    fn of(draft: &Draft) -> Self {
        let (settings, error) = match draft.settings() {
            Ok(settings) => (Some(Json(Value::Map(settings.0))), None),
            Err(err) => (None, Some(benzaiten::printable(&format!("{err:#}")))),
        };
        let text = |(name, text)| Text { name, text };
        Self {
            name: draft.name().to_string(),
            origin: if draft.is_stored() {
                "stored"
            } else {
                "folder"
            },
            path: draft.source().to_path_buf(),
            folder: draft.folder().to_path_buf(),
            code: draft.has_code(),
            dirty: draft.is_changed(),
            settings,
            error,
            texts: draft.texts().into_iter().map(text).collect(),
            files: draft.images(),
        }
    }
}

/// Where a new template starts from.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum From {
    Template { name: String },
    Office { path: PathBuf },
}

#[derive(Debug, Serialize)]
pub struct Created {
    pub state: State,
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Added {
    pub name: String,
    pub state: State,
}

#[derive(Debug, Serialize)]
pub struct Saved {
    pub state: State,
    pub conflicts: Vec<String>,
}

/// The open template, if there is one.
#[derive(Default)]
pub struct Editor {
    draft: Mutex<Option<Draft>>,
    samples: Mutex<Option<TempDir>>,
}

impl Editor {
    /// Opens a template in the place of the last one, whose changes are lost.
    pub fn open(&self, template: &str) -> Result<State> {
        let draft = Draft::open(template)?;
        let state = State::of(&draft);
        *lock(&self.draft) = Some(draft);
        Ok(state)
    }

    /// Creates a template in the storage folder, and opens it.
    pub fn create(&self, name: &str, from: Option<From>) -> Result<Created> {
        let place = template::free_place(name)?;
        let notes = match from {
            None => template::create(Path::new(name), None)?.notes,
            Some(From::Template { name: from }) => {
                template::duplicate(name, &from)?;
                Vec::new()
            }
            Some(From::Office { path }) => {
                let import = || template::create(Path::new(name), Some(&path));
                apart(import)
                    .inspect_err(|_| {
                        // It was free: what is there is half of the new template.
                        let _ = std::fs::remove_dir_all(&place);
                    })?
                    .notes
            }
        };
        let notes = notes
            .iter()
            .map(|note| benzaiten::printable(note))
            .collect();
        let state = self.open(name)?;
        Ok(Created { state, notes })
    }

    pub fn state(&self) -> Option<State> {
        lock(&self.draft).as_ref().map(State::of)
    }

    pub fn is_open(&self) -> bool {
        lock(&self.draft).is_some()
    }

    fn change<T>(&self, change: impl FnOnce(&mut Draft) -> Result<T>) -> Result<(T, State)> {
        let mut draft = lock(&self.draft);
        let draft = draft.as_mut().context("no template is open")?;
        let result = change(draft)?;
        Ok((result, State::of(draft)))
    }

    /// `null` removes the setting.
    pub fn set(&self, path: &[String], value: &Json) -> Result<State> {
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        let value = Some(&value.0).filter(|value| **value != Value::Null);
        Ok(self.change(|draft| draft.set(&path, value))?.1)
    }

    pub fn set_text(&self, name: &str, text: &str) -> Result<State> {
        Ok(self.change(|draft| draft.set_text(name, text))?.1)
    }

    pub fn add(&self, file: &Path, asset: Asset) -> Result<Added> {
        let (name, state) = self.change(|draft| draft.add(file, asset))?;
        Ok(Added { name, state })
    }

    /// Writes nothing if it would replace the work of another program, unless
    /// `force` is true.
    pub fn save(&self, force: bool) -> Result<Saved> {
        let save = |draft: &mut Draft| {
            let conflicts = draft.conflicts();
            if force || conflicts.is_empty() {
                draft.save()?;
            }
            Ok(conflicts)
        };
        let (conflicts, state) = self.change(save)?;
        Ok(Saved { state, conflicts })
    }

    pub fn close(&self) {
        *lock(&self.draft) = None;
    }

    /// Fonts of the open template, or of any new one.
    pub fn fonts(&self) -> Vec<String> {
        match &*lock(&self.draft) {
            Some(draft) => draft.fonts(),
            None => benzaiten::compile::font_names(None),
        }
    }

    /// Example document, to see a template without a document.
    pub fn sample(&self, lang: &str) -> Result<PathBuf> {
        let (lang, text) = SAMPLES
            .into_iter()
            .find(|(known, _)| *known == lang)
            .unwrap_or(SAMPLES[0]);
        let mut samples = lock(&self.samples);
        let folder = match &mut *samples {
            Some(folder) => folder,
            none => none.insert(tempfile::Builder::new().prefix("benzaiten-").tempdir()?),
        };
        let path = folder.path().join(format!("example-{lang}.md"));
        std::fs::write(&path, text).context("cannot write the example")?;
        Ok(path)
    }

    /// Removes the working files: nothing does it when the program ends.
    pub fn clear(&self) {
        self.close();
        *lock(&self.samples) = None;
    }
}

/// Reads an office document in a thread with a large stack. A bug on one document must
/// not stop the application.
fn apart<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    let failed = || anyhow!("internal error: this document cannot be read");
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(scope, || catch_unwind(AssertUnwindSafe(work)))?
            .join()
            .unwrap_or_else(Err)
            .unwrap_or_else(|_| Err(failed()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_setting_goes_through_json_and_back() {
        let value = json!({ "z": "1.10", "a": [true, null, { "b": "c" }] });
        let Json(read) = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(Json(read)).unwrap(), value);
        // The order of the keys is the one of the file.
        let text = r#"{"z":"1","a":"2"}"#;
        let read: Json = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), text);
        let Json(number) = serde_json::from_str("1.15").unwrap();
        assert_eq!(number, Value::Text("1.15".to_string()));
    }

    #[test]
    fn the_schema_tells_what_each_setting_accepts() {
        let schema = serde_json::to_value(schema()).unwrap();
        assert_eq!(schema["color"]["kind"], "color");
        assert_eq!(
            schema["page"]["keys"]["margins"]["keys"]["top"]["kind"],
            "side"
        );
        let cover = &schema["cover"];
        assert_eq!(
            [
                &cover["kind"],
                &cover["flag"],
                &cover["text"],
                &cover["false"]
            ],
            [&json!("group"), &json!(true), &json!(true), &json!(false)]
        );
        assert_eq!(schema["table"]["keys"]["border"]["false"], true);
    }

    #[test]
    fn a_template_is_changed_then_saved() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("house");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("template.yaml"), "color: \"#111111\"\n").unwrap();
        let editor = Editor::default();
        assert!(editor.state().is_none() && !editor.is_open());
        let state = editor.open(folder.to_str().unwrap()).unwrap();
        assert_eq!((state.origin, state.dirty), ("folder", false));

        let path = ["footer".to_string(), "right".to_string()];
        let state = editor
            .set(&path, &Json(Value::Text("$page$".into())))
            .unwrap();
        assert!(state.dirty && editor.is_open());
        let settings = serde_json::to_value(state.settings).unwrap();
        assert_eq!(
            settings,
            json!({ "color": "#111111", "footer": { "right": "$page$" } })
        );

        std::fs::write(folder.join("template.yaml"), "").unwrap();
        let saved = editor.save(false).unwrap();
        assert_eq!((saved.conflicts.len(), saved.state.dirty), (1, true));
        assert!(!editor.save(true).unwrap().state.dirty);
        let working = editor.state().unwrap().folder;
        assert!(working.is_dir());
        editor.clear();
        assert!(!working.exists() && !editor.is_open());
    }

    #[test]
    fn broken_settings_are_told_and_can_be_repaired() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("template.yaml"), "color: [").unwrap();
        let editor = Editor::default();
        let state = editor.open(dir.path().to_str().unwrap()).unwrap();
        assert!(state.settings.is_none() && state.error.is_some());
        let state = editor.set_text("template.yaml", "justify: true\n").unwrap();
        assert!(state.settings.is_some() && state.error.is_none());
    }
}
