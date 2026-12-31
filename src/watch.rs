//! Tells when the files of a document change, to convert it again.
//!
//! The size and the date of the files are compared a few times per second. This
//! also works where the system does not tell the changes: network folders,
//! containers, files that an editor replaces instead of writing them.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;

use crate::access::{is_below, Access, Refusal};
use crate::document::CONFIG_FILE;
use crate::meta::{self, Metadata, Value};
use crate::{compile, disk, remote, storage, template, Options};

/// Shortest time between two looks at the files.
const PAUSE: Duration = Duration::from_millis(250);
/// Longest one, for a folder that is slow to read.
const LONG_PAUSE: Duration = Duration::from_secs(5);
/// A file is read once it has not changed for this time.
const QUIET: Duration = Duration::from_millis(200);
/// The same for a file that is missing or empty, as it is in the middle of a save.
const EMPTY: Duration = Duration::from_secs(2);

/// What tells that a file has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stamp {
    Missing,
    /// Its date changes with each file written there, such as the PDF.
    Folder,
    File(u64, Option<SystemTime>),
}

pub type Stamps = BTreeMap<PathBuf, Stamp>;

fn stamp(path: &Path) -> Stamp {
    match path.metadata() {
        Ok(info) if info.is_dir() => Stamp::Folder,
        Ok(info) => Stamp::File(info.len(), info.modified().ok()),
        Err(_) => Stamp::Missing,
    }
}

thread_local! {
    /// Files read by the conversion under way, if someone wants to know.
    static NOTED: RefCell<Option<Stamps>> = const { RefCell::new(None) };
}

/// Tells that a conversion depends on a file, which may not exist. To be called
/// before the file is read: a change during the conversion is then seen.
pub fn note(path: &Path) {
    NOTED.with_borrow_mut(|noted| {
        if let Some(files) = noted {
            look(path, files);
        }
    });
}

/// The same for files that another thread has read: `look` gives their stamps.
pub fn note_all(read: Stamps) {
    NOTED.with_borrow_mut(|noted| {
        if let Some(files) = noted {
            for (path, stamp) in read {
                files.entry(path).or_insert(stamp);
            }
        }
    });
}

/// Adds the stamp of a file that is about to be read.
pub fn look(path: &Path, files: &mut Stamps) {
    if !files.contains_key(path) {
        files.insert(path.to_path_buf(), stamp(path));
    }
}

/// Files whose stamps are not the same.
fn changed<'s>(old: &'s Stamps, new: &'s Stamps) -> impl Iterator<Item = &'s PathBuf> {
    let differ = |path: &&PathBuf| {
        let of = |stamps: &Stamps| stamps.get(*path).copied().unwrap_or(Stamp::Missing);
        of(old) != of(new)
    };
    let added = new.keys().filter(|path| !old.contains_key(*path));
    old.keys().chain(added).filter(differ)
}

/// Decides when the files of a document have to be read again.
#[derive(Debug, Default)]
struct Changes {
    /// Files as they were converted.
    converted: Stamps,
    /// Files at the last look, and the time of their last change.
    last: Stamps,
    since: Option<Instant>,
}

impl Changes {
    fn new(converted: Stamps) -> Self {
        Self {
            last: converted.clone(),
            converted,
            since: None,
        }
    }

    /// Takes a new look into account. True when something has changed and the
    /// files are stable.
    fn look(&mut self, stamps: Stamps, now: Instant) -> bool {
        if self.since.is_none() || changed(&self.last, &stamps).next().is_some() {
            self.since = Some(now);
        }
        self.last = stamps;
        let mut wait = None;
        for path in changed(&self.converted, &self.last) {
            let partial = matches!(
                self.last.get(path),
                None | Some(Stamp::Missing | Stamp::File(0, _))
            );
            wait = wait.max(Some(if partial { EMPTY } else { QUIET }));
        }
        let stable = self.since.map(|since| now.duration_since(since));
        wait.is_some_and(|wait| stable >= Some(wait))
    }
}

/// PDFs that are written: they never are a reason to convert.
#[derive(Debug, Default)]
pub struct Outputs(Vec<(PathBuf, PathBuf)>);

impl Outputs {
    pub fn new<'p>(paths: impl IntoIterator<Item = &'p Path>) -> Self {
        let places = paths
            .into_iter()
            .filter_map(|path| Some((path.file_name()?.into(), disk::identity(path))));
        Self(places.collect())
    }

    fn contains(&self, path: &Path) -> bool {
        let name = path.file_name().map(|name| name.to_string_lossy());
        self.0.iter().any(|(output, place)| {
            // The name alone is compared first: it does not need the disk.
            name.as_ref()
                .is_some_and(|n| n.eq_ignore_ascii_case(&output.to_string_lossy()))
                && disk::identity(path) == *place
        })
    }
}

