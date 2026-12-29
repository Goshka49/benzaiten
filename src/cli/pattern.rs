//! Names of files with `*` or `?`.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

/// Whether the name of a file holds `*` or `?`.
pub fn is_pattern(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().contains(['*', '?']))
}

/// Files that a pattern such as `docs/*.md` names, in the order of their names.
/// Most shells do this themselves, but not those of Windows.
pub fn expand(pattern: &Path) -> Result<Vec<PathBuf>> {
    let folder = pattern.parent().unwrap_or(Path::new(""));
    let name = pattern.file_name().unwrap_or_default().to_string_lossy();
    let place = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    let entries =
        std::fs::read_dir(place).with_context(|| format!("cannot read {}", place.display()))?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| matches(&name, &entry.file_name().to_string_lossy()))
        .map(|entry| folder.join(entry.file_name()))
        .filter(|path| path.is_file())
        .collect();
    if files.is_empty() {
        bail!("no file matches {}", pattern.display());
    }
    files.sort();
    Ok(files)
}

/// Whether a name follows a pattern: `*` is any text, `?` any character. Case
/// does not count, as on Windows.
fn matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.to_lowercase().chars().collect();
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let (mut p, mut n) = (0, 0);
    // Place after the last `*`, and start of the text that follows it.
    let mut retry = None;
    while n < name.len() {
        if pattern.get(p) == Some(&'*') {
            p += 1;
            retry = Some((p, n));
        } else if pattern.get(p).is_some_and(|c| *c == '?' || *c == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((after, start)) = retry {
            // The `*` takes one more character.
            p = after;
            n = start + 1;
            retry = Some((after, n));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_name_files() {
        for (pattern, name) in [
            ("*.md", "a.md"),
            ("*.md", "A.MD"),
            ("*.md", "a.md.md"),
            ("*", "a"),
            ("?.md", "é.md"),
            ("a*b*c", "aXbXbc"),
            ("a*", "a"),
        ] {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("*.md", "a.mdx"),
            ("*.md", "md"),
            ("?.md", ".md"),
            ("a?", "a"),
            ("a*b", "abc"),
        ] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
        // Without trying all the ways to share the text.
        assert!(!matches(&"*a".repeat(50), &"a".repeat(49)));
    }

    #[test]
    fn a_pattern_gives_the_files_of_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.md", "a.md", "c.txt"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        std::fs::create_dir(dir.path().join("folder.md")).unwrap();
        let pattern = dir.path().join("*.md");
        assert!(is_pattern(&pattern) && !is_pattern(dir.path()));
        let expected = ["a.md", "b.md"].map(|name| dir.path().join(name));
        assert_eq!(expand(&pattern).unwrap(), expected);
        let err = expand(&dir.path().join("*.odt")).unwrap_err().to_string();
        assert!(err.contains("no file matches"), "{err}");
        // The names stay as short as the pattern.
        assert!(expand(Path::new("Cargo.*"))
            .unwrap()
            .contains(&"Cargo.toml".into()));
    }
}
