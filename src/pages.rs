//! Everything around the text: cover, last page, header and footer.
//!
//! A page (`cover` or `last-page`) is `false`, a file, or a group
//! `{ background, content, align, margins }`. A PDF or image file becomes the
//! background of the page, a `.md` or `.typ` file its content.
//!
//! A `.typ` file, which defines `#let page(meta) = …`, can also draw the
//! header, the footer and the backgrounds.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use typst::syntax::{ast, parse, SyntaxNode};

use crate::access::{normalize, Access, Refusal};
use crate::choices;
use crate::convert::{check_image, convert, image_files, ConvertOptions};
use crate::disk;
use crate::escape::escape_string;
use crate::fix::Outside;
use crate::meta::{Metadata, Value};
use crate::{attachments, bibliography};

const PAGES: [&str; 2] = ["cover", "last-page"];
const BANDS: [&str; 2] = ["header", "footer"];
/// `$name$` fields computed by the template.
pub const COMPUTED: [&str; 5] = ["notice", "page", "pages", "recipients", "revisions"];

/// Files that can be the background of a page.
pub const BACKGROUNDS: &[&str] = &["pdf", "png", "jpg", "jpeg", "svg", "webp", "gif"];

/// Usual fields: a document can do without them.
const OPTIONAL: [&str; 11] = [
    "author",
    "confidential",
    "contact",
    "created",
    "date",
    "logo",
    "organization",
    "reference",
    "subtitle",
    "title",
    "version",
];

/// Who wrote some settings, and so which files they can name.
pub enum Origin {
    /// A document, or a folder that anyone can have prepared: only these files.
    Limited(Access),
    /// A template of the storage folder: the files written as inside its folder,
    /// even if they are links.
    Stored(Access),
    /// The user.
    Trusted,
}

/// Settings file: its folder, and who wrote it.
pub struct Place {
    pub dir: PathBuf,
    pub origin: Origin,
}

impl Place {
    /// Canonical path of a file named by the settings.
    fn file(&self, path: &str) -> Result<PathBuf> {
        let found = self.find(path);
        if found.is_ok() {
            return found;
        }
        // The name on the disk can have its accents in another form.
        let others = disk::other_forms(path);
        let other = others.iter().find_map(|path| self.find(path).ok());
        other.map_or(found, Ok)
    }

    fn find(&self, path: &str) -> Result<PathBuf> {
        let full = self.dir.join(path);
        let found = match &self.origin {
            Origin::Limited(access) => access.resolve(&full),
            Origin::Stored(_) if normalize(&full).starts_with(&self.dir) => Ok(full.clone()),
            Origin::Stored(access) => access.resolve(&full),
            Origin::Trusted => Ok(full.clone()),
        };
        match found {
            Err(Refusal::Outside) => Err(Outside(full).into()),
            Ok(found) if found.is_file() => Ok(found.canonicalize()?),
            _ => bail!("file not found: {}", full.display()),
        }
    }
}