/// Files that a document can depend on, whether they exist or not.
#[derive(Debug, Default)]
struct Sources {
    files: BTreeSet<PathBuf>,
    /// Folders of templates: all that they hold counts.
    folders: BTreeSet<PathBuf>,
}

impl Sources {
    /// Files named by the options and by the settings. The settings are
    /// read here again, without the rules of a conversion, since they also count
    /// when the conversion fails.
    fn new(options: &Options, inputs: &[PathBuf]) -> Self {
        let mut sources = Self::default();
        let mut allowed = options.allow.clone();
        for path in storage::places(CONFIG_FILE) {
            if let Some(config) = read_settings(&path) {
                let dir = path.parent().unwrap_or(Path::new(""));
                if let Some(folders) = config.get("allow") {
                    texts(folders, &mut |folder| allowed.push(dir.join(folder)));
                }
                sources.settings(&config, dir, None);
            }
            sources.files.insert(path);
        }
        let open = |dir: &Path| {
            let mut access = Access::new(dir);
            allowed.iter().for_each(|f| access.allow_folder(f));
            access
        };
        sources.files.extend(options.style.clone());
        if let Some(spec) = &options.template {
            sources.template(spec, Path::new("."), None);
        }
        for input in inputs {
            sources.files.insert(input.clone());
            let folder = match input.parent() {
                Some(dir) if !dir.as_os_str().is_empty() => dir,
                _ => Path::new("."),
            };
            let Ok(base) = folder.canonicalize() else {
                continue;
            };
            let text = std::fs::read_to_string(input).unwrap_or_default();
            if let Ok((header, _)) = meta::split(&text) {
                sources.settings(&header, &base, Some(&open(&base)));
            }
            // A nearer file can appear.
            let mut configs = base.ancestors().map(|dir| (dir, dir.join(CONFIG_FILE)));
            let used = configs.find(|(_, path)| {
                sources.files.insert(path.clone());
                path.is_file()
            });
            if let Some((dir, config)) = used.and_then(|(d, p)| Some((d, read_settings(&p)?))) {
                sources.settings(&config, dir, Some(&open(dir)));
            }
        }
        for dir in sources.folders.clone() {
            if let Some(settings) = read_settings(&dir.join(template::SETTINGS)) {
                sources.settings(&settings, &dir, Some(&open(&dir)));
            }
        }
        sources
    }

    /// Any text of the settings can be the name of a file: looking for one that
    /// does not exist costs nothing. A document only names what it can read.
    fn settings(&mut self, settings: &Metadata, dir: &Path, access: Option<&Access>) {
        if let Some(spec) = settings.text("template") {
            self.template(spec, dir, access);
        }
        for (_, value) in &settings.0 {
            texts(value, &mut |text| {
                let path = dir.join(text);
                if can_look(&path, access) {
                    self.files.insert(path);
                }
            });
        }
    }

    fn template(&mut self, spec: &str, dir: &Path, access: Option<&Access>) {
        if !template::is_path(spec) {
            if is_below(Path::new(spec)) {
                let stored = Path::new("templates").join(spec);
                self.folders.extend(storage::places(stored));
            }
        } else if can_look(&dir.join(spec), access) {
            self.folders.insert(dir.join(spec));
        }
    }

    /// Current stamps of all the files. `seen` holds those already read in this
    /// look, for the other documents.
    fn stamps(&self, outputs: &Outputs, seen: &mut Stamps) -> Stamps {
        let mut files = self.files.clone();
        for folder in &self.folders {
            walk(folder, 0, &mut files);
        }
        files.retain(|path| !outputs.contains(path));
        files
            .into_iter()
            .map(|path| {
                let stamp = *seen.entry(path.clone()).or_insert_with(|| stamp(&path));
                (path, stamp)
            })
            .collect()
    }
}

fn can_look(path: &Path, access: Option<&Access>) -> bool {
    access.is_none_or(|access| access.resolve(path) != Err(Refusal::Outside))
}

fn read_settings(path: &Path) -> Option<Metadata> {
    meta::parse_file(&String::from_utf8(disk::read(path).ok()?).ok()?).ok()
}

