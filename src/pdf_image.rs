//! PDF files shown by a document that follows a standard.
//!
//! Typst puts a PDF image as it is in the PDF that it writes, which no standard
//! accepts: nothing tells that the other file follows it too. Here, the pages shown
//! are drawn again as SVG images, once the document is laid out: their place and
//! their size do not change, and the code of a template needs nothing special.

use std::collections::{HashMap, HashSet};
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use hayro_svg::hayro_interpret::font::{FontData, FontQuery, Glyph, StandardFont};
use hayro_svg::hayro_interpret::hayro_cmap::CMapName;
use hayro_svg::hayro_interpret::hayro_syntax::page::Page;
use hayro_svg::hayro_interpret::pattern::Pattern;
use hayro_svg::hayro_interpret::{
    interpret_page, BlendMode, CacheKey, ClipPath, Context, Device, GlyphDrawMode, Image as Drawn,
    InterpreterCache, InterpreterSettings, InterpreterWarning, Paint, PathDrawMode, SoftMask,
    StrokeProps, TransformExt,
};
use hayro_svg::{RenderCache, SvgRenderSettings};
use kurbo::{Affine, BezPath, Rect, Shape};
use typst::diag::SourceDiagnostic;
use typst::foundations::Bytes;
use typst::layout::{Frame, FrameItem};
use typst::model::Document;
use typst::utils::hash128;
use typst::visualize::{Image, ImageKind, PdfImage, SvgImage};
use typst_layout::PagedDocument;

mod size;

pub(crate) use size::decoded as decoded_size;

/// Time to draw one page, and all those of a document.
const ONE: Duration = Duration::from_secs(20);
const ALL: Duration = Duration::from_secs(60);

/// Pixels of all the images and gradients of a page: an A4 page at 600 dots per
/// inch has 35 million.
const MAX_PIXELS: u64 = 100_000_000;

/// Points of the lines of a page.
const MAX_POINTS: usize = 5_000_000;

/// Size of the SVG of a page, in bytes.
const MAX_SVG: usize = 200_000_000;

const TOO_COMPLEX: &str = "this page is too large or too complex";
const TOO_LONG: &str = "this page takes too long to draw";
const BROKEN: &str = "the file is damaged";
const FONT: &str = "a font of this page needs a table of characters that the file does not hold";
const IMAGE: &str = "an image of this page cannot be read";
const PATTERN: &str = "this page has a repeated pattern of a kind that cannot be drawn again";
const MASK: &str = "this page has a transparent part of a kind that cannot be drawn again";

type Problem = &'static str;

/// The same document, whose PDF images are SVG images. `None` if it has none. `name`
/// gives the name of a file from its content, for the messages.
pub fn redraw(
    doc: &PagedDocument,
    name: &dyn Fn(&[u8]) -> Option<String>,
) -> Result<Option<PagedDocument>, Vec<SourceDiagnostic>> {
    let mut artist = Artist {
        name,
        drawn: HashMap::new(),
        left: ALL,
        problems: Vec::new(),
    };
    let mut changed = false;
    let mut pages = doc.pages().to_vec();
    for page in &mut pages {
        if let Some(frame) = artist.frame(&page.frame) {
            page.frame = frame;
            changed = true;
        }
    }
    if !artist.problems.is_empty() {
        return Err(artist.problems);
    }
    let info = doc.info().clone();
    Ok(changed.then(|| PagedDocument::new(pages.into_iter().collect(), info)))
}

struct Artist<'n> {
    name: &'n dyn Fn(&[u8]) -> Option<String>,
    /// By page of a file: a background is on every page of the document.
    drawn: HashMap<u128, Result<SvgImage, Problem>>,
    left: Duration,
    problems: Vec<SourceDiagnostic>,
}

