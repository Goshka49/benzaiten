//! Limits of the images, before the libraries that read them.
//!
//! A small file can ask for a lot: elements that are made of others, content that
//! is compressed, objects in objects. The libraries have no limit for that, and
//! nothing can stop a program that has no memory or no stack left.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::Path;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use image::ImageDecoder;
use typst::foundations::Bytes;
use typst::utils::hash128;
use typst::visualize::{ImageFormat, VectorFormat};

use crate::compile;

mod address;
mod filters;
mod nesting;
mod pdf;
mod svg;

#[cfg(test)]
pub(crate) use address::decode_base64;
pub(crate) use address::{data_bytes, strip_scheme};
pub(crate) use nesting::{is_deep, is_deep_image};
pub(crate) use svg::{addresses, is_file, IMAGES, LINKS};

pub(crate) const UNREADABLE: &str = "unreadable image";

pub(crate) const TOO_LARGE: &str = "image too large";

/// Why an image is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Problem {
    /// It would take too much memory or time.
    TooLarge,
    /// Something in it leads to itself, without any end, or stops the library.
    Circle,
    /// It is not valid. The libraries refuse it too, and nothing happens.
    Broken,
    /// It opens with a password.
    Locked,
}

impl Problem {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::TooLarge => TOO_LARGE,
            Self::Circle | Self::Broken => UNREADABLE,
            Self::Locked => "PDF protected by a password",
        }
    }
}

/// Time to check an image, and to read an SVG. A loaded computer reads the largest
/// ones in much less.
const TIME: Duration = Duration::from_secs(20);

/// Checks a file whose name, such as `a.svg`, is known. Most of the photos are checked
/// before, but not those that Typst finds in another way.
pub(crate) fn file(name: &str, data: &Bytes) -> Result<(), Problem> {
    let extension = Path::new(name).extension().and_then(|ext| ext.to_str());
    // As in Typst, the extension comes first. The code of a template can also give the
    // format of a file that has another name.
    match extension.unwrap_or_default().to_lowercase().as_str() {
        "svg" | "svgz" => vector(VectorFormat::Svg, data),
        "pdf" => vector(VectorFormat::Pdf, data),
        _ => match ImageFormat::detect(data) {
            Some(ImageFormat::Vector(format)) => vector(format, data),
            Some(ImageFormat::Raster(_)) => photo(data),
            _ => Ok(()),
        },
    }
}

/// Checks an SVG or PDF image. A document is laid out several times: the result is
/// kept.
pub(crate) fn vector(format: VectorFormat, data: &Bytes) -> Result<(), Problem> {
    type Results = BTreeMap<(bool, u128), Result<(), Problem>>;
    static CHECKED: Mutex<(usize, Results)> = Mutex::new((0, BTreeMap::new()));

    let is_svg = format == VectorFormat::Svg;
    let key = (is_svg, hash128(data));
    let checked = || {
        let mut checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
        let now = compile::generation();
        if checked.0 != now {
            *checked = (now, BTreeMap::new());
        }
        checked
    };
    if let Some(result) = checked().1.get(&key) {
        return *result;
    }
    let content = data.clone();
    let result = apart(move |end| {
        if is_svg {
            svg::check(&content, end)
        } else {
            pdf::check(&content, end)
        }
    });
    checked().1.insert(key, result);
    result
}

/// Checks in a thread. What takes too long is abandoned there.
fn apart(
    check: impl FnOnce(Instant) -> Result<(), Problem> + Send + 'static,
) -> Result<(), Problem> {
    const STACK: usize = 64 << 20;

    let (sender, receiver) = mpsc::channel();
    let end = Instant::now() + TIME;
    std::thread::Builder::new()
        .name("image check".to_string())
        .stack_size(STACK)
        .spawn(move || sender.send(check(end)))
        .map_err(|_| Problem::TooLarge)?;
    match receiver.recv_timeout(TIME) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(Problem::TooLarge),
        // The library has stopped the thread. It would stop the program too.
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(Problem::Circle),
    }
}

