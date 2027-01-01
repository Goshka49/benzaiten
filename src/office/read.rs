//! What the Word and LibreOffice readers do in the same way.

use super::images::CHARTS;
use super::model::{
    height, Align, Block, Image, Par, ParStyle, Placed, Point, Role, Run, Segment, Shape, Stroke,
    Table, TableStyle,
};
use super::xml::clean;

/// Paragraph being read. A page break splits it.
#[derive(Default)]
pub struct Inline {
    pub blocks: Vec<Block>,
    pub par: Par,
    /// Height of the shapes placed like characters.
    pub shapes: f64,
}

impl Inline {
    pub fn page_break(&mut self, kind: Block) {
        if !self.par.runs.is_empty() {
            let runs = std::mem::take(&mut self.par.runs);
            self.blocks.push(Block::Par(Par {
                runs,
                ..self.par.clone()
            }));
        }
        self.blocks.push(kind);
    }

    /// The paragraph, once read. Shapes alone take the place of its line.
    pub fn end(mut self) -> Vec<Block> {
        let is_shape = |run: &Run| matches!(run, Run::Placed(_) | Run::Note(_));
        if self.shapes > 0.0 && self.par.runs.iter().all(is_shape) {
            let line = height(&[Block::Par(Par {
                mark: self.par.mark.clone(),
                ..Default::default()
            })]);
            let above = self.par.style.above.get_or_insert(0.0);
            *above -= line.min(self.shapes);
            self.par.style.line = None;
        }
        self.blocks.push(Block::Par(self.par));
        self.blocks
    }

    /// Tells the user about something of the model that is not here as it was.
    pub fn note(&mut self, note: String) {
        self.par.runs.push(Run::Note(note));
    }

    /// Moves to the paragraph the notes that hold the place of a shape.
    pub fn keep_notes(&mut self, shapes: &mut Vec<Placed>) {
        shapes.retain_mut(|shape| {
            if !has_only_notes(shape) {
                return true;
            }
            for block in shape.text.drain(..) {
                if let Block::Par(par) = block {
                    self.par.runs.extend(par.runs);
                }
            }
            false
        });
    }

    /// Adds the shapes of a drawing placed like a character of the text. `free` is
    /// the width in which it is aligned.
    pub fn push_shapes(
        &mut self,
        shapes: Vec<Placed>,
        (width, height): (f64, f64),
        free: Option<f64>,
    ) {
        if shapes.is_empty() {
            return;
        }
        if let [Placed {
            shape: Shape::Image(image),
            fill: None,
            text,
            ..
        }] = &shapes[..]
        {
            if text.is_empty() {
                self.par.runs.push(Run::Image(image.clone()));
                return;
            }
        }
        // The text goes below the shapes, which take the place of a line.
        let style = &mut self.par.style;
        let start = style.left.unwrap_or(0.0);
        let free = free.map_or(0.0, |free| (free - start - width).max(0.0));
        let start = start
            + match style.align {
                Some(Align::Center) => free / 2.0,
                Some(Align::Right) => free,
                _ => 0.0,
            };
        let above = style.above.unwrap_or(0.0);
        style.above = Some(above + height);
        self.shapes += height;
        for mut shape in shapes {
            shape.x += start;
            shape.y += above;
            self.par.runs.push(Run::Placed(shape));
        }
    }
}

/// Characters kept from the text of a control.
pub const MAX_VALUE: usize = 1000;

/// Note about page numbers such as `i, ii, iii`.
pub const NUMBER_FORMAT: &str = "the page numbers of the model have another format: they are \
     written 1, 2, 3";

/// Note about a field that shows the last text of a style, such as the current chapter.
pub fn unknown_text(style: &str) -> String {
    let style = clean(style);
    format!("a field shows the text of the style \"{style}\" in each page: it is left out")
}

/// Place of something that cannot be drawn, with a note for the user.
pub fn left_out(note: &str, (x, y, width, height): (f64, f64, f64, f64)) -> Placed {
    let mut placed = Placed::new(Shape::Rect, x, y, width, height);
    placed.text = vec![Block::Par(Par {
        runs: vec![Run::Note(note.to_string())],
        ..Default::default()
    })];
    placed
}

/// Whether a shape only holds the place of something that is left out.
pub fn has_only_notes(placed: &Placed) -> bool {
    let is_note = |b: &Block| match b {
        Block::Par(par) => {
            !par.runs.is_empty() && par.runs.iter().all(|r| matches!(r, Run::Note(_)))
        }
        _ => false,
    };
    placed.fill.is_none()
        && placed.stroke.is_none()
        && !placed.text.is_empty()
        && placed.text.iter().all(is_note)
}

/// A style, then those that it is based on, nearest first.
pub fn chain<'s, S>(first: Option<&'s S>, parent: impl Fn(&'s S) -> Option<&'s S>) -> Vec<&'s S> {
    let mut chain = Vec::new();
    let mut next = first;
    while let Some(style) = next {
        chain.push(style);
        // A loop in a damaged file must not hang.
        if chain.len() > 20 {
            break;
        }
        next = parent(style);
    }
    chain
}

/// Work to resolve a style of a chain, for each paragraph that uses it: next to
/// nothing in a real document. `names` are those that the style holds.
pub fn style_work<'s>(par: &ParStyle, names: impl IntoIterator<Item = &'s String>) -> usize {
    let names: usize = names.into_iter().map(String::len).sum();
    1 + names / 64 + par.tabs.len() + par.cleared_tabs.as_ref().map_or(0, Vec::len)
}

/// Line that is drawn, even when it is very thin or its color is automatic.
pub fn line(width: f64, color: Option<String>) -> Stroke {
    Some((
        width.max(0.25),
        color.unwrap_or_else(|| "#000000".to_string()),
    ))
}