impl Artist<'_> {
    /// The same frame, if something in it has to change.
    fn frame(&mut self, frame: &Frame) -> Option<Frame> {
        let changes: Vec<(usize, FrameItem)> = frame
            .items()
            .enumerate()
            .filter_map(|(i, (_, item))| Some((i, self.item(item)?)))
            .collect();
        if changes.is_empty() {
            return None;
        }
        let mut new = Frame::new(frame.size(), frame.kind());
        if frame.has_baseline() {
            new.set_baseline(frame.baseline());
        }
        let mut changes = changes.into_iter().peekable();
        new.push_multiple(frame.items().enumerate().map(|(i, (at, item))| {
            let changed = changes.next_if(|(place, _)| *place == i);
            (*at, changed.map_or_else(|| item.clone(), |(_, item)| item))
        }));
        Some(new)
    }

    fn item(&mut self, item: &FrameItem) -> Option<FrameItem> {
        match item {
            FrameItem::Group(group) => {
                let mut new = group.clone();
                new.frame = self.frame(&group.frame)?;
                Some(FrameItem::Group(new))
            }
            FrameItem::Image(image, size, span) => {
                let ImageKind::Pdf(pdf) = image.kind() else {
                    return None;
                };
                match self.draw(pdf) {
                    Ok(svg) => {
                        let alt = image.alt().map(Into::into);
                        let new = Image::new(svg, alt, image.scaling());
                        Some(FrameItem::Image(new, *size, *span))
                    }
                    Err(problem) => {
                        let file = (self.name)(pdf.document().pdf().data().as_ref());
                        let file = file.as_deref().unwrap_or("a PDF image");
                        let message = format!("{file} cannot follow a PDF standard: {problem}");
                        let error = SourceDiagnostic::error(*span, message)
                            .with_hint("convert it to SVG or PNG");
                        if !self.problems.contains(&error) {
                            self.problems.push(error);
                        }
                        None
                    }
                }
            }
            _ => None,
        }
    }

    fn draw(&mut self, pdf: &PdfImage) -> Result<SvgImage, Problem> {
        let key = hash128(pdf);
        if let Some(known) = self.drawn.get(&key) {
            return known.clone();
        }
        let start = Instant::now();
        let result = draw_apart(pdf, ONE.min(self.left));
        self.left = self.left.saturating_sub(start.elapsed());
        self.drawn.insert(key, result.clone());
        result
    }
}

/// Draws in a thread: a panic stays there, a deep nesting has enough stack, and a
/// drawing that never ends is abandoned.
fn draw_apart(pdf: &PdfImage, time: Duration) -> Result<SvgImage, Problem> {
    const STACK: usize = 128 * 1024 * 1024;

    if time.is_zero() {
        return Err("the PDF images of the document take too long to draw");
    }
    let (sender, receiver) = mpsc::channel();
    let pdf = pdf.clone();
    let end = Instant::now() + time;
    let thread = std::thread::Builder::new()
        .name("pdf image".to_string())
        .stack_size(STACK)
        .spawn(move || sender.send(draw(pdf.page(), end)))
        .map_err(|_| "no thread to draw it")?;
    match receiver.recv_timeout(time) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(TOO_LONG),
        // The thread has stopped: `Meter::stop` tells why.
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(thread
            .join()
            .err()
            .and_then(|reason| reason.downcast::<Stop>().ok())
            .map_or(BROKEN, |stop| stop.0)),
    }
}

fn draw(page: &Page, end: Instant) -> Result<SvgImage, Problem> {
    let see_through = size::check(page, end)?;
    let missing = Arc::new(AtomicBool::new(false));
    let unread = Arc::new(AtomicBool::new(false));
    let settings = settings(&missing, &unread);
    // The library that writes the SVG has no limit of its own.
    let cache = InterpreterCache::new();
    let (width, height) = page.render_dimensions();
    let area = Rect::new(0.0, 0.0, width.into(), height.into());
    let place = page.initial_transform(true).to_kurbo();
    let mut context = Context::new(place, area, &cache, page.xref(), settings.clone());
    let mut meter = Meter {
        end,
        points: 0,
        pixels: 0,
        see_through,
        seen: HashSet::new(),
    };
    interpret_page(page, &mut context, &mut meter);
    if missing.load(Ordering::Relaxed) {
        return Err(FONT);
    }
    let look = SvgRenderSettings::default();
    let svg = hayro_svg::convert(page, &RenderCache::new(), &settings, &look);
    // The images are only decoded there.
    if unread.load(Ordering::Relaxed) {
        return Err(IMAGE);
    }
    if svg.len() > MAX_SVG {
        return Err(TOO_COMPLEX);
    }
    SvgImage::new(Bytes::from_string(with_thin_lines(&svg))).map_err(|_| TOO_COMPLEX)
}

/// A line without any width is the thinnest one in a PDF, and nothing in an SVG.
/// Office suites draw many borders so.
fn with_thin_lines(svg: &str) -> String {
    const NONE: &str = " stroke-width=\"0\"";
    /// In points, on the page.
    const THIN: f64 = 0.25;

    let mut parts = svg.split(NONE);
    let mut new = parts.next().unwrap_or_default().to_string();
    for part in parts {
        // The size of the line follows the one of its element.
        let element = part.split('>').next().unwrap_or_default();
        let transform = element
            .split_once(" transform=\"")
            .map_or("", |(_, rest)| rest);
        let (name, numbers) = transform.split_once('(').unwrap_or_default();
        let numbers = numbers.split(')').next().unwrap_or_default();
        let numbers: Vec<f64> = numbers.split(' ').filter_map(|n| n.parse().ok()).collect();
        let area = match (name, &numbers[..]) {
            ("scale", [x, y]) => x * y,
            ("matrix", [a, b, c, d, ..]) => a * d - b * c,
            _ => 1.0,
        };
        let scale = area.abs().sqrt();
        let width = if scale > 0.0 { THIN / scale } else { THIN };
        new.push_str(&format!(" stroke-width=\"{width}\"{part}"));
    }
    new
}

