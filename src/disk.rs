//! Files of the disk, and the virtual tree seen by Typst.
//!
//! Typst paths use `/` and refuse `\`, so a Windows path cannot be given as is.
//! `C:\brand\logo.png` becomes `/@disk/C:/brand/logo.png`. Folders are kept, so
//! that a `.typ` file can still name its neighbors by relative path.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

/// Prefix of these files in the virtual tree.
const PREFIX: &str = "/@disk/";
/// The same for a photo whose extension is the one of another format, and what follows
/// its path. Typst believes the extension first: it looks at the content when there is
/// none.
const PHOTO: &str = "/@photo/";
const PHOTO_END: &str = "/photo";
/// Starts what stands for a `\` in a file name, which is allowed outside Windows,
/// and for this character itself.
const MARK: &str = "\u{f05c}";
const BACKSLASH: &str = "\u{f05c}b";
const MARK_ITSELF: &str = "\u{f05c}m";

/// Virtual path of a file, from its canonical path.
pub fn virtual_path(path: &Path) -> String {
    to_virtual(&path.to_string_lossy(), cfg!(windows))
}

/// The same for a photo whose format is the one of its content, whatever its name says.
pub fn photo_path(path: &Path) -> String {
    let path = virtual_path(path);
    let path = path.strip_prefix(PREFIX).unwrap_or(&path);
    format!("{PHOTO}{path}{PHOTO_END}")
}

/// Path on disk of a virtual path, `None` if it is not one of these files.
pub fn real_path(path: &str) -> Option<PathBuf> {
    let photo = path
        .strip_prefix(PHOTO)
        .and_then(|path| path.strip_suffix(PHOTO_END));
    let path = photo.map_or(path.into(), |path| Cow::from(format!("{PREFIX}{path}")));
    to_real(&path, cfg!(windows)).map(PathBuf::from)
}

fn to_virtual(path: &str, windows: bool) -> String {
    if !windows {
        let path = path.trim_start_matches('/');
        let path = path.replace(MARK, MARK_ITSELF).replace('\\', BACKSLASH);
        return format!("{PREFIX}{path}");
    }
    // `canonicalize` gives `\\?\C:\…`, or `\\?\UNC\server\…` for a network path.
    let path = match path.strip_prefix(r"\\?\") {
        Some(rest) => rest.to_string(),
        None => match path.strip_prefix(r"\\") {
            Some(share) => format!(r"UNC\{share}"),
            None => path.to_string(),
        },
    };
    format!("{PREFIX}{}", path.replace('\\', "/"))
}

fn to_real(path: &str, windows: bool) -> Option<String> {
    let rest = path.strip_prefix(PREFIX)?;
    Some(if windows {
        format!(r"\\?\{}", rest.replace('/', r"\"))
    } else {
        let rest = rest.replace(BACKSLASH, "\\").replace(MARK_ITSELF, MARK);
        format!("/{rest}")
    })
}

/// Content of a file that a document names. A pipe would block the program for
/// ever, and a device may have no end. A file with holes can say that it is larger than
/// the memory, and take no place on the disk.
pub fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    const MAX: u64 = 1 << 30;

    let info = path.metadata()?;
    let kind = info.file_type();
    if kind.is_file() && info.len() > MAX {
        return Err(std::io::Error::new(
            std::io::ErrorKind::FileTooLarge,
            "file larger than 1 GB",
        ));
    }
    // Reading a folder gives the error of the system.
    if kind.is_file() || kind.is_dir() {
        return std::fs::read(path);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "not an ordinary file",
    ))
}

/// Other ways to write the same name. An accented letter is one character or two, and
/// some systems and archives change one into the other.
pub fn other_forms(name: &str) -> Vec<String> {
    if name.is_ascii() {
        return Vec::new();
    }
    let forms = [name.nfc().collect::<String>(), name.nfd().collect()];
    forms.into_iter().filter(|form| form != name).collect()
}

/// Path that is the same for all the ways to write the place of a file, which may
/// not exist yet.
pub fn identity(path: &Path) -> PathBuf {
    let new_file = || {
        let folder = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        Some(folder.canonicalize().ok()?.join(path.file_name()?))
    };
    let real = path.canonicalize().ok().or_else(new_file);
    let real = real.unwrap_or_else(|| path.to_path_buf());
    // These systems do not tell `a.pdf` from `A.pdf`.
    if cfg!(any(windows, target_os = "macos")) {
        return real.to_string_lossy().to_lowercase().into();
    }
    real
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_has_one_identity() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let new = |name: &str| identity(&dir.path().join(name));
        assert_eq!(new("a.pdf"), new("sub/../a.pdf"));
        assert_ne!(new("a.pdf"), new("sub/a.pdf"));
        let before = new("a.pdf");
        std::fs::write(dir.path().join("a.pdf"), "").unwrap();
        assert_eq!(new("a.pdf"), before);
    }

    #[test]
    fn a_file_with_holes_does_not_fill_the_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len((1 << 30) + 1).unwrap();
        let error = read(&path).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
    }

    fn there_and_back(path: &str, windows: bool) -> (String, String) {
        let virt = to_virtual(path, windows);
        assert!(!virt.contains('\\'), "{virt}");
        let real = to_real(&virt, windows).unwrap();
        (virt, real)
    }

    #[test]
    fn windows_paths() {
        let (virt, real) = there_and_back(r"\\?\C:\my brand\logo.png", true);
        assert_eq!(virt, "/@disk/C:/my brand/logo.png");
        assert_eq!(real, r"\\?\C:\my brand\logo.png");
        let (_, real) = there_and_back(r"C:\brand\logo.png", true);
        assert_eq!(real, r"\\?\C:\brand\logo.png");
        let (virt, real) = there_and_back(r"\\?\UNC\server\share\logo.png", true);
        assert_eq!(virt, "/@disk/UNC/server/share/logo.png");
        assert_eq!(real, r"\\?\UNC\server\share\logo.png");
        let (_, real) = there_and_back(r"\\server\share\logo.png", true);
        assert_eq!(real, r"\\?\UNC\server\share\logo.png");
    }

    #[test]
    fn unix_paths() {
        for path in [
            "/home/me/logo.png",
            r"/tmp/a\b 100%.png",
            // The character that stands for `\`, which a name can hold too.
            "/tmp/\u{f05c}/a\u{f05c}b\\b\\\\m\u{f05c}m.png",
        ] {
            assert_eq!(there_and_back(path, false).1, path);
        }
        assert_eq!(to_real("/images/logo.png", false), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_photo_has_no_extension_for_typst() {
        let path = Path::new("/home/me/a\\b/logo.jpg");
        let photo = photo_path(path);
        assert_eq!(Path::new(&photo).extension(), None);
        assert_eq!(real_path(&photo).as_deref(), Some(path));
        // A file with this name.
        let path = Path::new("/home/logo.jpg/photo");
        assert_eq!(real_path(&virtual_path(path)).as_deref(), Some(path));
    }
}
