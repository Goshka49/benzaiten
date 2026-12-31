//! Memory and time that the filters of an SVG image take. The rest of the drawing
//! stays made of lines in the PDF; an element with a filter becomes an image.

use usvg::filter::{CompositeOperator, Filter, Kind};
use usvg::tiny_skia_path::Transform;
use usvg::{
    BlendMode, ClipPath, Fill, Group, ImageKind, Mask, Node, NonZeroRect, Opacity, Paint, Path,
    Pattern, Stroke, Text, Tree,
};

use super::Problem;

/// Pixels in memory at the same time, 4 bytes each.
const MAX_LIVE: f64 = 350e6;

/// Pixels that are computed. One takes about a nanosecond, for a drawing as large as
/// the page: most are much smaller.
const MAX_WORK: f64 = 40e9;

/// Largest side of the drawing on the page, in points: a little more than A4.
const SHOWN: f32 = 1000.0;

/// As in the library: pixels per point, and largest side of an image.
const DETAIL: f32 = 4.0;
const MAX_SIDE: f32 = 5000.0;

/// Largest distance in pixels, half of what fits in the numbers of the library.
const FARTHEST: f32 = 1_073_741_824.0;

/// How much larger than the image the content of a filter can be, on each side.
const MARGIN: f64 = 5.0;

pub(super) fn check(tree: &Tree) -> Result<(), Problem> {
    let size = tree.size();
    let scale = SHOWN / size.width().max(size.height());
    let mut work = Work {
        done: 0.0,
        inside: false,
        farthest: 0.0,
    };
    work.search(tree.root(), Transform::from_scale(scale, scale))
}

struct Work {
    /// What was computed so far.
    done: f64,
    /// Whether the group is drawn in the image of another one.
    inside: bool,
    /// Largest distance in the image, at the scale of the check.
    farthest: f32,
}

impl Work {
    fn add(&mut self, pixels: f64) -> Result<(), Problem> {
        self.done += pixels;
        // Also when it is not a number.
        if self.done <= MAX_WORK {
            Ok(())
        } else {
            Err(Problem::TooLarge)
        }
    }

    /// Searches the filters in what is not one.
    fn search(&mut self, group: &Group, around: Transform) -> Result<(), Problem> {
        let own = around.pre_concat(group.transform());
        if !group.filters().is_empty() {
            let Some(area) = group.layer_bounding_box().transform(group.transform()) else {
                return Ok(());
            };
            let (x, y) = around.get_scale();
            let most = MAX_SIDE / area.width().max(area.height());
            let scale = (x.max(y) * DETAIL).min(most);
            let canvas = f64::from(area.width() * scale) * f64::from(area.height() * scale);
            let place = Transform::from_scale(scale, scale).pre_translate(-area.x(), -area.y());
            self.inside = false;
            // The document can show it larger.
            self.farthest = FARTHEST * (scale / most);
            // The image, a copy of it, and the one that is written.
            self.add(10.0 * canvas)?;
            let live = self.draw(group, place, canvas)? + 3.0 * canvas;
            return fits(live);
        }
        let own = if group.isolate()
            || group.mask().is_some()
            || group.opacity() != Opacity::ONE
            || group.blend_mode() != BlendMode::Normal
        {
            apart(own)
        } else {
            own
        };
        let mut mask = group.mask();
        while let Some(one) = mask {
            self.search(one.root(), own)?;
            mask = one.mask();
        }
        for node in group.children() {
            match node {
                Node::Group(group) => self.search(group, own)?,
                Node::Image(image) => {
                    if let ImageKind::SVG(tree) = image.kind() {
                        self.search(tree.root(), own)?;
                    }
                }
                Node::Path(path) => {
                    for pattern in patterns(path) {
                        self.search(pattern.root(), apart(own.pre_concat(pattern.transform())))?;
                    }
                }
                Node::Text(text) => {
                    self.search(text.flattened(), own)?;
                    self.search_colors(text, own)?;
                }
            }
        }
        Ok(())
    }

    /// Searches the patterns of the colors of a text: they are drawn for each letter.
    fn search_colors(&mut self, text: &Text, place: Transform) -> Result<(), Problem> {
        for span in text.layouted() {
            let before = self.done;
            for pattern in used(span.fill.as_ref(), span.stroke.as_ref()) {
                self.search(pattern.root(), apart(place.pre_concat(pattern.transform())))?;
            }
            self.add((self.done - before) * span.positioned_glyphs.len() as f64)?;
        }
        Ok(())
    }