/// Calls `found` with each text of a setting that can be a path.
fn texts(value: &Value, found: &mut dyn FnMut(&str)) {
    /// Longer than any path.
    const MAX: usize = 4096;
    match value {
        Value::Text(text) if text.len() < MAX && !text.is_empty() && !text.contains('\n') => {
            found(text);
        }
        Value::List(values) => values.iter().for_each(|v| texts(v, found)),
        Value::Map(map) => map.iter().for_each(|(_, v)| texts(v, found)),
        _ => {}
    }
}

/// Adds the files of a template folder. The hidden ones, such as `.git`, do not
/// count, and the search stops in a folder that is no template.
fn walk(folder: &Path, depth: usize, files: &mut BTreeSet<PathBuf>) {
    const MAX_DEPTH: usize = 5;
    const MAX_FILES: usize = 2000;
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= MAX_FILES {
            return;
        }
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        // A link to a folder is not followed: it could go round in circles.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if depth < MAX_DEPTH {
                walk(&entry.path(), depth + 1, files);
            }
        } else {
            files.insert(entry.path());
        }
    }
}

/// Files that a document depends on, as its last conversion found them.
#[derive(Debug, Default)]
pub struct Watcher {
    sources: Sources,
    changes: Changes,
}

impl Watcher {
    /// Runs a conversion of these inputs, and finds out what to watch. It has to
    /// stay on this thread.
    pub fn record<T>(
        &mut self,
        options: &Options,
        inputs: &[PathBuf],
        outputs: &Outputs,
        convert: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let mut sources = Sources::new(options, inputs);
        let mut stamps = sources.stamps(outputs, &mut Stamps::new());
        NOTED.set(Some(Stamps::new()));
        let result = convert();
        let noted = NOTED.take().unwrap_or_default();
        for (path, stamp) in noted {
            if !outputs.contains(&path) {
                stamps.entry(path.clone()).or_insert(stamp);
                sources.files.insert(path);
            }
        }
        if result.is_err() {
            // The conversion stopped before it read all its files: those of the
            // last one still count.
            let old = std::mem::take(&mut self.sources);
            for (path, stamp) in old.stamps(outputs, &mut Stamps::new()) {
                stamps.entry(path).or_insert(stamp);
            }
            sources.files.extend(old.files);
            sources.folders.extend(old.folders);
        }
        self.sources = sources;
        self.changes = Changes::new(stamps);
        // What this conversion used makes the next one faster. The rest would make
        // the memory grow.
        compile::trim_cache();
        remote::trim();
        result
    }

    /// Looks at the files. True when some have changed and are stable. `seen` is
    /// shared by the documents of one look.
    pub fn has_changed(&mut self, outputs: &Outputs, seen: &mut Stamps) -> bool {
        let stamps = self.sources.stamps(outputs, seen);
        self.changes.look(stamps, Instant::now())
    }
}

