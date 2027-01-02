//! Images: search, checks and markup.

use super::*;
#[cfg(test)]
pub(super) use crate::check::decode_base64;
pub(super) use crate::check::strip_scheme;
use crate::check::{self, data_bytes, TOO_LARGE, UNREADABLE};
use crate::one_line;
use crate::watch;

impl<'e> TypstWriter<'_, 'e> {
    pub(super) fn images(&mut self, images: Vec<(Image, usize)>) {
        for (mut image, line) in images {
            self.line = line;
            let found = self.find_image(&mut image);
            let wide = image.width.is_none()
                && image.height.is_none()
                && found
                    .as_ref()
                    .ok()
                    .and_then(|found| found.size)
                    .is_some_and(|(width, height)| needs_landscape(width, height));
            if wide {
                // One page per image: it fills the remaining height.
                self.close_landscape();
            }
            self.orient(wide);
            self.sep();
            let source = match found {
                Ok(found) => found.source,
                Err(problem) => {
                    self.no_image("block", &image, problem);
                    self.pending_sep = true;
                    continue;
                }
            };
            let caption = std::mem::take(&mut image.caption);
            if image.alt.trim().is_empty() {
                // Without any text, the image is a decoration: its caption tells
                // that it is not one.
                image.alt.clone_from(&caption);
            }
            if wide && self.landscape_open {
                let size = "width: 100%, height: 100%, fit: \"contain\"";
                let markup = image_call(&source, &image, size);
                self.out
                    .push_str(&format!("#block(width: 100%, height: 1fr, {markup})"));
                if !caption.is_empty() {
                    // The flexible block cannot live inside a figure: the
                    // figure only holds the caption.
                    self.out.push_str(&format!(
                        "\n#figure({NOTHING}, kind: image, caption: [{}])",
                        escape_text(&caption)
                    ));
                }
            } else {
                let markup = sized_image(&source, &image);
                self.out.push_str(&if caption.is_empty() {
                    format!("#align({}, {markup})", self.align.unwrap_or("center"))
                } else {
                    format!(
                        "#figure({markup}, kind: image, caption: [{}])",
                        escape_text(&caption)
                    )
                });
            }
            self.pending_sep = true;
        }
    }

    /// Image inside running text.
    pub(super) fn inline_image(&mut self, mut image: Image) {
        /// Below this width, in points, an image fits on any page.
        pub(super) const SMALL: f64 = 200.0;
        let source = match self.find_image(&mut image) {
            Ok(found) => found.source,
            Err(problem) => {
                self.no_image("box", &image, problem);
                return;
            }
        };
        let width = image.width.as_deref().and_then(|w| w.strip_suffix("pt"));
        let large = width.is_some_and(|w| w.parse().is_ok_and(|w: f64| w > SMALL));
        let markup = if large {
            sized_image(&source, &image)
        } else {
            image_call(&source, &image, &size_of(&image))
        };
        self.out.push_str(&format!("#box({markup});"));
    }

    /// Image that Typst can read, or what is wrong with it.
    pub(super) fn find_image(&mut self, image: &mut Image) -> Result<Found, Problem> {
        if let Some(width) = image.bad_width.take() {
            self.warn(format!(
                "image width ignored: {width} ({})",
                short_url(&image.dest)
            ));
        }
        if let Some(data) = strip_scheme(&image.dest, "data:") {
            return Ok(data_image(data)?);
        }
        if ["https://", "http://"]
            .iter()
            .any(|scheme| strip_scheme(&image.dest, scheme).is_some())
        {
            let found = self.opts.remote.image(&image.dest, check_content);
            return found
                .map(|found| Found {
                    source: format!("\"{}\"", escape_string(&found.path)),
                    size: found.size,
                })
                .map_err(Problem::Remote);
        }
        let access = self.opts.access.with(&self.opts.base_dir);
        let (source, path) = self.image_path(&image.dest, &access)?;
        let source = check_image(&source, &path, &access)?;
        if !self.files.contains(&path) {
            self.files.extend(image_files(&path, &access));
        }
        Ok(Found {
            source: format!("\"{}\"", escape_string(&source)),
            size: imagesize::size(path).ok().map(|s| (s.width, s.height)),
        })
    }

    /// Document image: path for Typst and path on disk.
    pub(super) fn image_path(
        &self,
        dest: &str,
        access: &Access,
    ) -> Result<(String, PathBuf), &'static str> {
        let mut problem = "missing image";
        let mut candidates = vec![dest.to_string(), decode(dest)];
        candidates.dedup();
        // The name on the disk can have its accents in another form.
        let others: Vec<String> = candidates
            .iter()
            .flat_map(|name| disk::other_forms(name))
            .collect();
        candidates.extend(others);
        for candidate in candidates {
            // `join` keeps an absolute path as is.
            let path = self.opts.base_dir.join(&candidate);
            let resolved = access.resolve(&path);
            if resolved != Err(Refusal::Outside) {
                // A missing image can appear later.
                watch::note(&path);
            }
            let full = match resolved {
                Ok(full) if full.is_file() => full,
                Err(Refusal::Outside) => {
                    problem = OUTSIDE;
                    continue;
                }
                _ => continue,
            };
            // Typst reads neither `\` nor what is above the document folder. The
            // names that start with `@` are those of the program.
            let outside = Path::new(&candidate).is_absolute()
                || candidate.contains('\\')
                || Path::new(&candidate).components().any(|part| match part {
                    Component::ParentDir => true,
                    Component::Normal(name) => name.to_string_lossy().starts_with('@'),
                    _ => false,
                });
            let source = if outside || self.opts.absolute_images {
                disk::virtual_path(&full)
            } else {
                candidate
            };
            return Ok((source, full));
        }
        Err(problem)
    }

    /// Visible placeholder of an image that cannot be shown, in a `block` or a
    /// `box`.
    pub(super) fn no_image(&mut self, element: &str, image: &Image, problem: Problem) {
        let dest = one_line(&short_url(&image.dest));
        let (shown, warning, fix) = match problem {
            Problem::Local(problem) => {
                let place = self.opts.base_dir.join(decode(&image.dest));
                let fix = match problem {
                    OUTSIDE => Fix::advice(&place),
                    _ => None,
                };
                let hint = fix
                    .iter()
                    .map(|fix| format!(" ({fix})"))
                    .collect::<String>();
                let text = format!("{problem}: {dest}");
                (text.clone(), format!("{text}{hint}"), fix)
            }
            // The reader of the PDF needs what the image says, and not what the
            // network of its author answered.
            Problem::Remote(reason) => {
                let shown = match image.alt.trim() {
                    "" => dest.to_string(),
                    alt => alt.to_string(),
                };
                let warning = format!("remote image not downloaded: {dest} ({reason})");
                let fix = (reason == Fix::RemoteImages.to_string()).then_some(Fix::RemoteImages);
                (shown, warning, fix)
            }
        };
        self.out.push_str(&format!(
            "#{element}(stroke: 0.5pt, inset: 8pt)[⚠ {}]",
            escape_text(&shown)
        ));
        if let Some(fix) = fix {
            self.fixes.push((self.line, warning.clone(), fix));
        }
        self.warn(warning);
    }
}