    /// Draws a group as an image of `canvas` pixels, and returns how many are in
    /// memory at the same time.
    fn draw(&mut self, group: &Group, around: Transform, canvas: f64) -> Result<f64, Problem> {
        let place = around.pre_concat(group.transform());
        let mut live = 0f64;
        if !group.should_isolate() {
            for node in group.children() {
                live = live.max(self.draw_node(node, place, canvas)?);
            }
            return Ok(live);
        }
        if !same_sizes(group, self.inside) {
            return Err(Problem::Circle);
        }
        self.inside = true;
        let area = pixels(group.layer_bounding_box(), place).min(canvas * MARGIN * MARGIN);
        self.add(4.0 * area)?;
        for node in group.children() {
            live = live.max(self.draw_node(node, place, area)?);
        }
        for filter in group.filters() {
            live = live.max(self.filter(filter, place, area)?);
        }
        if let Some(clip) = group.clip_path() {
            live = live.max(self.clip(clip, area)?);
        }
        if let Some(mask) = group.mask() {
            live = live.max(self.mask(mask, place, area)?);
        }
        fits(live + area)?;
        Ok(live + area)
    }

    fn draw_node(&mut self, node: &Node, place: Transform, canvas: f64) -> Result<f64, Problem> {
        match node {
            Node::Group(group) => self.draw(group, place, canvas),
            Node::Text(text) => self.draw(text.flattened(), place, canvas),
            Node::Image(image) => {
                self.add(canvas)?;
                match image.kind() {
                    ImageKind::SVG(tree) => self.draw(tree.root(), place, canvas),
                    _ => Ok(canvas),
                }
            }
            Node::Path(path) => {
                let lines = path.data().len() as f64;
                let area = path.stroke_bounding_box().to_non_zero_rect();
                let area = area.map_or(0.0, |area| pixels(area, place));
                self.add(area.min(canvas) + 100.0 * lines + dashes(path))?;
                let mut live = 0f64;
                for pattern in patterns(path) {
                    // It has the size of the pattern, even out of the canvas.
                    let (x, y) = place.pre_concat(pattern.transform()).get_scale();
                    let place = Transform::from_scale(x, y);
                    let area = pixels(pattern.rect(), place);
                    self.add(4.0 * area)?;
                    fits(area)?;
                    live = live.max(self.draw(pattern.root(), place, area)? + area);
                }
                Ok(live)
            }
        }
    }

    fn mask(&mut self, mask: &Mask, place: Transform, area: f64) -> Result<f64, Problem> {
        self.add(6.0 * area)?;
        let mut live = self.draw(mask.root(), place, area)?;
        if let Some(mask) = mask.mask() {
            live = live.max(self.mask(mask, place, area)?);
        }
        Ok(live + 2.0 * area)
    }

    /// Each part that has its own clip is an image as large as the group.
    fn clip(&mut self, clip: &ClipPath, area: f64) -> Result<f64, Problem> {
        self.add(6.0 * area)?;
        let mut live = self.clipped(clip.root(), area)?;
        if let Some(clip) = clip.clip_path() {
            live = live.max(self.clip(clip, area)?);
        }
        Ok(live + 2.0 * area)
    }

    fn clipped(&mut self, group: &Group, area: f64) -> Result<f64, Problem> {
        let mut live = 0f64;
        for node in group.children() {
            match node {
                Node::Group(group) => {
                    live = live.max(self.clipped(group, area)?);
                    if let Some(clip) = group.clip_path() {
                        live = live.max(area + self.clip(clip, area)?);
                    }
                }
                Node::Path(path) => self.add(area + 100.0 * path.data().len() as f64)?,
                _ => self.add(area)?,
            }
        }
        Ok(live)
    }

    /// Each step of a filter keeps its result until the end.
    fn filter(&mut self, filter: &Filter, place: Transform, area: f64) -> Result<f64, Problem> {
        let (x, y) = place.get_scale();
        self.reaches(filter.rect(), place)?;
        // Side of what a step looks at around each pixel.
        let around = |radius: f32, scale: f32| f64::from((radius * scale).ceil()) * 2.0 + 1.0;
        let mut kept = 0.0;
        let mut live = 0f64;
        for step in filter.primitives() {
            self.reaches(step.rect(), place)?;
            let mut inside = 0.0;
            let work = match step.kind() {
                Kind::GaussianBlur(blur) => {
                    blurred(blur.std_dev_x().get() * x, blur.std_dev_y().get() * y)
                }
                Kind::DropShadow(shadow) => {
                    self.near(&[shadow.dx() * x, shadow.dy() * y])?;
                    blurred(shadow.std_dev_x().get() * x, shadow.std_dev_y().get() * y)
                }
                Kind::Offset(offset) => {
                    self.near(&[offset.dx() * x, offset.dy() * y])?;
                    40.0
                }
                Kind::Morphology(shape) => {
                    let width = around(shape.radius_x().get(), x);
                    let height = around(shape.radius_y().get(), y);
                    2.0 * (width * height).min(4.0 * area)
                }
                Kind::ConvolveMatrix(shape) => {
                    let matrix = shape.matrix();
                    4.0 * f64::from(matrix.columns()) * f64::from(matrix.rows())
                }
                Kind::Turbulence(noise) => 60.0 * (1.0 + f64::from(noise.num_octaves())),
                Kind::DiffuseLighting(_) | Kind::SpecularLighting(_) => 60.0,
                Kind::Tile(_) => 20.0,
                Kind::Merge(merge) => 20.0 * (1.0 + merge.inputs().len() as f64),
                Kind::Image(image) => {
                    // It starts at the corner of the step.
                    let corner = step.rect().transform(place);
                    let (left, top) = corner.map_or((0.0, 0.0), |area| (area.x(), area.y()));
                    let place = Transform::from_row(x, 0.0, 0.0, y, left, top);
                    inside = self.draw(image.root(), place, area)?;
                    4.0
                }
                _ => 40.0,
            };
            self.add(work * area)?;
            kept += area;
            // Each step needs up to three more.
            live = live.max(kept + inside + 3.0 * area);
        }
        Ok(live)
    }