/// Makes paths absolute, from the folder of the file that holds them, and
/// expands `cover` and `last-page` to their full form. The files are added to
/// `used`.
pub fn resolve_paths(meta: &mut Metadata, place: &Place, used: &mut Access) -> Result<()> {
    for (key, value) in &mut meta.0 {
        match (key.as_str(), value) {
            ("logo", Value::Text(path)) => absolute(path, place, used).context("logo")?,
            ("page", Value::Map(map)) => {
                for (k, v) in map {
                    if let (true, Value::Text(path)) = (k.starts_with("background"), v) {
                        absolute(path, place, used).context("page")?;
                    }
                }
            }
            (band, Value::Text(path)) if BANDS.contains(&band) && is_typst(path) => {
                absolute(path, place, used).with_context(|| band.to_string())?;
            }
            (attachments::KEY, value) => {
                for path in attachments::paths(value) {
                    absolute(path, place, used).context(attachments::KEY)?;
                }
            }
            (bibliography::KEY, value) => {
                for path in bibliography::paths(value) {
                    absolute(path, place, used).context(bibliography::KEY)?;
                }
            }
            (page, value) if PAGES.contains(&page) => {
                if let Value::Text(file) = value {
                    let part = if is_background(file) {
                        // An image alone is the whole page.
                        vec![
                            ("background".to_string(), Value::Text(file.clone())),
                            ("content".to_string(), Value::Bool(false)),
                        ]
                    } else {
                        vec![("content".to_string(), Value::Text(file.clone()))]
                    };
                    *value = Value::Map(part);
                }
                if let Value::Map(map) = value {
                    for (k, v) in map {
                        if let ("background" | "content", Value::Text(path)) = (k.as_str(), v) {
                            absolute(path, place, used).with_context(|| page.to_string())?;
                        }
                    }
                }
            }
            (choices::KEY, Value::Map(keys)) => {
                for (_, options) in keys {
                    let Value::Map(options) = options else {
                        continue;
                    };
                    for (_, option) in options {
                        if let Value::Map(map) = option {
                            let mut option = Metadata(std::mem::take(map));
                            resolve_paths(&mut option, place, used).context(choices::KEY)?;
                            *map = option.0;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn absolute(path: &mut String, place: &Place, used: &mut Access) -> Result<()> {
    let full = place.file(path)?;
    used.allow_file(&full);
    // A page can use the files next to it. A link does not open where it leads. The
    // images of a Markdown page are found when it is converted.
    let is_page = matches!(full.extension(), Some(e) if e == "typ");
    let next = full.parent().filter(|parent| {
        let asked = place.dir.join(&*path);
        asked
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .as_deref()
            == Some(*parent)
    });
    if let (true, Some(next)) = (is_page, next) {
        for file in named_files(&full, &Access::new(next)) {
            used.allow_file(&file);
        }
    }
    *path = full.to_string_lossy().into_owned();
    Ok(())
}

/// Files that Typst code names: images, data, other code. The whole folder is not
/// opened, since the template of a document could then read the rest of it.
fn named_files(file: &Path, access: &Access) -> BTreeSet<PathBuf> {
    fn names(node: &SyntaxNode, out: &mut Vec<String>) {
        if let Some(text) = node.cast::<ast::Str>() {
            out.push(text.get().to_string());
        }
        node.children().for_each(|child| names(child, out));
    }
    let mut found = BTreeSet::new();
    let mut left = vec![file.to_path_buf()];
    while let Some(file) = left.pop() {
        let code = disk::read(&file).ok();
        let Some(code) = code.and_then(|code| String::from_utf8(code).ok()) else {
            continue;
        };
        let mut texts = Vec::new();
        names(&parse(&code), &mut texts);
        let folder = file.parent().unwrap_or(Path::new(""));
        for text in texts {
            let path = access.resolve(&folder.join(&text)).ok();
            let Some(path) = path.filter(|path| path.is_file() && !found.contains(path)) else {
                continue;
            };
            if path.extension().is_some_and(|ext| ext == "typ") {
                found.insert(path.clone());
                left.push(path);
            } else {
                found.extend(image_files(&path, access));
            }
        }
    }
    found
}

fn is_typst(file: &str) -> bool {
    // A header can be a text: a file name holds no line break.
    file.ends_with(".typ") && !file.contains('\n')
}

fn is_background(file: &str) -> bool {
    let ext = Path::new(file)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase());
    ext.is_some_and(|ext| BACKGROUNDS.contains(&ext.as_str()))
}

/// Converts the content of the pages, header and footer to Typst. To be called
/// once all settings are merged. `optional` holds the fields, besides the usual
/// ones, that can be missing. `opts` is for the texts, and `access` for the
/// Markdown files, which also read their own folder. The images of these files are
/// added to `used`.
pub fn render(
    meta: &mut Metadata,
    optional: &[String],
    opts: &ConvertOptions,
    access: &Access,
    used: &mut Access,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let known: Vec<String> = meta.0.iter().map(|(k, _)| k.clone()).collect();
    let set = |field: &str| known.iter().any(|k| k == field);
    let mut check = |text: &str, place: &str| {
        for field in fields(text) {
            let can_miss = COMPUTED.contains(&field)
                || OPTIONAL.contains(&field)
                || optional.iter().any(|name| name == field);
            if !set(field) && !can_miss {
                warnings.push(format!("{place}: field ${field}$ is not set"));
            }
        }
    };
    let mut notes = Notes {
        sizes: meta.0.iter().map(|(k, v)| (k.clone(), size(v))).collect(),
        ..Notes::default()
    };
    for (key, value) in &mut meta.0 {
        if let ("logo", Value::Text(path)) = (key.as_str(), &mut *value) {
            *path = picture(path, opts).context("logo")?;
        } else if PAGES.contains(&key.as_str()) {
            let Value::Map(map) = value else { continue };
            for (k, v) in map {
                let Value::Text(path) = &*v else { continue };
                if k == "content" || (k == "background" && is_typst(path)) {
                    *v = Value::Typst(page_content(
                        path, key, opts, access, &mut check, &mut notes,
                    )?);
                } else if k == "background" {
                    *v = Value::Text(picture(path, opts).with_context(|| key.clone())?);
                }
            }
        } else if key == "page" {
            let Value::Map(map) = value else { continue };
            for (k, v) in map {
                match v {
                    Value::Text(path) if k.starts_with("background") && is_typst(path) => {
                        *v = Value::Typst(page_content(
                            path, key, opts, access, &mut check, &mut notes,
                        )?);
                    }
                    Value::Text(path) if k.starts_with("background") => {
                        *path = picture(path, opts).context("page")?;
                    }
                    _ => {}
                }
            }
        } else if BANDS.contains(&key.as_str()) {
            if let Value::Text(text) = value {
                if is_typst(text) {
                    *value = Value::Typst(page_content(
                        text, key, opts, access, &mut check, &mut notes,
                    )?);
                    continue;
                }
                *value = Value::Map(vec![("center".to_string(), Value::Text(text.clone()))]);
            }
            let Value::Map(map) = value else { continue };
            for (_, v) in map {
                if let Value::Text(text) = v {
                    check(text, key);
                    notes.check_size(text).with_context(|| key.clone())?;
                    let result = convert(text, opts);
                    notes.warnings.extend(result.warnings);
                    *v = Value::Typst(format!("[{}]", result.body.trim_end()));
                }
            }
        }
    }
    warnings.extend(notes.warnings);
    notes.files.iter().for_each(|file| used.allow_file(file));
    Ok(())
}

/// Typst path of an image or PDF file. The message about one that cannot be read
/// names it, and a small file cannot fill the memory.
fn picture(path: &str, opts: &ConvertOptions) -> Result<String> {
    let source = disk::virtual_path(Path::new(path));
    // Typst refuses the others.
    if let Ok(file) = opts.access.resolve(Path::new(path)) {
        return check_image(&source, &file, &opts.access)
            .map_err(|problem| anyhow!("{problem}: {path}"));
    }
    Ok(source)
}

/// Bytes that the fields of a text can add when they are repeated.
const MAX_REPEATED: usize = 1 << 20;
/// What a field takes besides its text.
const FIELD: usize = 500;

/// What the conversion of the pages tells.
#[derive(Default)]
struct Notes {
    warnings: Vec<String>,
    files: BTreeSet<PathBuf>,
    /// Bytes of the texts of each setting.
    sizes: HashMap<String, usize>,
}

impl Notes {
    /// Refuses a small text whose fields would fill the memory.
    fn check_size(&self, text: &str) -> Result<()> {
        let mut seen = BTreeSet::new();
        let repeated = fields(text).into_iter().filter(|name| !seen.insert(*name));
        let added: usize = repeated
            .map(|name| FIELD + self.sizes.get(name).unwrap_or(&0))
            .sum();
        if added > MAX_REPEATED {
            bail!("the fields of this text are repeated too many times");
        }
        Ok(())
    }
}

fn size(value: &Value) -> usize {
    match value {
        Value::Text(text) | Value::Typst(text) => text.len(),
        Value::List(items) => items.iter().map(size).sum(),
        Value::Map(map) => map.iter().map(|(_, value)| size(value)).sum(),
        Value::Null | Value::Bool(_) => 0,
    }
}

fn page_content(
    path: &str,
    place: &str,
    opts: &ConvertOptions,
    access: &Access,
    check: &mut dyn FnMut(&str, &str),
    notes: &mut Notes,
) -> Result<String> {
    let file = PathBuf::from(path);
    match file.extension().and_then(|e| e.to_str()) {
        // The file defines `#let page(meta) = …`.
        Some("typ") => {
            let code =
                std::fs::read_to_string(&file).with_context(|| format!("cannot read {path}"))?;
            // Fields are written `\$name\$` there; a plain `$` is a formula.
            let escaped: Vec<&str> = code.split("\\$").collect();
            for name in escaped.iter().skip(1).step_by(2) {
                check(&format!("${name}$"), place);
            }
            Ok(format!(
                "{{ import \"{}\": page; page }}",
                escape_string(&disk::virtual_path(&file))
            ))
        }
        Some("md") => {
            let text =
                std::fs::read_to_string(&file).with_context(|| format!("cannot read {path}"))?;
            check(&text, place);
            notes.check_size(&text).with_context(|| place.to_string())?;
            let result = convert(
                &text,
                &ConvertOptions {
                    base_dir: file.parent().map(Path::to_path_buf).unwrap_or_default(),
                    absolute_images: true,
                    access: access.clone(),
                    prefix: format!("{place}-"),
                    ..opts.clone()
                },
            );
            notes.warnings.extend(result.warnings);
            notes.files.extend(result.files);
            Ok(format!("[\n{}\n]", result.body.trim_end()))
        }
        _ => bail!("{place}: content must be a .md or .typ file ({path})"),
    }
}

/// Names of the `$name$` fields of a text.
pub fn fields(text: &str) -> Vec<&str> {
    let parts: Vec<&str> = text.split('$').collect();
    let mut found = Vec::new();
    let mut i = 1;
    while i + 1 < parts.len() {
        let name = parts[i];
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
        if valid {
            found.push(name);
            i += 1;
        }
        i += 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_found() {
        assert_eq!(
            fields("$title$ : $page$/$pages$"),
            ["title", "page", "pages"]
        );
        assert!(fields("from $ 5 to $ 10").is_empty());
    }

    #[test]
    fn unknown_fields_are_reported() {
        let mut meta = Metadata(vec![(
            "footer".to_string(),
            Value::Text("$titel$ $page$".to_string()),
        )]);
        let mut warnings = Vec::new();
        render(
            &mut meta,
            &[],
            &ConvertOptions::default(),
            &Access::default(),
            &mut Access::default(),
            &mut warnings,
        )
        .unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("$titel$"));
    }

    #[test]
    fn missing_page_file_is_an_error() {
        let mut meta = Metadata(vec![(
            "cover".to_string(),
            Value::Text("missing.pdf".to_string()),
        )]);
        let place = Place {
            dir: std::env::temp_dir(),
            origin: Origin::Trusted,
        };
        let err = resolve_paths(&mut meta, &place, &mut Access::default()).unwrap_err();
        assert!(format!("{err:#}").contains("missing.pdf"));
    }
}
