//! What the user chooses for a conversion, whatever the interface.

use std::path::PathBuf;

/// Choices that come before the settings of the document. The default ones leave
/// everything to these settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    /// Name of a stored or built-in template, or path of its folder.
    pub template: Option<String>,
    /// Typst file: replaces the default style, or adjusts the template.
    pub style: Option<PathBuf>,
    /// Such as `fr` or `pt-BR`.
    pub lang: Option<String>,
    /// Table of contents: added, or removed.
    pub toc: Option<bool>,
    /// Folders that the document can read, besides its own.
    pub allow: Vec<PathBuf>,
    /// Downloads the images whose address starts with `https://`.
    pub remote_images: bool,
    /// PDF standards to follow, such as `a-2b`.
    pub pdf_standards: Vec<String>,
    /// The same document will be converted again: more is kept in memory, to
    /// make the next conversion faster.
    pub repeated: bool,
}