/// Time to wait before the next look at the files, from the time that the last one
/// took: slow files are looked at less often.
pub fn pause(look: Duration) -> Duration {
    (look * 20).clamp(PAUSE, LONG_PAUSE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn file(size: u64, date: u64) -> Stamp {
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(date);
        Stamp::File(size, Some(date))
    }

    fn stamps(list: &[(&str, Stamp)]) -> Stamps {
        list.iter().map(|(p, s)| (PathBuf::from(p), *s)).collect()
    }

    #[test]
    fn a_change_is_told_once_the_file_is_stable() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut changes = Changes::new(stamps(&[("a", file(5, 1)), ("b", Stamp::Missing)]));
        let same = || stamps(&[("a", file(5, 1)), ("b", Stamp::Missing)]);
        assert!(!changes.look(same(), at(0)));
        assert!(!changes.look(same(), at(60_000)));
        // A save in two steps.
        let step = |size| stamps(&[("a", file(size, 2)), ("b", Stamp::Missing)]);
        assert!(!changes.look(step(6), at(60_100)));
        assert!(!changes.look(step(7), at(60_350)));
        assert!(!changes.look(step(7), at(60_500)));
        assert!(changes.look(step(7), at(60_600)));
    }

    #[test]
    fn a_file_that_is_missing_for_a_moment_is_not_a_change() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let before = || stamps(&[("a", file(5, 1))]);
        for partial in [Stamp::Missing, file(0, 2)] {
            let mut changes = Changes::new(before());
            assert!(!changes.look(stamps(&[("a", partial)]), at(0)));
            assert!(!changes.look(stamps(&[("a", partial)]), at(1500)));
            // The same file is back.
            assert!(!changes.look(before(), at(1600)));
            assert!(!changes.look(before(), at(9000)));
            // It stays so.
            assert!(!changes.look(stamps(&[("a", partial)]), at(9100)));
            assert!(changes.look(stamps(&[("a", partial)]), at(11_200)));
        }
    }

    #[test]
    fn new_and_removed_files_are_changes() {
        let old = stamps(&[("a", file(1, 1)), ("b", file(1, 1)), ("d", Stamp::Missing)]);
        let new = stamps(&[("a", file(1, 1)), ("c", file(1, 1)), ("d", Stamp::Folder)]);
        let names: Vec<_> = changed(&old, &new).map(|p| p.to_string_lossy()).collect();
        assert_eq!(names, ["b", "d", "c"]);
        // A missing file that was not known is nothing new.
        assert_eq!(
            changed(&stamps(&[]), &stamps(&[("a", Stamp::Missing)])).count(),
            0
        );
    }

    /// Files of `dir` that a document depends on, by their names.
    fn sources(dir: &Path, options: &Options) -> Vec<String> {
        let sources = Sources::new(options, &[dir.join("docs/a.md")]);
        let pdf = dir.join("docs/a.pdf");
        let stamps = sources.stamps(&Outputs::new([&*pdf]), &mut Stamps::new());
        let mut names: Vec<String> = stamps
            .keys()
            .filter_map(|path| path.strip_prefix(dir).ok())
            .map(|path| {
                path.to_string_lossy()
                    .replace('\\', "/")
                    .replace("/./", "/")
            })
            .collect();
        names.sort();
        names
    }

    fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for (name, text) in files {
            let path = root.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        (dir, root)
    }

    #[test]
    fn the_files_named_by_the_settings_are_watched() {
        let (_dir, root) = folder(&[
            (
                "docs/a.md",
                "---\nlogo: logo.png\ncover: {content: cover.md}\n---\n",
            ),
            ("benzaiten.yaml", "last-page: end.pdf\ntemplate: ./house\n"),
            ("house/template.yaml", "footer: foot.typ\n"),
            ("house/fonts/a.ttf", ""),
            ("house/.git/config", ""),
        ]);
        assert_eq!(
            sources(&root, &Options::default()),
            [
                "benzaiten.yaml",
                "docs/a.md",
                "docs/benzaiten.yaml",
                "docs/cover.md",
                "docs/logo.png",
                "end.pdf",
                "house",
                "house/fonts/a.ttf",
                "house/foot.typ",
                "house/template.yaml",
            ]
        );
    }

    #[test]
    fn a_document_does_not_make_the_program_look_outside_its_folder() {
        let (_dir, root) = folder(&[
            ("docs/a.md", "---\nlogo: ../secret.png\n---\n"),
            ("secret.png", ""),
        ]);
        // `docs/../secret.png`, or `secret.png` on Windows.
        let looks = |allow: &[&Path]| {
            let options = Options {
                allow: allow.iter().map(|f| f.to_path_buf()).collect(),
                ..Options::default()
            };
            let names = sources(&root, &options);
            names.iter().any(|name| name.ends_with("secret.png"))
        };
        assert!(!looks(&[]));
        assert!(looks(&[&root]));
    }

    #[test]
    fn a_failed_conversion_keeps_the_files_of_the_last_one() {
        let (_dir, root) = folder(&[("a.md", "a"), ("used.png", "1")]);
        let inputs = [root.join("a.md")];
        let (options, outputs) = (Options::default(), Outputs::default());
        let mut watcher = Watcher::default();
        let image = root.join("used.png");
        let read = || {
            note(&image);
            Ok(())
        };
        watcher.record(&options, &inputs, &outputs, read).unwrap();
        let failed = watcher.record(&options, &inputs, &outputs, || {
            anyhow::bail!("no") as Result<()>
        });
        assert!(failed.is_err());
        assert!(watcher.sources.files.contains(&image));
        assert!(!watcher.has_changed(&outputs, &mut Stamps::new()));
    }

    #[test]
    fn the_pdf_is_not_watched() {
        let (_dir, root) = folder(&[
            ("docs/a.md", "---\ntemplate: ./\nlogo: a.pdf\n---\n"),
            ("docs/template.yaml", ""),
            ("docs/a.pdf", ""),
            ("docs/sub/a.pdf", ""),
        ]);
        let names = sources(&root, &Options::default());
        assert!(names.contains(&"docs/sub/a.pdf".to_string()), "{names:?}");
        assert!(!names.contains(&"docs/a.pdf".to_string()), "{names:?}");
    }
}
