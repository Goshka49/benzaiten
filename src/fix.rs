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
        // On Windows, looking at it is enough to connect to it.
        if access::is_network(folder) {
            return None;
        }
        let folder = folder.canonicalize().ok()?;
        let home = std::env::home_dir().and_then(|home| home.canonicalize().ok());
        let wide = folder.parent().is_none() || home.is_some_and(|home| home.starts_with(&folder));
        (!wide && folder.is_dir()).then_some(Self::Allow(folder))
    }

    /// Fix of an error, if it has one.
    pub fn of(error: &anyhow::Error) -> Option<Self> {
        let outside = error.chain().find_map(|e| e.downcast_ref::<Outside>());
        outside.map(|outside| Self::allow(&outside.0))
    }
}

/// How to do it with the command line.
impl fmt::Display for Fix {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Allow(folder) => {
                write!(f, "to accept it, add --allow \"{}\"", folder.display())
            }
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
            "{} is outside the folder of the file that names it: {}",
            one_line(&access::target(&self.0).display().to_string()),
            Fix::allow(&self.0)
        )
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
}