/// Why an image is not shown.
pub(super) enum Problem {
    Local(&'static str),
    Remote(String),
}

impl From<&'static str> for Problem {
    fn from(problem: &'static str) -> Self {
        Self::Local(problem)
    }
}

/// Image that Typst can read.
pub(super) struct Found {
    /// Typst expression: a path, or bytes.
    pub(super) source: String,
    /// Size in pixels, if it is known.
    pub(super) size: Option<(usize, usize)>,
}

/// An image only turns to landscape when it really benefits: at least twice as
/// wide as it is tall, and too detailed to be shrunk. Ordinary screenshots stay
/// in the text flow.
pub(super) fn needs_landscape(width: usize, height: usize) -> bool {
    width >= 1400 && width >= 2 * height
}

/// Body of a figure that only holds a caption. A figure without anything would
/// need a text that describes it.
pub(super) const NOTHING: &str = "pdf.artifact([])";

/// Image, as Typst code. One without a text that describes it is a decoration:
/// screen readers skip it.
pub(super) fn image_call(source: &str, image: &Image, size: &str) -> String {
    let mut args = source.to_string();
    let decorative = image.alt.trim().is_empty();
    if !decorative {
        args.push_str(&format!(", alt: \"{}\"", escape_string(&image.alt)));
    }
    if !size.is_empty() {
        args.push_str(&format!(", {size}"));
    }
    if decorative {
        format!("pdf.artifact(image({args}))")
    } else {
        format!("image({args})")
    }
}

/// Size requested for an image, as arguments.
pub(super) fn size_of(image: &Image) -> String {
    match (&image.width, &image.height) {
        (Some(width), _) => format!("width: {width}"),
        (None, Some(height)) => format!("height: {height}"),
        (None, None) => String::new(),
    }
}

