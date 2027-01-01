//! What the readers find in an office document, and `write` turns into a
//! template.

use super::lists::List;
use super::package::{MAX_COLUMNS, MAX_TABS};

/// Lengths are in points.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub width: f64,
    pub height: f64,
    /// Top, right, bottom, left.
    pub margins: [f64; 4],
    /// Distance from the edge of the page to the header and to the footer.
    pub header: f64,
    pub footer: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextStyle {
    pub font: Option<String>,
    pub size: Option<f64>,
    pub color: Option<String>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub caps: Option<bool>,
    /// Small capitals, which are only told to the user.
    pub small_caps: Option<bool>,
    /// Not shown, whatever its text.
    pub hidden: Option<bool>,
}

impl TextStyle {
    /// Applies the properties set in `over`.
    pub(super) fn merge(&mut self, over: &TextStyle) {
        fn set<T: Clone>(to: &mut Option<T>, from: &Option<T>) {
            if from.is_some() {
                *to = from.clone();
            }
        }
        set(&mut self.font, &over.font);
        set(&mut self.size, &over.size);
        set(&mut self.color, &over.color);
        set(&mut self.bold, &over.bold);
        set(&mut self.italic, &over.italic);
        set(&mut self.underline, &over.underline);
        set(&mut self.caps, &over.caps);
        set(&mut self.small_caps, &over.small_caps);
        set(&mut self.hidden, &over.hidden);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Line {
    /// Multiple of the normal line height.
    Times(f64),
    /// Fixed line height.
    Exact(f64),
}

/// Line around a box: width and color.
pub type Stroke = Option<(f64, String)>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParStyle {
    pub align: Option<Align>,
    pub above: Option<f64>,
    pub below: Option<f64>,
    pub line: Option<Line>,
    pub left: Option<f64>,
    pub right: Option<f64>,
    pub fill: Option<String>,
    pub rule_above: Stroke,
    pub rule_below: Stroke,
    /// Space between the text and the line above it, below it.
    pub gap_above: Option<f64>,
    pub gap_below: Option<f64>,
    /// Tab stops: position and alignment.
    pub tabs: Vec<(f64, Align)>,
    /// Inherited tab stops to drop. `None` drops them all when `tabs` is set.
    pub cleared_tabs: Option<Vec<f64>>,
    pub page_break: Option<bool>,
}

impl ParStyle {
    /// Space between two paragraphs with this look.
    pub(super) fn between(&self, adds_spaces: bool) -> f64 {
        let (above, below) = (self.above.unwrap_or(0.0), self.below.unwrap_or(0.0));
        if adds_spaces {
            above + below
        } else {
            above.max(below)
        }
    }

    pub(super) fn merge(&mut self, over: &ParStyle) {
        fn set<T: Clone>(to: &mut Option<T>, from: &Option<T>) {
            if from.is_some() {
                *to = from.clone();
            }
        }
        set(&mut self.align, &over.align);
        set(&mut self.above, &over.above);
        set(&mut self.below, &over.below);
        set(&mut self.line, &over.line);
        set(&mut self.left, &over.left);
        set(&mut self.right, &over.right);
        set(&mut self.fill, &over.fill);
        set(&mut self.rule_above, &over.rule_above);
        set(&mut self.rule_below, &over.rule_below);
        set(&mut self.gap_above, &over.gap_above);
        set(&mut self.gap_below, &over.gap_below);
        set(&mut self.page_break, &over.page_break);
        match &over.cleared_tabs {
            Some(cleared) => {
                self.tabs
                    .retain(|(at, _)| !cleared.iter().any(|c| (c - at).abs() < 1.0));
                self.tabs.extend(over.tabs.iter().copied());
                self.tabs.truncate(MAX_TABS);
            }
            None if !over.tabs.is_empty() => self.tabs = over.tabs.clone(),
            None => {}
        }
    }
}

/// What a paragraph is, from its style.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Role {
    #[default]
    Text,
    Title,
    Subtitle,
    Heading(usize),
    Contents,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    Text(String, TextStyle),
    /// `$name$` field.
    Field(String, TextStyle),
    Image(Image),
    Tab,
    Break,
    /// Element placed relative to the paragraph.
    Placed(Placed),
    /// Told to the user when this place of the model is kept.
    Note(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Par {
    pub role: Role,
    pub style: ParStyle,
    /// Style of the paragraph mark, which gives the height of an empty line.
    pub mark: TextStyle,
    pub runs: Vec<Run>,
    /// Place in a list, whose bullet or number is not written with the text.
    pub item: Option<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Item {
    pub list: String,
    /// Tells apart the lists with the same look, which start again from 1.
    pub start: usize,
    pub level: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    pub blocks: Vec<Block>,
    pub fill: Option<String>,
    /// Top, right, bottom, left.
    pub strokes: [Stroke; 4],
    /// `top`, `horizon` or `bottom`.
    pub valign: &'static str,
    /// Columns, then rows that it takes.
    pub span: usize,
    pub rows: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub widths: Vec<f64>,
    pub rows: Vec<Vec<Cell>>,
    /// Space on the left and right of the cells.
    pub inset: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Par(Par),
    Table(Table),
    /// Element at a fixed place on the page.
    Placed(Placed),
    PageBreak,
    /// Break computed by the office suite the last time the file was saved.
    SoftBreak,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Path in the template folder.
    pub file: String,
    pub width: f64,
    pub height: f64,
    /// Cropped fractions: left, top, right, bottom. Negative ones add space.
    pub crop: [f64; 4],
    /// Mirrored horizontally, vertically.
    pub flip: (bool, bool),
    /// From 0 to 1 (invisible).
    pub fade: f64,
    /// Text that describes the image to those who cannot see it.
    pub alt: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    Color(String),
    /// Angle in degrees, then stops (color, position from 0 to 1).
    Gradient(f64, Vec<(String, f64)>),
}

impl Shape {
    /// Mirrors the outline.
    pub(super) fn flip(&mut self, horizontal: bool, vertical: bool) {
        let Shape::Path(segments) = self else { return };
        let flip = |p: &mut Point| {
            if horizontal {
                p.0 = 1.0 - p.0;
            }
            if vertical {
                p.1 = 1.0 - p.1;
            }
        };
        for segment in segments {
            match segment {
                Segment::Move(p) | Segment::Line(p) => flip(p),
                Segment::Cubic(a, b, c) => [a, b, c].into_iter().for_each(flip),
                Segment::Close => {}
            }
        }
    }
}

/// Point as fractions of the width and height of a shape.
pub type Point = (f64, f64);

#[derive(Debug, Clone, PartialEq)]
pub enum Segment {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Image(Image),
    Rect,
    /// Corner radius in points.
    Round(f64),
    Ellipse,
    Path(Vec<Segment>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Degrees, clockwise.
    pub rotation: f64,
    pub shape: Shape,
    pub fill: Option<Fill>,
    pub stroke: Stroke,
    pub text: Vec<Block>,
    pub valign: &'static str,
    /// Top, right, bottom, left.
    pub inset: [f64; 4],
    /// Stacking order: in front of the text or not, then height.
    pub order: (bool, i64),
}

impl Placed {
    pub(super) fn new(shape: Shape, x: f64, y: f64, width: f64, height: f64) -> Self {
        Placed {
            x,
            y,
            width,
            height,
            rotation: 0.0,
            shape,
            fill: None,
            stroke: None,
            text: Vec::new(),
            valign: "top",
            inset: [0.0; 4],
            order: (true, 0),
        }
    }
}

/// Header and footer.
pub type Bands = (Vec<Block>, Vec<Block>);

/// Part of the document with its own page settings.
#[derive(Debug, Clone, Default)]
pub struct Section {
    pub page: Page,
    pub blocks: Vec<Block>,
    pub header: Vec<Block>,
    pub footer: Vec<Block>,
    /// Header and footer of the first page, when they differ.
    pub first: Option<Bands>,
    /// Header and footer of the even pages, when they differ.
    pub even: Option<Bands>,
    /// `top`, `horizon` or `bottom`.
    pub valign: &'static str,
    pub lost: Lost,
}

/// What a section has and the template does not, to tell the user.
#[derive(Debug, Clone, Default)]
pub struct Lost {
    pub borders: bool,
    pub columns: bool,
    /// Page numbers written as `i, ii, iii` or `a, b, c`.
    pub number_format: bool,
    /// Page numbers that do not follow those of the pages before.
    pub number_start: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Heading {
    pub text: TextStyle,
    pub par: ParStyle,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableStyle {
    pub header_fill: Option<String>,
    pub header_text: Option<String>,
    pub border: Stroke,
}

/// Everything read from the office document.
#[derive(Debug, Default)]
pub struct Model {
    pub lang: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub organization: Option<String>,
    pub accent: Option<String>,
    pub text: TextStyle,
    pub par: ParStyle,
    pub headings: Vec<Heading>,
    /// Adds up the space below a paragraph and the space above the next one.
    /// Otherwise, the larger one is used.
    pub adds_spaces: bool,
    /// Look of the document title.
    pub title_style: Option<Heading>,
    /// Typst numbering pattern of the headings.
    pub numbering: Option<String>,
    /// Bullets, then numbers of the lists.
    pub lists: [Option<List>; 2],
    pub table: TableStyle,
    pub sections: Vec<Section>,
    pub watermark: Option<String>,
    /// Images and fonts: path in the template folder, content.
    pub files: Vec<(String, Vec<u8>)>,
    /// Texts shown by the fields in the model.
    pub values: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

/// Elements that blocks hold, with the squares of their tables.
pub(super) fn weight(blocks: &[Block]) -> usize {
    let placed = |p: &Placed| {
        let points = match &p.shape {
            Shape::Path(segments) => segments.len(),
            _ => 0,
        };
        1 + points + weight(&p.text)
    };
    let one = |block: &Block| match block {
        Block::Par(par) => {
            let runs = par.runs.iter().map(|run| match run {
                Run::Placed(p) => placed(p),
                _ => 1,
            });
            1 + runs.sum::<usize>()
        }
        Block::Table(table) => {
            let cells = table.rows.iter().flatten().map(|c| weight(&c.blocks));
            1 + table.rows.len() * table.columns() + cells.sum::<usize>()
        }
        Block::Placed(p) => placed(p),
        Block::PageBreak | Block::SoftBreak => 1,
    };
    blocks.iter().map(one).sum()
}

/// For each column, the rows still taken by the cells of the rows above.
#[derive(Default)]
struct Taken(Vec<usize>);

impl Taken {
    fn next_row(&mut self) {
        for rows in &mut self.0 {
            *rows = rows.saturating_sub(1);
        }
    }

    fn is_free(&self, column: usize) -> bool {
        self.0.get(column).is_none_or(|rows| *rows == 0)
    }

    /// First free column from this one.
    fn free(&self, mut column: usize) -> usize {
        while !self.is_free(column) {
            column += 1;
        }
        column
    }

    fn take(&mut self, column: usize, cell: &Cell) {
        let end = column + cell.span;
        if self.0.len() < end {
            self.0.resize(end, 0);
        }
        self.0[column..end].fill(cell.rows);
    }
}

impl Table {
    /// Whether cells take several rows.
    pub(super) fn has_tall_cells(&self) -> bool {
        self.rows.iter().flatten().any(|cell| cell.rows > 1)
    }

    /// Column of each cell.
    pub(super) fn places(&self) -> Vec<Vec<usize>> {
        let mut taken = Taken::default();
        let row = |row: &Vec<Cell>| {
            let mut next = 0;
            let place = |cell: &Cell| {
                let column = taken.free(next);
                taken.take(column, cell);
                next = column + cell.span;
                column
            };
            let places = row.iter().map(place).collect();
            taken.next_row();
            places
        };
        self.rows.iter().map(row).collect()
    }

    /// Columns of the longest row.
    pub(super) fn columns(&self) -> usize {
        if self.has_tall_cells() {
            let places = self.places();
            let cells = self.rows.iter().flatten().zip(places.iter().flatten());
            return cells.map(|(cell, x)| x + cell.span).max().unwrap_or(1);
        }
        let spans = |row: &Vec<Cell>| row.iter().map(|c| c.span).sum();
        self.rows.iter().map(spans).max().unwrap_or(1)
    }

    /// Drops what goes over the largest number of columns, and makes each cell stop
    /// before the next ones and at the last row. Returns whether it dropped cells.
    pub(super) fn limit(&mut self) -> bool {
        self.widths.truncate(MAX_COLUMNS);
        let mut dropped = false;
        let mut taken = Taken::default();
        let mut left = self.rows.len();
        for row in &mut self.rows {
            let mut next = 0;
            row.retain_mut(|cell| {
                let column = taken.free(next);
                let room = (column..MAX_COLUMNS).take_while(|x| taken.is_free(*x));
                cell.span = room.take(cell.span).count();
                cell.rows = cell.rows.clamp(1, left);
                if cell.span == 0 {
                    dropped = true;
                    return false;
                }
                taken.take(column, cell);
                next = column + cell.span;
                true
            });
            taken.next_row();
            left -= 1;
        }
        dropped
    }

    /// Height of the rows, estimated. The last row of a tall cell makes room for it.
    fn height(&self) -> f64 {
        let mut heights = vec![0.0_f64; self.rows.len()];
        let mut tall = Vec::new();
        for (y, row) in self.rows.iter().enumerate() {
            for cell in row {
                let end = (y + cell.rows.max(1)).min(self.rows.len());
                if end == y + 1 {
                    heights[y] = heights[y].max(height(&cell.blocks));
                } else {
                    tall.push((end, y, height(&cell.blocks)));
                }
            }
        }
        tall.sort_by_key(|(end, ..)| *end);
        for (end, y, needed) in tall {
            let others: f64 = heights[y..end - 1].iter().sum();
            heights[end - 1] = heights[end - 1].max(needed - others);
        }
        heights.iter().sum()
    }
}

/// Runs `action` on every paragraph, including those of tables and text boxes.
pub(super) fn each_par(blocks: &mut [Block], action: &mut dyn FnMut(&mut Par)) {
    for block in blocks {
        match block {
            Block::Par(par) => {
                action(par);
                for run in &mut par.runs {
                    if let Run::Placed(placed) = run {
                        each_par(&mut placed.text, action);
                    }
                }
            }
            Block::Table(table) => {
                for cell in table.rows.iter_mut().flatten() {
                    each_par(&mut cell.blocks, action);
                }
            }
            Block::Placed(placed) => each_par(&mut placed.text, action),
            _ => {}
        }
    }
}

/// Height of blocks, estimated without the font metrics.
pub(super) fn height(blocks: &[Block]) -> f64 {
    blocks
        .iter()
        .map(|block| match block {
            Block::Par(par) => {
                let mut size: f64 = 0.0;
                let mut image: f64 = 0.0;
                let mut lines = 1.0;
                for run in &par.runs {
                    match run {
                        Run::Text(_, s) | Run::Field(_, s) => {
                            size = size.max(s.size.unwrap_or(0.0))
                        }
                        Run::Image(i) => image = image.max(i.height),
                        Run::Break => lines += 1.0,
                        _ => {}
                    }
                }
                if size == 0.0 {
                    size = par.mark.size.unwrap_or(12.0);
                }
                let line = match par.style.line {
                    Some(Line::Times(n)) => size * 1.2 * n,
                    Some(Line::Exact(h)) => h,
                    None => size * 1.2,
                };
                let gaps = par
                    .style
                    .rule_above
                    .as_ref()
                    .and(par.style.gap_above)
                    .unwrap_or(0.0)
                    + par
                        .style
                        .rule_below
                        .as_ref()
                        .and(par.style.gap_below)
                        .unwrap_or(0.0);
                let space = par.style.above.unwrap_or(0.0) + par.style.below.unwrap_or(0.0);
                line.max(image) + line * (lines - 1.0) + space + gaps
            }
            Block::Table(table) => table.height(),
            _ => 0.0,
        })
        .sum()
}

/// Visible text of blocks, without placed elements.
pub(super) fn plain(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            Block::Par(par) => {
                for run in &par.runs {
                    match run {
                        Run::Text(t, _) => out.push_str(t),
                        Run::Field(name, _) => out.push_str(&format!("${name}$")),
                        _ => {}
                    }
                }
                out.push('\n');
            }
            Block::Table(table) => {
                for cell in table.rows.iter().flatten() {
                    out.push_str(&plain(&cell.blocks));
                }
            }
            _ => {}
        }
    }
    out
}
