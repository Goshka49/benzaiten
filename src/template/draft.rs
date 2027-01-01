//! Working copy of a template, for an interface that changes it: the template of the
//! user only changes when the copy is saved.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use tempfile::TempDir;

use super::{Template, FONTS, FONT_FILES, SETTINGS};
use crate::access::{Access, Refusal};
use crate::meta::{self, Metadata, Value};
use crate::{compile, disk, output, pages, settings, yaml_edit};

/// Largest folder that is copied. A template is far below: a larger one is a wrong
/// choice, such as a personal folder with a `template.yaml`.
const MAX_FILES: usize = 5_000;
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_DEPTH: usize = 16;
/// Largest file shown as a text.
const MAX_TEXT: u64 = 1024 * 1024;

/// Texts that a template can get, besides the ones that it has.
const NEW_TEXTS: [&str; 3] = [SETTINGS, "cover.md", "last-page.md"];

/// A template that is being changed. The working copy goes away with it.
pub struct Draft {
    name: String,
    stored: bool,
    source: PathBuf,
    /// What the template can read: a link that leads elsewhere is not followed.
    access: Option<Access>,
    /// Working copy, in a folder of its own that only the user can read.
    folder: PathBuf,
    _root: TempDir,
    /// Files changed here, with their content when the template was opened or last
    /// saved. `None` for a new file.
    changed: BTreeMap<String, Option<Vec<u8>>>,
}

/// What `Draft::add` accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asset {
    /// Image, or page of a PDF.
    Image,
    Font,
}