/// How a page is read. `missing` tells that a font cannot be, and `unread` that
/// an image cannot be: without them, the page would not be the same.
fn settings(missing: &Arc<AtomicBool>, unread: &Arc<AtomicBool>) -> InterpreterSettings {
    let (missing, unread) = (missing.clone(), unread.clone());
    InterpreterSettings {
        font_resolver: Arc::new(|query| {
            Some(match query {
                FontQuery::Standard(font) => standard_font(*font),
                FontQuery::Fallback(font) => standard_font(font.pick_standard_font()),
            })
        }),
        cmap_resolver: Arc::new(move |name| {
            let harmless = matches!(
                name,
                // These only serve to copy the text.
                CMapName::AdobeCns1Ucs2
                    | CMapName::AdobeGb1Ucs2
                    | CMapName::AdobeJapan1Ucs2
                    | CMapName::AdobeKorea1Ucs2
                    | CMapName::IdentityH
                    | CMapName::IdentityV
                    | CMapName::Custom(_)
            );
            if !harmless {
                missing.store(true, Ordering::Relaxed);
            }
            None
        }),
        warning_sink: Arc::new(move |warning| {
            if matches!(warning, InterpreterWarning::ImageDecodeFailure) {
                unread.store(true, Ordering::Relaxed);
            }
        }),
        // Typst does not show them either.
        render_annotations: false,
    }
}

/// Fonts that a PDF file can use without holding them.
fn standard_font(font: StandardFont) -> (FontData, u32) {
    use typst_assets::pdf;
    let data = match font {
        StandardFont::Helvetica => pdf::SANS,
        StandardFont::HelveticaBold => pdf::SANS_BOLD,
        StandardFont::HelveticaOblique => pdf::SANS_ITALIC,
        StandardFont::HelveticaBoldOblique => pdf::SANS_BOLD_ITALIC,
        StandardFont::Courier => pdf::FIXED,
        StandardFont::CourierBold => pdf::FIXED_BOLD,
        StandardFont::CourierOblique => pdf::FIXED_ITALIC,
        StandardFont::CourierBoldOblique => pdf::FIXED_BOLD_ITALIC,
        StandardFont::TimesRoman => pdf::SERIF,
        StandardFont::TimesBold => pdf::SERIF_BOLD,
        StandardFont::TimesItalic => pdf::SERIF_ITALIC,
        StandardFont::TimesBoldItalic => pdf::SERIF_BOLD_ITALIC,
        StandardFont::ZapfDingBats => pdf::DING_BATS,
        StandardFont::Symbol => pdf::SYMBOL,
    };
    (Arc::new(data), 0)
}

/// Why the drawing was stopped.
struct Stop(Problem);

/// Goes through a page without drawing it, to stop at what is too large and at
/// what the SVG would not show as it is.
struct Meter {
    end: Instant,
    points: usize,
    pixels: u64,
    /// See `size::check`.
    see_through: bool,
    /// Masks and patterns already seen.
    seen: HashSet<u128>,
}

impl Meter {
    /// Leaves the library that reads the page, which has no other way out. No
    /// message is printed.
    fn stop(&self, problem: Problem) -> ! {
        resume_unwind(Box::new(Stop(problem)))
    }

    fn add_points(&mut self, path: &BezPath) {
        self.points += path.elements().len() + 1;
        if self.points > MAX_POINTS {
            self.stop(TOO_COMPLEX);
        }
        if Instant::now() > self.end {
            self.stop(TOO_LONG);
        }
    }

    fn add_pixels(&mut self, width: f64, height: f64) {
        // Also false if a size is not a number.
        let fits = width * height <= MAX_PIXELS as f64;
        self.pixels += if fits { (width * height) as u64 } else { 0 };
        if !fits || self.pixels > MAX_PIXELS {
            self.stop(TOO_COMPLEX);
        }
    }

    fn mask(&mut self, mask: Option<&SoftMask>) {
        let Some(mask) = mask else { return };
        if mask.transfer_function().is_some() {
            self.stop(MASK);
        }
        if self.seen.insert(mask.cache_key()) {
            mask.interpret(self);
        }
    }

