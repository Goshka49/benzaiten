//! Option that would accept what a document was refused.
//!
//! A message can quote a document, so an interface must never look for the option
//! in its text: the document could make it name another folder.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::{access, one_line};

/// Option that would solve the problem of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fix {
    /// A folder to add to `Options::allow`.
    Allow(PathBuf),
    /// `Options::remote_images`.
    RemoteImages,
}

impl Fix {
    /// What the user has to allow to read a refused path.
    pub(crate) fn allow(path: &Path) -> Self {
        let path = access::target(path);
        Self::Allow(path.parent().unwrap_or(&path).to_path_buf())
    }

    /// The same option for the single click of an interface, with the real folder:
    /// a link of the document could lead anywhere. `None` for a folder that does not
    /// exist, a whole disk, or what holds the personal folder.
    pub fn for_click(&self) -> Option<Self> {
        let Self::Allow(folder) = self else {
            return Some(self.clone());
        };
        let folder = real(folder)?;
        (!is_wide(&folder) && folder.is_dir()).then_some(Self::Allow(folder))
    }

    /// Fix of an error, if it has one.
    pub fn of(error: &anyhow::Error) -> Option<Self> {
        let outside = error.chain().find_map(|e| e.downcast_ref::<Outside>());
        outside.and_then(|outside| Self::advice(&outside.0))
    }

    /// The same as `allow`, unless it opens far more than this path: the user has to
    /// think of it.
    pub(crate) fn advice(path: &Path) -> Option<Self> {
        Some(Self::allow(path)).filter(|fix| match fix {
            // A link can lead to a whole disk.
            Self::Allow(folder) => {
                !is_wide(folder) && !real(folder).is_some_and(|folder| is_wide(&folder))
            }
            Self::RemoteImages => true,
        })
    }
}

/// Folder without links, `None` if it does not exist. On Windows, looking at one of
/// the network is enough to connect to it.
fn real(folder: &Path) -> Option<PathBuf> {
    if access::is_network(folder) {
        return None;
    }
    folder.canonicalize().ok()
}

/// Whether it is a whole disk, or holds the personal folder.
fn is_wide(folder: &Path) -> bool {
    let homes = std::env::home_dir().map(|home| [home.canonicalize().ok(), Some(home)]);
    folder.parent().is_none()
        || homes
            .into_iter()
            .flatten()
            .flatten()
            .any(|home| home.starts_with(folder))
}

/// Folder as an argument that a user can copy in a terminal. A document chooses the
/// name: nothing in it can be a command. `None` if it cannot be written so.
fn quoted(folder: &Path, windows: bool) -> Option<String> {
    let name = folder.to_str()?;
    if name.contains(char::is_control) {
        return None;
    }
    // `%` is for cmd, and PowerShell takes the curved quotes for straight ones.
    let special: &[char] = if windows {
        &['"', '$', '`', '%', '!', '\u{201c}', '\u{201d}', '\u{201e}']
    } else {
        &['"', '$', '`', '\\', '!']
    };
    if !name.contains(special) {
        Some(format!("\"{name}\""))
    } else if windows {
        None
    } else {
        Some(format!("'{}'", name.replace('\'', r"'\''")))
    }
}

/// How to do it with the command line.
impl fmt::Display for Fix {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Allow(folder) => match quoted(folder, cfg!(windows)) {
                Some(folder) => write!(f, "to accept it, add --allow {folder}"),
                None => f.write_str("to accept it, give its folder to --allow"),
            },
            Self::RemoteImages => f.write_str("to accept it, add --remote-images"),
        }
    }
}

/// Error for a path that a document or a template cannot use.
#[derive(Debug)]
pub(crate) struct Outside(pub PathBuf);

impl fmt::Display for Outside {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{} is outside the folder of the file that names it",
            one_line(&access::target(&self.0).display().to_string()),
        )?;
        match Fix::advice(&self.0) {
            Some(fix) => write!(f, ": {fix}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Outside {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_only_opens_a_known_and_limited_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("images")).unwrap();
        let click = |folder: PathBuf| Fix::Allow(folder).for_click();
        let images = Some(Fix::Allow(root.join("images")));
        assert_eq!(click(root.join("images")), images);
        assert_eq!(click(root.join("missing")), None);
        let disk = root.ancestors().last().unwrap().to_path_buf();
        assert_eq!(click(disk.clone()), None);
        assert_eq!(click(std::env::home_dir().unwrap()), None);
        assert_eq!(Fix::RemoteImages.for_click(), Some(Fix::RemoteImages));
        #[cfg(unix)]
        {
            let link = |to: &Path, name: &str| {
                std::os::unix::fs::symlink(to, root.join(name)).unwrap();
                click(root.join(name))
            };
            assert_eq!(link(&root.join("images"), "a"), images);
            assert_eq!(link(&disk, "b"), None);
            assert_eq!(link(&std::env::home_dir().unwrap(), "c"), None);
        }
    }

    #[test]
    fn a_folder_is_a_single_argument() {
        let unix = |name: &str| quoted(Path::new(name), false);
        let windows = |name: &str| quoted(Path::new(name), true);
        for name in [
            "/docs/my images",
            "/docs/it's",
            "C:/docs",
            "/docs/été;&|(1)",
        ] {
            assert_eq!(unix(name), Some(format!("\"{name}\"")));
            assert_eq!(windows(name), unix(name));
        }
        for (name, argument) in [
            ("/a$(b)", "'/a$(b)'"),
            ("/a`b`", "'/a`b`'"),
            ("/a\"b", "'/a\"b'"),
            ("/a!b\\", "'/a!b\\'"),
            ("/a'$b'c", r"'/a'\''$b'\''c'"),
        ] {
            assert_eq!(unix(name).as_deref(), Some(argument));
            assert_eq!(windows(name), None);
        }
        assert_eq!(windows("C:\\docs"), Some("\"C:\\docs\"".to_string()));
        assert_eq!(windows("/a%b%"), None);
        for name in ["/a\nb", "/a\u{1b}[0m", "/a\rb"] {
            assert_eq!((unix(name), windows(name)), (None, None));
        }
    }

    #[test]
    fn a_whole_disk_is_not_an_advice() {
        assert_eq!(Fix::advice(Path::new("/logo.png")), None);
        let error = Outside("/logo.png".into());
        assert!(!error.to_string().contains("--allow"), "{error}");
        assert_eq!(Fix::of(&error.into()), None);
        let home = std::env::home_dir().unwrap();
        assert_eq!(Fix::advice(&home.join("logo.png")), None);
        let fix = Fix::advice(&home.join("images/logo.png"));
        assert_eq!(fix, Some(Fix::Allow(home.join("images"))));
    }
}