/// Image with its size. A fixed width does not exceed the width of the page.
pub(super) fn sized_image(source: &str, image: &Image) -> String {
    match image.width.as_deref().filter(|w| !w.ends_with('%')) {
        None => image_call(source, image, &size_of(image)),
        Some(w) => {
            let width = format!("width: calc.min({w}, area.width)");
            format!("layout(area => {})", image_call(source, image, &width))
        }
    }
}

/// Images of a paragraph that holds nothing else, with their lines.
pub(super) fn standalone_images(items: &[Item]) -> Option<Vec<(Image, usize)>> {
    let mut images = Vec::new();
    for (event, line) in items {
        match event {
            Event::Image(image) => images.push((image.clone(), *line)),
            Event::Text(t) if t.trim().is_empty() => {}
            Event::SoftBreak | Event::HardBreak => {}
            _ => return None,
        }
    }
    (!images.is_empty()).then_some(images)
}

/// Address of an image for a message: the one that holds the image is cut.
pub(super) fn short_url(url: &str) -> Cow<'_, str> {
    pub(super) const MAX: usize = 40;
    match url.char_indices().nth(MAX) {
        Some((end, _)) if strip_scheme(url, "data:").is_some() => {
            format!("{}...", &url[..end]).into()
        }
        _ => url.into(),
    }
}

pub(super) const UNSUPPORTED: &str = "unsupported image format";

/// The size limit of a JPEG only appears when the PDF is written.
pub(super) const MAX_JPEG: u32 = 16_384;

/// Image written in its address, after `data:`.
pub(super) fn data_image(url: &str) -> Result<Found, &'static str> {
    let data = data_bytes(url)?;
    let data = Bytes::new(data);
    let checked = check_content(&data)?;
    let Some(ImageFormat::Raster(RasterFormat::Exchange(format))) = ImageFormat::detect(&data)
    else {
        let svg = std::str::from_utf8(&data).map_err(|_| UNREADABLE)?;
        let source = format!("bytes(\"{}\")", escape_string(&svg.replace(MARK, "")));
        return Ok(Found { source, size: None });
    };
    let encoded = encode_base64(&data);
    let image = RasterImage::plain(data, format).map_err(|_| UNREADABLE)?;
    let mime = match format {
        ExchangeFormat::Jpg => "jpeg",
        _ => checked.extension,
    };
    // Typst does not decode Base64, and a list of numbers would be far longer. An
    // SVG file can hold the image as it is. Its unit is 1/96 inch, and Typst shows
    // an image at 72 pixels per inch by default.
    let scale = 96.0 / image.dpi().unwrap_or(72.0);
    let width = f64::from(image.width()) * scale;
    let height = f64::from(image.height()) * scale;
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'>\
         <image width='{width}' height='{height}' \
         href='data:image/{mime};base64,{encoded}'/></svg>"
    );
    Ok(Found {
        source: format!("bytes(\"{svg}\")"),
        size: checked.size,
    })
}

/// Checks an image that is not a file of the disk. Its format comes from its
/// content, whatever its name or its server says.
pub(super) fn check_content(data: &Bytes) -> Result<remote::Checked, &'static str> {
    /// Largest image, in pixels: a small file can hold a huge one.
    const MAX_PIXELS: usize = 100_000_000;

    match ImageFormat::detect(data) {
        Some(ImageFormat::Raster(RasterFormat::Exchange(format))) => {
            let size = imagesize::blob_size(data).map_err(|_| UNREADABLE)?;
            if size.width.saturating_mul(size.height) > MAX_PIXELS {
                return Err(TOO_LARGE);
            }
            check::photo(data).map_err(check::Problem::message)?;
            let image = RasterImage::plain(data.clone(), format).map_err(|_| UNREADABLE)?;
            if format == ExchangeFormat::Jpg && image.width().max(image.height()) > MAX_JPEG {
                return Err(UNREADABLE);
            }
            Ok(remote::Checked {
                extension: match format {
                    ExchangeFormat::Png => "png",
                    ExchangeFormat::Jpg => "jpg",
                    ExchangeFormat::Gif => "gif",
                    ExchangeFormat::Webp => "webp",
                },
                size: Some((image.width() as usize, image.height() as usize)),
            })
        }
        Some(ImageFormat::Vector(VectorFormat::Svg)) => {
            check::vector(VectorFormat::Svg, data).map_err(check::Problem::message)?;
            let svg = std::str::from_utf8(data).map_err(|_| UNREADABLE)?;
            // It has no folder: it cannot show any file.
            let links = check::addresses(data, check::LINKS);
            if links.iter().any(|address| check::is_file(address)) {
                return Err(UNREADABLE);
            }
            // Nor can it use the access of a document.
            let source = || format!("bytes(\"{}\")", escape_string(&svg.replace(MARK, "")));
            check_svg(data, source, None, &Access::default())?;
            Ok(remote::Checked {
                extension: "svg",
                size: None,
            })
        }
        _ => Err(UNSUPPORTED),
    }
}