pub fn align(value: &str) -> Option<Align> {
    Some(match value {
        "left" | "start" => Align::Left,
        "center" => Align::Center,
        "right" | "end" => Align::Right,
        "both" | "distribute" | "justify" => Align::Justify,
        _ => return None,
    })
}

pub fn valign(value: Option<&str>) -> &'static str {
    match value {
        Some("center" | "ctr" | "middle") => "horizon",
        Some("bottom" | "b") => "bottom",
        _ => "top",
    }
}

/// Whole image, as it is in the file.
pub fn whole_image(file: String, width: f64, height: f64) -> Shape {
    Shape::Image(Image {
        file,
        width,
        height,
        crop: [0.0; 4],
        flip: (false, false),
        fade: 0.0,
        alt: None,
    })
}

/// Longest description of an image, in characters.
const MAX_ALT: usize = 1000;

/// Description of an image, on one line.
pub fn description(text: Option<&str>) -> Option<String> {
    let text: String = clean(text?).trim().chars().take(MAX_ALT).collect();
    (!text.is_empty()).then_some(text)
}

/// Gives the description of a drawing to its first image, unless one of them
/// has its own. The title of a chart only stands for a description.
pub fn describe(shapes: &mut [Placed], alt: Option<String>) {
    let images = shapes.iter_mut().filter_map(|s| match &mut s.shape {
        Shape::Image(image) => Some(image),
        _ => None,
    });
    let images: Vec<&mut Image> = images.collect();
    let has_own = |image: &&mut Image| image.alt.is_some() && !image.file.starts_with(CHARTS);
    if alt.is_some() && !images.iter().any(has_own) {
        if let Some(first) = images.into_iter().next() {
            first.alt = alt;
        }
    }
}

/// Whether a shape shows something.
pub fn is_drawn(placed: &Placed) -> bool {
    placed.fill.is_some()
        || placed.stroke.is_some()
        || !placed.text.is_empty()
        || matches!(placed.shape, Shape::Image(_))
}

/// Shape known by its name. `side` is the smallest one of its box. LibreOffice
/// has names of its own for some of them.
pub fn known_shape(name: &str, side: f64) -> Option<Shape> {
    let polygon = |points: &[Point]| {
        let mut path = vec![Segment::Move(points[0])];
        path.extend(points[1..].iter().map(|p| Segment::Line(*p)));
        path.push(Segment::Close);
        Shape::Path(path)
    };
    Some(match name {
        "rect" | "rectangle" => Shape::Rect,
        "ellipse" => Shape::Ellipse,
        "roundRect" | "round-rectangle" => Shape::Round(side / 6.0),
        "line" | "straightConnector1" => {
            Shape::Path(vec![Segment::Move((0.0, 0.0)), Segment::Line((1.0, 1.0))])
        }
        "triangle" | "isosceles-triangle" => polygon(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "rtTriangle" | "right-triangle" => polygon(&[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        "diamond" => polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
        "homePlate" | "pentagon-right" => {
            polygon(&[(0.0, 0.0), (0.85, 0.0), (1.0, 0.5), (0.85, 1.0), (0.0, 1.0)])
        }
        "parallelogram" => polygon(&[(0.25, 0.0), (1.0, 0.0), (0.75, 1.0), (0.0, 1.0)]),
        _ => return None,
    })
}

/// Look of a table as its first cell shows it. `None` for a table without a
/// second row, or that lays out the cover: it is only there to place its content.
pub fn table_look(table: &Table) -> Option<TableStyle> {
    let first = table.rows.first().filter(|_| table.rows.len() > 1)?;
    if is_layout(table) {
        return None;
    }
    let first = first.first()?;
    let color = first.blocks.iter().find_map(|b| match b {
        Block::Par(par) => par.runs.iter().find_map(|r| match r {
            Run::Text(_, s) => s.color.clone(),
            _ => None,
        }),
        _ => None,
    });
    Some(TableStyle {
        header_fill: first.fill.clone(),
        header_text: color.filter(|_| first.fill.is_some()),
        border: first.strokes.iter().flatten().next().cloned(),
    })
}

/// Smallest size of a text that can be the title of a cover without its style.
pub const LARGE: f64 = 16.0;

pub fn has_drawing(block: &Block) -> bool {
    match block {
        Block::Placed(_) => true,
        Block::Par(p) => p
            .runs
            .iter()
            .any(|r| matches!(r, Run::Placed(_) | Run::Image(_))),
        _ => false,
    }
}

/// Whether a table places the content of a cover: it holds the title, or a drawing
/// with a large text. One with headings is a part of the text.
pub fn is_layout(table: &Table) -> bool {
    #[derive(Default)]
    struct Found {
        title: bool,
        drawing: bool,
        large: bool,
        heading: bool,
    }
    fn search(table: &Table, found: &mut Found) {
        for block in table.rows.iter().flatten().flat_map(|cell| &cell.blocks) {
            found.drawing |= has_drawing(block);
            match block {
                Block::Table(table) => search(table, found),
                Block::Par(par) => {
                    found.title |= par.role == Role::Title;
                    found.heading |= matches!(par.role, Role::Heading(_) | Role::Contents);
                    for run in &par.runs {
                        match run {
                            Run::Field(name, _) => found.title |= name == "title",
                            Run::Text(text, style) if !text.trim().is_empty() => {
                                found.large |= style.size.is_some_and(|size| size >= LARGE)
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut found = Found::default();
    search(table, &mut found);
    !found.heading && (found.title || (found.drawing && found.large))
}

/// Whether a table gives the look of those of the template.
pub fn has_look(look: &TableStyle) -> bool {
    look.header_fill.is_some() || look.border.is_some()
}
