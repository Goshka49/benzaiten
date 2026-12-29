//! Option that would accept what a document was refused.
//!
//! A message can quote a document, so an interface must never look for the option
//! in its text: the document could make it name another folder.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::access;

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

    /// Whether it opens a whole disk or the personal folder: too much for the
    /// single click of an interface.
    pub fn is_wide(&self) -> bool {
        let Self::Allow(folder) = self else {
            return false;
        };
        let home = std::env::home_dir();
        folder.parent().is_none() || home.is_some_and(|home| home.starts_with(folder))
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
            access::target(&self.0).display(),
            Fix::allow(&self.0)
        )
    }
}

impl std::error::Error for Outside {}