impl Draft {
    /// Copies a template, given by its name or by the path of its folder.
    pub fn open(spec: &str) -> Result<Self> {
        let template = Template::find(spec, Path::new("."), None)?;
        let Some(dir) = template.dir() else {
            bail!("{spec} is a built-in template: it cannot be changed");
        };
        let name = match template.is_stored() {
            true => spec.to_string(),
            false => dir.file_name().map_or_else(
                || "template".to_string(),
                |name| name.to_string_lossy().into_owned(),
            ),
        };
        let root = tempfile::Builder::new()
            .prefix("benzaiten-")
            .tempdir()
            .context("cannot create the working copy")?;
        // Without links, as the engine writes it in its messages.
        let folder = root.path().canonicalize()?.join(&name);
        copy(dir, &folder, template.access.as_ref())?;
        Ok(Self {
            name,
            stored: template.is_stored(),
            source: dir.to_path_buf(),
            access: template.access.clone(),
            folder,
            _root: root,
            changed: BTreeMap::new(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether it comes from the storage folder.
    pub fn is_stored(&self) -> bool {
        self.stored
    }

    /// Folder of the user.
    pub fn source(&self) -> &Path {
        &self.source
    }

    /// Working copy, to be used as a template.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Whether it has its own Typst code.
    pub fn has_code(&self) -> bool {
        self.folder.join("template.typ").is_file()
    }

    pub fn is_changed(&self) -> bool {
        self.changed
            .iter()
            .any(|(name, old)| read(&self.folder.join(name)).ok().flatten() != *old)
    }

    fn yaml(&self) -> Result<String> {
        let data = read(&self.folder.join(SETTINGS))?.unwrap_or_default();
        String::from_utf8(data).with_context(|| format!("{SETTINGS} is not a text"))
    }

    pub fn settings(&self) -> Result<Metadata> {
        meta::parse_file(&self.yaml()?)
    }

    /// Changes a setting, or removes it. Refuses what the engine would refuse.
    pub fn set(&mut self, path: &[&str], value: Option<&Value>) -> Result<()> {
        if let Some(problem) = value.and_then(|value| settings::problem(path, value)) {
            bail!("{problem}");
        }
        let old = self.yaml()?;
        let new = yaml_edit::set(&old, path, value)?;
        if new != old {
            self.write(SETTINGS, new.as_bytes())?;
        }
        Ok(())
    }

    /// Texts that can be changed by hand: the settings, then the Markdown and Typst
    /// files.
    pub fn texts(&self) -> Vec<(String, String)> {
        let is_text = |name: &String| has_extension(name, &["md", "typ"]);
        let settings = self.yaml().map(|text| (SETTINGS.to_string(), text)).ok();
        let others = self.names().into_iter().filter(is_text).filter_map(|name| {
            let path = self.folder.join(&name);
            let size = path.metadata().ok()?.len();
            let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
            (size <= MAX_TEXT).then_some((name, text))
        });
        settings.into_iter().chain(others).collect()
    }

    /// Replaces one of the texts, whatever it holds.
    pub fn set_text(&mut self, name: &str, text: &str) -> Result<()> {
        let known = NEW_TEXTS.contains(&name) || self.texts().iter().any(|(n, _)| n == name);
        ensure!(known, "this template has no text named {name}");
        self.write(name, text.as_bytes())
    }

    /// Names of the images and PDF files.
    pub fn images(&self) -> Vec<String> {
        let mut names = self.names();
        names.retain(|name| has_extension(name, pages::BACKGROUNDS));
        names
    }

    /// Copies a file in the template. Gives what a setting holds to use it: the name
    /// of the file, or of the font.
    pub fn add(&mut self, file: &Path, asset: Asset) -> Result<String> {
        let name = file.file_name().context("not a file")?.to_string_lossy();
        let (kinds, folder) = match asset {
            Asset::Image => (pages::BACKGROUNDS, String::new()),
            Asset::Font => (FONT_FILES, format!("{FONTS}/")),
        };
        ensure!(
            has_extension(&name, kinds),
            "{name}: this kind of file cannot be used"
        );
        let data = disk::read(file).with_context(|| format!("cannot read {}", file.display()))?;
        ensure!(data.len() as u64 <= MAX_BYTES, "{name} is too large");
        let family = match asset {
            Asset::Image => None,
            Asset::Font => {
                let family = compile::font_family(&data);
                Some(family.with_context(|| format!("{name} is not a font that can be read"))?)
            }
        };
        let (stem, extension) = name.rsplit_once('.').unwrap_or((&name, ""));
        // Another file can have this name already.
        let free = (1..).find_map(|n| {
            let number = if n == 1 {
                String::new()
            } else {
                format!("-{n}")
            };
            let name = format!("{folder}{stem}{number}.{extension}");
            match read(&self.folder.join(&name)) {
                // A link that was left out of the copy has this name.
                Ok(None) if self.source.join(&name).is_symlink() => None,
                Ok(None) => Some((name, true)),
                Ok(Some(old)) if old == data => Some((name, false)),
                _ => None,
            }
        });
        let (name, is_new) = free.context("no free name")?;
        if is_new {
            self.write(&name, &data)?;
        }
        Ok(family.unwrap_or(name))
    }

    /// Names of the fonts that the template can use.
    pub fn fonts(&self) -> Vec<String> {
        compile::font_names(Some(&self.folder.join(FONTS)))
    }

    fn write(&mut self, name: &str, data: &[u8]) -> Result<()> {
        let path = self.folder.join(name);
        let old = read(&path)?;
        store(&path, data)?;
        self.changed.entry(name.to_string()).or_insert(old);
        Ok(())
    }

    /// Place of a file in the folder of the user. What a link of this folder shows
    /// outside is not a part of the template: it is never written.
    fn place(&self, name: &str) -> Result<PathBuf> {
        let path = self.source.join(name);
        if let Some(access) = &self.access {
            ensure!(
                access.resolve(&path) != Err(Refusal::Outside),
                "{} leads out of the template: it is not changed",
                path.display()
            );
        }
        Ok(path)
    }

    /// Files that another program has changed since they were opened, and that `save`
    /// would replace.
    pub fn conflicts(&self) -> Vec<String> {
        let conflict = |(name, old): &(&String, &Option<Vec<u8>>)| {
            // One that cannot be read is told when it is written.
            let now = self.place(name).and_then(|path| read(&path));
            now.is_ok_and(|now| now != **old && now != read(&self.folder.join(name)).ok().flatten())
        };
        let found = self.changed.iter().filter(conflict);
        found.map(|(name, _)| name.clone()).collect()
    }

    /// Writes the changed files to the template of the user.
    pub fn save(&mut self) -> Result<()> {
        self.settings()
            .with_context(|| format!("{SETTINGS} has an error"))?;
        // Nothing is left of a folder that was removed.
        let mut names: Vec<String> = match self.source.is_dir() {
            true => self.changed.keys().cloned().collect(),
            false => self.names(),
        };
        let places = names.iter().map(|name| self.place(name));
        places.collect::<Result<Vec<_>>>()?;
        // Last, once the files that it names are there.
        names.sort_by_key(|name| name == SETTINGS);
        for name in names {
            let new = read(&self.folder.join(&name))?;
            let Some(data) = &new else { continue };
            let old = self.changed.get(&name).cloned().flatten();
            if new != old || read(&self.source.join(&name)).ok().flatten() != new {
                store(&self.source.join(&name), data)?;
            }
            // If the next one fails, this one is saved.
            self.changed.remove(&name);
        }
        Ok(())
    }

    /// Files of the working copy, with `/` between the folders.
    fn names(&self) -> Vec<String> {
        fn visit(folder: &Path, prefix: &str, names: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let name = format!("{prefix}{name}");
                if entry.path().is_dir() {
                    visit(&entry.path(), &format!("{name}/"), names);
                } else {
                    names.push(name);
                }
            }
        }
        let mut names = Vec::new();
        visit(&self.folder, "", &mut names);
        names.sort();
        names
    }
}

/// Content of a file, `None` if there is none.
fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match disk::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn store(path: &Path, data: &[u8]) -> Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)
        .and_then(|()| output::replace(path, data))
        .with_context(|| format!("cannot write {}", path.display()))
}

fn has_extension(name: &str, known: &[&str]) -> bool {
    let extension = Path::new(name).extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| known.iter().any(|known| known.eq_ignore_ascii_case(e)))
}