pub(super) const BASE64: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) fn encode_base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                BASE64[(bits >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

/// What an image that can be read is, for the one who names it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Name {
    Right,
    /// The extension is the one of another format of photo.
    Wrong,
}

/// Checks that Typst can read an image: it would refuse the whole document. Gives its
/// path for Typst, which is `source` unless the extension is wrong. A document is
/// converted twice, and can repeat an image: each file is checked once.
pub(crate) fn check_image(
    source: &str,
    path: &Path,
    access: &Access,
) -> Result<String, &'static str> {
    let name = known_image(source, path, access)?;
    Ok(match name {
        Name::Right => source.to_string(),
        Name::Wrong => disk::photo_path(path),
    })
}

fn extension(source: &str) -> &str {
    source.rsplit_once('.').map_or("", |(_, ext)| ext)
}

fn known_image(source: &str, path: &Path, access: &Access) -> Result<Name, &'static str> {
    type File = (PathBuf, String, u64, Option<SystemTime>, Access);
    type Results = BTreeMap<File, Result<Name, &'static str>>;
    /// Results, and when they were found: a file that an SVG shows can change
    /// between two conversions.
    static CHECKED: Mutex<(usize, Results)> = Mutex::new((0, BTreeMap::new()));

    let info = path.metadata().ok();
    let file = (
        path.to_path_buf(),
        // A link can have another one than its file.
        extension(source).to_string(),
        info.as_ref().map_or(0, |i| i.len()),
        info.and_then(|i| i.modified().ok()),
        // An SVG can use files that another document cannot read.
        access.clone(),
    );
    let checked = || {
        let mut checked = CHECKED.lock().unwrap_or_else(|e| e.into_inner());
        let now = compile::generation();
        if checked.0 != now {
            *checked = (now, BTreeMap::new());
        }
        checked
    };
    if let Some(result) = checked().1.get(&file) {
        return *result;
    }
    let result = load_image(source, path, access);
    checked().1.insert(file, result);
    result
}

/// Loads an image as Typst does. Typst remembers it: the compilation does not
/// decode it again.
fn load_image(source: &str, path: &Path, access: &Access) -> Result<Name, &'static str> {
    let data = Bytes::new(disk::read(path).map_err(|_| UNREADABLE)?);
    let found = ImageFormat::detect(&data);
    // As in Typst, the extension comes first.
    let named = match extension(source) {
        "png" => ExchangeFormat::Png.into(),
        "jpg" | "jpeg" => ExchangeFormat::Jpg.into(),
        "gif" => ExchangeFormat::Gif.into(),
        "webp" => ExchangeFormat::Webp.into(),
        "svg" | "svgz" => VectorFormat::Svg.into(),
        "pdf" => VectorFormat::Pdf.into(),
        _ => found.ok_or(UNSUPPORTED)?,
    };
    // Programs and websites often save a photo under the name of another format. An SVG
    // or a PDF does more than a photo: it is never one under the name of a photo.
    let (format, name) = match (named, found) {
        (ImageFormat::Raster(_), Some(found @ ImageFormat::Raster(_))) if named != found => {
            (found, Name::Wrong)
        }
        _ => (named, Name::Right),
    };
    let result = load_as(format, &data, source, path, access);
    match (result, found) {
        (Err(UNREADABLE), Some(found)) if found != format => Err(wrong_name(found)),
        (result, _) => result.map(|()| name),
    }
}

/// What is wrong with an image that is not what its name says.
fn wrong_name(found: ImageFormat) -> &'static str {
    match found {
        ImageFormat::Vector(VectorFormat::Svg) => {
            "this file is an SVG image, rename it to end with .svg"
        }
        ImageFormat::Vector(VectorFormat::Pdf) => "this file is a PDF, rename it to end with .pdf",
        ImageFormat::Raster(RasterFormat::Exchange(ExchangeFormat::Png)) => {
            "this file is a PNG image, rename it to end with .png"
        }
        ImageFormat::Raster(RasterFormat::Exchange(ExchangeFormat::Jpg)) => {
            "this file is a JPEG image, rename it to end with .jpg"
        }
        ImageFormat::Raster(RasterFormat::Exchange(ExchangeFormat::Gif)) => {
            "this file is a GIF image, rename it to end with .gif"
        }
        ImageFormat::Raster(RasterFormat::Exchange(ExchangeFormat::Webp)) => {
            "this file is a WebP image, rename it to end with .webp"
        }
        ImageFormat::Raster(_) => UNREADABLE,
    }
}