    /// The library stops the program when a place does not fit in its numbers.
    fn reaches(&self, area: NonZeroRect, place: Transform) -> Result<(), Problem> {
        match area.transform(place) {
            Some(area) => self.near(&[area.left(), area.top(), area.right(), area.bottom()]),
            None => Ok(()),
        }
    }

    fn near(&self, distances: &[f32]) -> Result<(), Problem> {
        if distances.iter().all(|one| one.abs() <= self.farthest) {
            Ok(())
        } else {
            Err(Problem::TooLarge)
        }
    }
}

/// Work of a blur for each pixel. The library computes a small one in another way,
/// which is slower.
fn blurred(x: f32, y: f32) -> f64 {
    if x < 2.0 || y < 2.0 {
        330.0
    } else {
        120.0
    }
}

/// Place of what is drawn apart in the PDF. The library does not know there how much
/// smaller it is shown, and makes the images of the filters as large as without that.
fn apart(place: Transform) -> Transform {
    let (x, y) = place.get_scale();
    let scale = x.max(y).max(1.0);
    Transform::from_scale(scale, scale)
}

/// Some steps need images of the same size, or the library stops the program: the one
/// of the group and the one of the filter. In another image, the group can be cut, and
/// its size is rounded in another way.
fn same_sizes(group: &Group, inside: bool) -> bool {
    let filters = group.filters();
    let strict = |filter: &Filter| {
        filter.primitives().iter().any(|step| match step.kind() {
            Kind::Composite(step) => {
                matches!(step.operator(), CompositeOperator::Arithmetic { .. })
            }
            Kind::DisplacementMap(_) | Kind::DiffuseLighting(_) | Kind::SpecularLighting(_) => true,
            _ => false,
        })
    };
    let differ = || filters.windows(2).any(|two| two[0].rect() != two[1].rect());
    !filters.iter().any(|filter| strict(filter)) || !(inside || differ())
}

fn fits(live: f64) -> Result<(), Problem> {
    if live <= MAX_LIVE {
        Ok(())
    } else {
        Err(Problem::TooLarge)
    }
}

/// Pixels of an area, once it is placed.
fn pixels(area: NonZeroRect, place: Transform) -> f64 {
    let placed = area.transform(place);
    placed.map_or(0.0, |area| {
        (f64::from(area.width()) + 5.0) * (f64::from(area.height()) + 5.0)
    })
}

fn patterns(path: &Path) -> impl Iterator<Item = &Pattern> {
    used(path.fill(), path.stroke())
}

fn used<'a>(
    fill: Option<&'a Fill>,
    stroke: Option<&'a Stroke>,
) -> impl Iterator<Item = &'a Pattern> {
    let fill = fill.map(|fill| fill.paint());
    let stroke = stroke.map(|stroke| stroke.paint());
    fill.into_iter()
        .chain(stroke)
        .filter_map(|paint| match paint {
            Paint::Pattern(pattern) => Some(&**pattern),
            _ => None,
        })
}

/// Work for the dashes of a line. The library stops at a million of them.
fn dashes(path: &Path) -> f64 {
    let Some(dashes) = path.stroke().and_then(|stroke| stroke.dasharray()) else {
        return 0.0;
    };
    let one = f64::from(dashes.iter().sum::<f32>()) / dashes.len().max(1) as f64;
    let points = path.data().points().windows(2);
    let length: f32 = points.map(|pair| pair[0].distance(pair[1])).sum();
    300.0 * (f64::from(length) / one).clamp(0.0, 1e6)
}