/// Copies a template to a new folder. The links are replaced with the files that they
/// lead to, those that `access` allows: the others are left out.
pub(super) fn copy(from: &Path, to: &Path, access: Option<&Access>) -> Result<()> {
    let mut left = vec![(from.to_path_buf(), to.to_path_buf(), 0)];
    let (mut files, mut bytes) = (0, 0);
    while let Some((from, to, depth)) = left.pop() {
        ensure!(
            depth <= MAX_DEPTH,
            "too many folders inside each other in this template"
        );
        std::fs::create_dir_all(&to).with_context(|| format!("cannot create {}", to.display()))?;
        let entries = std::fs::read_dir(&from);
        for entry in entries.with_context(|| format!("cannot read {}", from.display()))? {
            let entry = entry?;
            let place = to.join(entry.file_name());
            let path = match access {
                Some(access) => access.resolve(&entry.path()).ok(),
                None => Some(entry.path()),
            };
            let Some((path, info)) =
                path.and_then(|path| Some((path.clone(), path.metadata().ok()?)))
            else {
                continue;
            };
            if info.is_dir() && entry.file_name() != ".git" {
                left.push((path, place, depth + 1));
            } else if info.is_file() {
                files += 1;
                bytes += info.len();
                ensure!(
                    files <= MAX_FILES && bytes <= MAX_BYTES,
                    "this folder is too large for a template"
                );
                // Without the permissions: a template can be in a protected folder.
                std::fs::read(&path)
                    .and_then(|data| std::fs::write(&place, data))
                    .with_context(|| format!("cannot copy {}", path.display()))?;
            }
        }
    }
    Ok(())
}