fn load_as(
    format: ImageFormat,
    data: &Bytes,
    source: &str,
    path: &Path,
    access: &Access,
) -> Result<(), &'static str> {
    let typst_source = || format!("\"{}\"", escape_string(source));
    if matches!(format, ImageFormat::Raster(_)) {
        check::photo(data).map_err(check::Problem::message)?;
    }
    let readable = match format {
        ImageFormat::Raster(RasterFormat::Exchange(format)) => {
            RasterImage::plain(data.clone(), format).is_ok_and(|image| {
                format != ExchangeFormat::Jpg || image.width().max(image.height()) <= MAX_JPEG
            })
        }
        ImageFormat::Raster(_) => false,
        // A PDF can only be read by a compilation.
        ImageFormat::Vector(VectorFormat::Pdf) => {
            check::vector(VectorFormat::Pdf, data).map_err(check::Problem::message)?;
            let image = format!("#image({})", typst_source());
            compile::compile_doc(&image, access, &Template::default()).is_ok()
        }
        ImageFormat::Vector(VectorFormat::Svg) => {
            return check_svg(data, typst_source, path.parent(), access);
        }
    };
    readable.then_some(()).ok_or(UNREADABLE)
}

/// Checks an SVG, whose Typst expression is `source`. One that is a file can show
/// others of its `folder`.
fn check_svg(
    data: &Bytes,
    source: impl Fn() -> String,
    folder: Option<&Path>,
    access: &Access,
) -> Result<(), &'static str> {
    // Also those of the images that it holds.
    check::vector(VectorFormat::Svg, data).map_err(check::Problem::message)?;
    SvgImage::new(data.clone()).map_err(|_| UNREADABLE)?;
    let content = check::inflate(data).map_err(check::Problem::message)?;
    let images = check::addresses(&content, check::IMAGES);
    for address in images.iter().filter(|address| check::is_file(address)) {
        // Typst tells what is wrong with a file that cannot be read.
        let file = address.strip_prefix("file://").unwrap_or(address);
        let file = folder.and_then(|folder| access.resolve(&folder.join(file)).ok());
        let shown = file.and_then(|file| disk::read(&file).ok());
        if shown.is_some_and(|shown| check::is_huge(&shown)) {
            return Err(TOO_LARGE);
        }
    }
    // The files that it links to are only read by a compilation, and the images
    // that it shows are only decoded when the PDF is written.
    if !images.is_empty() && !compile::can_export(&format!("#image({})", source()), access) {
        return Err(UNREADABLE);
    }
    Ok(())
}

/// Files that Typst reads to show an image that was checked: its own, and those that
/// an SVG shows.
pub(crate) fn image_files(path: &Path, access: &Access) -> Vec<PathBuf> {
    let mut files = vec![path.to_path_buf()];
    let ext = path.extension().map(|ext| ext.to_ascii_lowercase());
    let ext = ext.as_deref().and_then(|ext| ext.to_str()).unwrap_or("");
    if matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "pdf") {
        return files;
    }
    let Ok(data) = disk::read(path) else {
        return files;
    };
    let text = check::inflate(&data).unwrap_or_default();
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let text = std::str::from_utf8(&text).unwrap_or_default();
    let Ok(document) = roxmltree::Document::parse_with_options(text, options) else {
        return files;
    };
    let folder = path.parent().unwrap_or(Path::new(""));
    let nodes = document
        .descendants()
        .filter(|node| matches!(node.tag_name().name(), "image" | "feImage"));
    for address in nodes.flat_map(|node| node.attributes()) {
        let shown = address.value().trim_start();
        if address.name() == "href" && strip_scheme(shown, "data:").is_none() {
            let shown = shown.strip_prefix("file://").unwrap_or(shown);
            let shown = access.resolve(&folder.join(shown)).ok();
            files.extend(shown.filter(|file| file.is_file()));
        }
    }
    files
}

/// An image that exists or not, but that the document has no right to read.
pub(super) const OUTSIDE: &str = "image outside the document folder";
