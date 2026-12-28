//! Charts of the office documents, drawn again as SVG from the values that the
//! file keeps with them.
//!
//! `ooxml` and `odf` read a `Chart`; `draw` turns it into an SVG, with the numbers
//! written by `format`.

mod draw;
mod format;
mod odf;
mod ooxml;

use std::collections::HashMap;

use super::model::{Placed, Shape, Stroke, TextStyle};
use super::read::whole_image;

pub use odf::read as read_odf;
pub use ooxml::read as read_ooxml;

// Limits of one chart. Those of Excel are 255 series, and larger ones cannot be
// read on a page.
const MAX_SERIES: usize = 100;
const MAX_PLOTS: usize = 20;
const MAX_POINTS: usize = 5000;
/// Values of all the series.
const MAX_VALUES: usize = 20_000;
/// Longest text, in characters.
const MAX_TEXT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Bar,
    /// Bars that go from the left to the right.
    FlatBar,
    Line,
    Area,
    /// Share of the radius that is empty, from 0 to 1.
    Pie(f64),
    /// Points with a horizontal value.
    Points,
    Radar,
    /// Lines from the lowest to the highest value of each category.
    Stock,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Stacking {
    #[default]
    None,
    Stacked,
    Percent,
}

/// Series drawn in the same way.
#[derive(Debug, Clone)]
pub struct Plot {
    pub kind: Kind,
    pub stacking: Stacking,
    /// Space between the groups of bars, and what the bars of a group share, as
    /// fractions of the width of a bar.
    pub gap: f64,
    pub overlap: f64,
    /// Start of the first slice, in degrees from the top.
    pub angle: f64,
    pub clockwise: bool,
    /// Each point has its own color.
    pub varied: bool,
    /// Uses the axis on the right.
    pub second: bool,
    pub series: Vec<Series>,
}

impl Plot {
    fn new(kind: Kind) -> Self {
        Plot {
            kind,
            stacking: Stacking::None,
            gap: 1.5,
            overlap: 0.0,
            angle: 0.0,
            clockwise: true,
            varied: false,
            second: false,
            series: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Series {
    pub name: String,
    pub categories: Vec<String>,
    /// Horizontal values of the points, and their sizes for bubbles.
    pub xs: Vec<Option<f64>>,
    pub sizes: Vec<Option<f64>>,
    pub values: Vec<Option<f64>>,
    pub color: String,
    /// Line of a series of lines or points, outline of the others.
    pub line: Stroke,
    pub markers: bool,
    pub smooth: bool,
    /// Colors of some points, and how far some slices are from the center.
    pub colors: HashMap<usize, String>,
    pub apart: HashMap<usize, f64>,
    pub labels: Option<Labels>,
}

/// Texts written on the points.
#[derive(Debug, Clone, Default)]
pub struct Labels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    pub format: String,
    pub text: TextStyle,
}

#[derive(Debug, Clone, Default)]
pub struct Axis {
    pub title: Option<(String, TextStyle)>,
    pub hidden: bool,
    pub text: TextStyle,
    pub line: Stroke,
    pub grid: Stroke,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: Option<f64>,
    pub log: bool,
    pub reversed: bool,
    pub format: String,
    /// The first and last points are on the edges.
    pub on_edges: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Debug, Clone, Default)]
pub struct Chart {
    pub title: Option<(String, TextStyle)>,
    pub legend: Option<(Side, TextStyle)>,
    pub plots: Vec<Plot>,
    /// Categories, or horizontal values.
    pub x: Axis,
    /// Values, then those on the right.
    pub y: Axis,
    pub second: Axis,
    pub fill: Option<String>,
    pub outline: Stroke,
    /// Background of the plot.
    pub wall: Option<String>,
    /// Told to the user: what is drawn in another way.
    pub note: Option<String>,
}

impl Chart {
    /// SVG of the chart, for a size in points. `lang` gives the look of the numbers.
    pub fn svg(&self, size: (f64, f64), lang: &str) -> Vec<u8> {
        draw::svg(self, size, lang)
    }

    /// Adds a series, within the limits. False when there is no more room.
    fn keep(&mut self, plot: &mut Plot, series: Series) -> bool {
        let used: usize = (self.plots.iter().chain([&*plot]))
            .flat_map(|p| &p.series)
            .map(|s| s.values.len())
            .sum();
        let count: usize = self.plots.iter().map(|p| p.series.len()).sum();
        if count + plot.series.len() >= MAX_SERIES || used + series.values.len() > MAX_VALUES {
            self.note = Some("a chart has too many values: some are left out".to_string());
            return false;
        }
        plot.series.push(series);
        true
    }

    fn is_empty(&self) -> bool {
        let mut series = self.plots.iter().flat_map(|p| &p.series);
        !series.any(|s| s.values.iter().any(Option::is_some))
    }
}

pub const TOO_MANY: &str = "the model has too many charts: some are left out";

/// Note about a chart that is not drawn.
pub fn undrawn(kind: &str) -> String {
    format!("a chart of the kind \"{kind}\" cannot be drawn: put an image of it in the model")
}

/// Image of a chart, described by its title, in `area` (x, y, width, height).
pub fn chart_image(
    chart: &Chart,
    file: String,
    (x, y, width, height): (f64, f64, f64, f64),
) -> Placed {
    let mut shape = whole_image(file, width, height);
    if let Shape::Image(image) = &mut shape {
        image.alt = chart.title.as_ref().map(|(text, _)| text.clone());
    }
    Placed::new(shape, x, y, width, height)
}

/// Value of a point. Larger than a length, and still far from the limits.
fn value(text: &str) -> Option<f64> {
    let number: f64 = text.trim().parse().ok()?;
    (number.abs() < 1e100).then_some(number)
}

/// Text of a chart, on one line.
fn short(text: &str) -> String {
    let text: String = super::xml::clean(text).chars().take(MAX_TEXT).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