/// Content of an SVG that can be compressed. A few bytes can hold gigabytes.
pub(crate) fn inflate(data: &[u8]) -> Result<Cow<'_, [u8]>, Problem> {
    const MAX: usize = 50 << 20;

    if !data.starts_with(&[0x1f, 0x8b]) {
        return Ok(data.into());
    }
    let mut content = Vec::new();
    flate2::read::GzDecoder::new(data)
        .take(MAX as u64 + 1)
        .read_to_end(&mut content)
        .map_err(|_| Problem::Broken)?;
    if content.len() > MAX {
        return Err(Problem::TooLarge);
    }
    Ok(content.into())
}

/// Whether an image of the disk takes gigabytes once decoded: a few bytes can say
/// so. The author can need a larger one than those that come from elsewhere.
pub(crate) fn is_huge(data: &[u8]) -> bool {
    const MAX_PIXELS: u64 = 16_384 * 16_384;

    pixels(data) > MAX_PIXELS
}

/// Checks a photo before it is decoded: its size, and what it takes with the others of
/// the document. Typst keeps all of them in memory.
pub(crate) fn photo(data: &[u8]) -> Result<(), Problem> {
    static DECODED: Mutex<(usize, Decoded)> = Mutex::new((0, Decoded::new()));

    if is_huge(data) {
        return Err(Problem::TooLarge);
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format();
    let decoder = reader.ok().and_then(|reader| reader.into_decoder().ok());
    // The libraries tell what is wrong with a damaged one.
    let Some(decoder) = decoder else {
        return Ok(());
    };
    let mut decoded = DECODED.lock().unwrap_or_else(|e| e.into_inner());
    let now = compile::generation();
    if decoded.0 != now {
        *decoded = (now, Decoded::new());
    }
    let key = hash128(data);
    decoded.1.add(key, data.len() as u64, decoder.total_bytes())
}

/// Photos of a document. A few files of some kilobytes can take all the memory.
struct Decoded {
    known: BTreeSet<u128>,
    /// Bytes in memory that the size of the files does not explain.
    hidden: u64,
}

impl Decoded {
    const MAX: u64 = 4 << 30;
    /// How much an ordinary photo grows once decoded, at most.
    const GROWTH: u64 = 100;

    const fn new() -> Self {
        Self {
            known: BTreeSet::new(),
            hidden: 0,
        }
    }

    fn add(&mut self, key: u128, file: u64, memory: u64) -> Result<(), Problem> {
        if self.known.contains(&key) {
            return Ok(());
        }
        let hidden = self.hidden + memory.saturating_sub(file.saturating_mul(Self::GROWTH));
        if hidden > Self::MAX {
            return Err(Problem::TooLarge);
        }
        self.hidden = hidden;
        self.known.insert(key);
        Ok(())
    }
}

/// Pixels of a photo, or zero if it is something else.
fn pixels(data: &[u8]) -> u64 {
    let reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format();
    let size = reader.ok().and_then(|reader| reader.into_dimensions().ok());
    size.map_or(0, |(width, height)| u64::from(width) * u64::from(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_photos_of_a_document_have_a_limit_together() {
        const GB: u64 = 1 << 30;
        let mut decoded = Decoded::new();
        // Real photos, however many.
        for key in 0..1000 {
            assert_eq!(decoded.add(key, 3 << 20, 60 << 20), Ok(()));
        }
        // Empty ones of a few kilobytes.
        for key in 1000..1004 {
            assert_eq!(decoded.add(key, 0, GB), Ok(()));
        }
        assert_eq!(decoded.add(2000, 1000, GB), Err(Problem::TooLarge));
        // One that is repeated is decoded once.
        assert_eq!(decoded.add(1000, 0, GB), Ok(()));
        assert_eq!(decoded.add(2001, 3 << 20, 60 << 20), Ok(()));
    }
}