    /// Color, gradient or pattern of a path.
    fn paint(
        &mut self,
        paint: &Paint,
        path: &BezPath,
        transform: Affine,
        stroke: Option<&StrokeProps>,
    ) {
        let Paint::Pattern(pattern) = paint else {
            return;
        };
        let line = stroke.map_or(0.0, |stroke| f64::from(stroke.line_width));
        let area = path.bounding_box().inflate(line, line);
        match &**pattern {
            // A gradient is an image with one pixel for each point.
            Pattern::Shading(_) => {
                let area = transform.transform_rect_bbox(area);
                self.add_pixels(area.width() + 1.0, area.height() + 1.0);
            }
            Pattern::Tiling(tile) => {
                let (width, height) = (tile.bbox.width(), tile.bbox.height());
                let steps = [
                    (f64::from(tile.x_step).abs(), width),
                    (f64::from(tile.y_step).abs(), height),
                ];
                // An SVG repeats a pattern without any space or overlap.
                let same = steps
                    .iter()
                    .all(|(step, size)| (step - size).abs() < size / 100.0);
                let once = steps.iter().all(|(step, size)| step >= size) && {
                    let area = (tile.matrix.inverse() * transform).transform_rect_bbox(area);
                    tile.bbox
                        .inflate(width / 100.0, height / 100.0)
                        .contains_rect(area)
                };
                // Nor does it make a pattern transparent, and which ones are is not told.
                if self.see_through || (!same && !once) {
                    self.stop(PATTERN);
                }
                let place = transform.as_coeffs().map(f64::to_bits);
                if self.seen.insert(hash128(&(tile.cache_key(), place))) {
                    tile.interpret(self, Affine::IDENTITY, false);
                }
            }
        }
    }
}

impl<'a> Device<'a> for Meter {
    fn set_soft_mask(&mut self, mask: Option<SoftMask<'a>>) {
        self.mask(mask.as_ref());
    }

    fn set_blend_mode(&mut self, _: BlendMode) {}

    fn draw_path(
        &mut self,
        path: &BezPath,
        transform: Affine,
        paint: &Paint<'a>,
        mode: &PathDrawMode,
    ) {
        self.add_points(path);
        let stroke = match mode {
            PathDrawMode::Fill(_) => None,
            PathDrawMode::Stroke(stroke) => Some(stroke),
        };
        self.paint(paint, path, transform, stroke);
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        self.add_points(&clip.path);
    }

    fn push_transparency_group(&mut self, _: f32, mask: Option<SoftMask<'a>>, _: BlendMode) {
        self.mask(mask.as_ref());
    }

    fn draw_glyph(
        &mut self,
        glyph: &Glyph<'a>,
        transform: Affine,
        place: Affine,
        paint: &Paint<'a>,
        mode: &GlyphDrawMode,
    ) {
        let stroke = match mode {
            GlyphDrawMode::Invisible => return,
            GlyphDrawMode::Fill => None,
            GlyphDrawMode::Stroke(stroke) => Some(stroke),
        };
        match glyph {
            Glyph::Outline(glyph) => {
                let outline = glyph.outline();
                self.add_points(&outline);
                self.paint(paint, &outline, transform, stroke);
            }
            Glyph::Type3(glyph) => {
                self.add_points(&BezPath::new());
                glyph.interpret(self, transform, place, paint);
            }
        }
    }

    fn draw_image(&mut self, image: Drawn<'a, '_>, _: Affine) {
        self.add_points(&BezPath::new());
        self.add_pixels(image.width().into(), image.height().into());
        // An image can be written in the middle of the page.
        if let Drawn::Raster(image) = &image {
            if let Err(problem) = size::decoded(image.stream()) {
                self.stop(problem);
            }
        }
    }

    fn pop_clip_path(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_without_width_is_thin() {
        let line = |width: &str, transform: &str| {
            format!("<path d=\"M0,0\" stroke-width=\"{width}\" fill=\"none\"{transform}/>")
        };
        let after = " transform=\"scale(9 9)\"";
        for (transform, width) in [
            ("", "0.25"),
            (" transform=\"translate(5 5)\"", "0.25"),
            (" transform=\"scale(0.5 -0.5)\"", "0.5"),
            (" transform=\"matrix(0 2 -2 0 7 7)\"", "0.125"),
        ] {
            let next = format!("<g{after}/>{}", line("2", ""));
            assert_eq!(
                with_thin_lines(&(line("0", transform) + &next)),
                line(width, transform) + &next
            );
        }
    }
}
