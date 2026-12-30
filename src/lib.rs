//! Benzaiten: Markdown to PDF conversion through Typst.
//!
//! A conversion goes from [`Input`] and [`Options`] to a [`Document`], then to a PDF
//! with [`compile::Compiler`]. The command line is one interface on top of that, in
//! the `cli` feature; the desktop application is another one.

pub mod access;
mod attachments;
mod bibliography;
mod check;
pub mod choices;
#[cfg(feature = "cli")]
mod cli;
pub mod compile;
#[cfg(feature = "cli")]
pub mod completion;
pub mod convert;
pub mod directives;
mod disk;
mod document;
pub mod escape;
mod fix;
mod html;
pub mod layout;
mod lists;
mod math;
mod mermaid;
pub mod meta;
mod office;
mod options;
pub mod output;
pub mod pages;
pub mod pdf_image;
#[cfg(feature = "preview")]
pub mod preview;
mod refs;
pub mod remote;
pub mod settings;
mod source;
mod standards;
mod storage;
pub mod template;
pub mod watch;
mod yaml_edit;

#[cfg(feature = "cli")]
pub use cli::{prepare, run, say, Args};
pub use document::{assemble, Document, Input, CONFIG_FILE, DEFAULT_STYLE};
pub use fix::Fix;
pub use options::Options;

use std::path::{Path, PathBuf};

/// Default output path: same folder, .pdf extension.
pub fn default_output(input: &Path) -> PathBuf {
    input.with_extension("pdf")
}

/// Text for the terminal. Control characters, which a document can hold, could
/// change its title or hide other lines. The marks of the direction of the text
/// could show a name in another order: `a\u{202e}fdp.exe` looks like `aexe.pdf`.
pub fn printable(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' | '\t' => c,
            '\u{61c}' | '\u{200e}' | '\u{200f}' => '\u{fffd}',
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '\u{fffd}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}

/// Name of a file in the messages, always on one line.
fn shown(path: &Path) -> String {
    one_line(&path.display().to_string())
}

/// Text of a document in a message. A second line could be taken for another
/// message.
fn one_line(text: &str) -> String {
    printable(text).replace(['\n', '\t'], "\u{fffd}")
}

/// Whether two paths lead to the same file, which may not exist yet.
pub fn is_same_file(a: &Path, b: &Path) -> bool {
    disk::identity(a) == disk::identity(b)
}