/// Checks the name of a new template of the storage folder. It is the name of a folder
/// on every system. The application has the same rule, to explain it in the language of
/// the user: `nameProblem` in `app/ui/editor/home.js`.
pub(super) fn check_name(name: &str) -> Result<()> {
    const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];
    // Windows also keeps `com1` to `com9` and `lpt1` to `lpt9`, with any extension.
    let first = name.split('.').next().unwrap_or_default().trim_end();
    let first = first.to_lowercase();
    let port = first
        .strip_prefix("com")
        .or_else(|| first.strip_prefix("lpt"));
    let is_port = port.is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']));
    let mut parts = Path::new(name).components();
    let single = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    );
    let wrong = |c: char| c.is_control() || r#"/\<>:"|?*"#.contains(c);
    let valid = single
        && name.len() <= 100
        && name.trim() == name
        && !name.starts_with(['.', '-'])
        && !name.ends_with('.')
        && !name.contains(wrong)
        && !is_port
        && !RESERVED.contains(&first.as_str());
    ensure!(valid, "this name cannot be used for a template: {name}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(files: &[(&str, &str)]) -> (TempDir, Draft) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("house");
        for (name, text) in files {
            store(&folder.join(name), text.as_bytes()).unwrap();
        }
        let draft = Draft::open(folder.to_str().unwrap()).unwrap();
        (dir, draft)
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_string())
    }

    #[test]
    fn the_template_only_changes_when_it_is_saved() {
        let yaml = "# Ours\ncolor: \"#111111\" # dark\n";
        let (_dir, mut draft) = template(&[(SETTINGS, yaml), ("cover.md", "A")]);
        let source = draft.source().join(SETTINGS);
        draft.set(&["color"], Some(&text("#222222"))).unwrap();
        draft.set(&["page", "format"], Some(&text("a5"))).unwrap();
        assert!(draft.is_changed());
        assert_eq!(std::fs::read_to_string(&source).unwrap(), yaml);
        draft.save().unwrap();
        assert!(!draft.is_changed());
        assert_eq!(
            std::fs::read_to_string(&source).unwrap(),
            "# Ours\ncolor: \"#222222\" # dark\npage:\n  format: a5\n"
        );
    }

    #[test]
    fn going_back_leaves_nothing_to_save() {
        let (_dir, mut draft) = template(&[(SETTINGS, "font: A\n")]);
        draft.set(&["font"], Some(&text("B"))).unwrap();
        draft.set(&["font"], Some(&text("A"))).unwrap();
        assert!(!draft.is_changed());
    }

    #[test]
    fn a_wrong_value_changes_nothing() {
        let (_dir, mut draft) = template(&[(SETTINGS, "")]);
        for (path, value) in [
            (&["color"] as &[&str], "blue-ish"),
            (&["page", "format"], "a99"),
            (&["headings", "level-1", "size"], "big"),
            (&["headings", "level-9", "size"], "1pt"),
        ] {
            assert!(draft.set(path, Some(&text(value))).is_err(), "{path:?}");
        }
        assert!(!draft.is_changed());
    }

    #[test]
    fn a_text_without_size_is_kept() {
        let (_dir, mut draft) = template(&[(SETTINGS, "")]);
        draft.set(&["font-size"], Some(&text("0pt"))).unwrap();
        let path = ["headings", "level-1", "size"];
        draft.set(&path, Some(&text("0em"))).unwrap();
        assert!(draft.is_changed());
    }

    #[test]
    fn a_change_of_another_program_is_noticed() {
        let (_dir, mut draft) = template(&[(SETTINGS, "font: A\n"), ("cover.md", "A")]);
        draft.set(&["font"], Some(&text("B"))).unwrap();
        // This one is not changed here: it stays.
        std::fs::write(draft.source().join("cover.md"), "B").unwrap();
        assert!(draft.conflicts().is_empty());
        std::fs::write(draft.source().join(SETTINGS), "font: C\n").unwrap();
        assert_eq!(draft.conflicts(), [SETTINGS]);
        draft.save().unwrap();
        let saved = |name: &str| std::fs::read_to_string(draft.source().join(name)).unwrap();
        assert_eq!(
            (saved(SETTINGS), saved("cover.md")),
            ("font: B\n".into(), "B".into())
        );
    }

    #[test]
    fn broken_settings_are_not_saved() {
        let (_dir, mut draft) = template(&[(SETTINGS, "font: A\n")]);
        draft.set_text(SETTINGS, "font: [").unwrap();
        assert!(draft.settings().is_err());
        assert!(draft.save().is_err());
        assert!(draft.is_changed());
    }

    #[test]
    fn only_the_texts_of_the_template_are_written() {
        let (dir, mut draft) = template(&[(SETTINGS, ""), ("parts/a.typ", "x")]);
        draft.set_text("parts/a.typ", "y").unwrap();
        draft.set_text("cover.md", "# $title$").unwrap();
        for name in ["../a.md", "b.md", "/etc/a.md"] {
            assert!(draft.set_text(name, "").is_err(), "{name}");
        }
        assert!(!dir.path().join("a.md").exists());
        let names: Vec<String> = draft.texts().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, [SETTINGS, "cover.md", "parts/a.typ"]);
    }

    #[test]
    fn an_added_file_does_not_replace_another() {
        let (dir, mut draft) = template(&[(SETTINGS, ""), ("logo.png", "old")]);
        let logo = dir.path().join("logo.png");
        std::fs::write(&logo, "new").unwrap();
        assert_eq!(draft.add(&logo, Asset::Image).unwrap(), "logo-2.png");
        assert_eq!(draft.add(&logo, Asset::Image).unwrap(), "logo-2.png");
        assert_eq!(draft.images(), ["logo-2.png", "logo.png"]);
        std::fs::write(dir.path().join("a.sh"), "").unwrap();
        assert!(draft.add(&dir.path().join("a.sh"), Asset::Image).is_err());
        assert!(draft.add(&logo, Asset::Font).is_err());
    }

    #[test]
    fn a_font_is_added_with_its_name() {
        let (_dir, mut draft) = template(&[(SETTINGS, "")]);
        let font = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("templates/report/fonts/IBMPlexSans-Regular.ttf");
        assert_eq!(draft.add(&font, Asset::Font).unwrap(), "IBM Plex Sans");
        assert!(draft
            .folder()
            .join("fonts/IBMPlexSans-Regular.ttf")
            .is_file());
        assert!(draft.fonts().contains(&"IBM Plex Sans".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_does_not_bring_a_file_from_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("house");
        store(&folder.join(SETTINGS), b"").unwrap();
        std::fs::write(dir.path().join("secret.png"), "x").unwrap();
        std::os::unix::fs::symlink("../secret.png", folder.join("logo.png")).unwrap();
        std::os::unix::fs::symlink(".", folder.join("again")).unwrap();
        // A folder inside itself has no end.
        assert!(Draft::open(folder.to_str().unwrap()).is_err());
        std::fs::remove_file(folder.join("again")).unwrap();
        let draft = Draft::open(folder.to_str().unwrap()).unwrap();
        assert!(draft.images().is_empty());
    }

    /// What the working copy leaves out must not come back when it is saved.
    #[cfg(unix)]
    #[test]
    fn nothing_is_written_through_a_link_that_leads_elsewhere() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("house");
        store(&folder.join(SETTINGS), b"font: A\n").unwrap();
        std::fs::create_dir(dir.path().join("other")).unwrap();
        // Links to nothing, to a folder and to a file.
        symlink("../new.md", folder.join("cover.md")).unwrap();
        symlink("../other", folder.join("fonts")).unwrap();
        std::fs::write(dir.path().join("secret.png"), "x").unwrap();
        symlink("../secret.png", folder.join("logo.png")).unwrap();
        let open = || Draft::open(folder.to_str().unwrap()).unwrap();

        let mut draft = open();
        draft.set(&["font"], Some(&text("B"))).unwrap();
        draft.set_text("cover.md", "# A").unwrap();
        let err = format!("{:#}", draft.save().unwrap_err());
        assert!(err.contains("cover.md leads out of the template"), "{err}");
        assert!(!dir.path().join("new.md").exists());
        // All or nothing.
        let settings = std::fs::read_to_string(folder.join(SETTINGS)).unwrap();
        assert_eq!((settings.as_str(), draft.is_changed()), ("font: A\n", true));

        let mut draft = open();
        let font = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("templates/report/fonts/IBMPlexSans-Regular.ttf");
        draft.add(&font, Asset::Font).unwrap();
        assert!(draft.save().is_err());
        assert_eq!(
            std::fs::read_dir(dir.path().join("other")).unwrap().count(),
            0
        );

        let mut draft = open();
        let logo = dir.path().join("logo.png");
        std::fs::write(&logo, "new").unwrap();
        assert_eq!(draft.add(&logo, Asset::Image).unwrap(), "logo-2.png");
        draft.save().unwrap();
        assert_eq!(std::fs::read(dir.path().join("secret.png")).unwrap(), b"x");
        assert_eq!(std::fs::read(folder.join("logo-2.png")).unwrap(), b"new");
    }

    #[test]
    fn a_folder_that_was_removed_is_written_in_full() {
        let (_dir, mut draft) = template(&[
            (SETTINGS, "cover: cover.md\n"),
            ("cover.md", "A"),
            ("fonts/a.txt", "B"),
        ]);
        let source = draft.source().to_path_buf();
        draft.set(&["font"], Some(&text("B"))).unwrap();
        std::fs::remove_dir_all(&source).unwrap();
        assert_eq!(draft.conflicts(), [SETTINGS]);
        draft.save().unwrap();
        for name in [SETTINGS, "cover.md", "fonts/a.txt"] {
            assert!(source.join(name).is_file(), "{name}");
        }
        assert!(!draft.is_changed());
    }

    #[test]
    fn built_in_templates_cannot_be_changed() {
        assert!(Draft::open("report").is_err());
    }

    #[test]
    fn a_name_is_the_one_of_a_folder() {
        for name in ["house", "Notre charte 2", "é", "com", "com10", "a.nul"] {
            assert!(check_name(name).is_ok(), "{name}");
        }
        for name in [
            "", " a", ".a", "..", "a/b", r"a\b", "a:b", "nul", "a.", "-a", "COM1", "lpt9.old",
            "Con.a",
        ] {
            assert!(check_name(name).is_err(), "{name}");
        }
    }
}
