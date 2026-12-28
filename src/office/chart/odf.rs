//! Reads the chart objects of a LibreOffice document.

use std::collections::HashMap;

use roxmltree::{Document, Node};

use super::*;
use crate::office::xml::{attr, child, find, font_name, font_size, hex, length, number, path};

/// Colors of LibreOffice for the series that have none.
const COLORS: [&str; 12] = [
    "#004586", "#ff420e", "#ffd320", "#579d1c", "#7e0021", "#83caff", "#314004", "#aecf00",
    "#4b1f6f", "#ff950e", "#c5000b", "#0084d1",
];
/// Cells of the table of values, columns of one row.
const MAX_CELLS: usize = 100_000;
const MAX_COLUMNS: usize = 300;

/// Reads the `content.xml` of a chart. `None` when it is another object. The
/// error is the kind of a chart that is not drawn.
pub fn read(doc: &Document) -> Option<Result<Chart, String>> {
    let node = path(doc.root_element(), &["body", "chart", "chart"])?;
    let mut styles = HashMap::new();
    let mut formats = HashMap::new();
    for style in doc.descendants().filter(Node::is_element) {
        let Some(name) = attr(style, "name") else {
            continue;
        };
        match style.tag_name().name() {
            "style" => drop(styles.insert(name, style)),
            "number-style" | "percentage-style" | "currency-style" | "date-style" => {
                formats.insert(name, format_code(style));
            }
            _ => {}
        }
    }
    let reader = Reader {
        styles,
        formats,
        cells: cells(node),
    };
    Some(reader.chart(node))
}

struct Reader<'a, 'i> {
    styles: HashMap<&'a str, Node<'a, 'i>>,
    formats: HashMap<&'a str, String>,
    /// Value and text of the cells of the table.
    cells: Vec<Vec<(Option<f64>, String)>>,
}

type Range = ((usize, usize), (usize, usize));

fn kind_of<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    let class = attr(node, "class")?;
    Some(class.rsplit(':').next().unwrap_or(class))
}

fn is(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

fn all_text(node: Node) -> String {
    let lines = node.children().filter(|n| is(*n, "p"));
    let lines = lines.map(|n| {
        let parts = n.descendants().filter(Node::is_text);
        parts.filter_map(|n| n.text()).collect::<String>()
    });
    short(&lines.take(20).collect::<Vec<_>>().join(" "))
}

impl<'a, 'i> Reader<'a, 'i> {
    /// Property of the style of an element, in one of its groups.
    fn get(&self, node: Node<'a, 'i>, group: &str, key: &str) -> Option<&'a str> {
        let style = self.styles.get(attr(node, "style-name")?)?;
        attr(child(*style, &format!("{group}-properties"))?, key)
    }

    fn is_on(&self, node: Node<'a, 'i>, key: &str) -> bool {
        self.get(node, "chart", key) == Some("true")
    }

    fn chart(&self, node: Node<'a, 'i>) -> Result<Chart, String> {
        let area = child(node, "plot-area").ok_or("unknown")?;
        let name = kind_of(node).unwrap_or("bar");
        let mut chart = Chart {
            fill: self.fill(node).or_else(|| Some("#ffffff".to_string())),
            outline: self.stroke(node),
            wall: child(area, "wall").and_then(|n| self.fill(n)),
            ..Default::default()
        };
        chart.x.hidden = true;
        chart.y.hidden = true;
        chart.second.hidden = true;
        let mut categories = None;
        let axes = area.children().filter(|n| is(*n, "axis"));
        for axis in axes {
            let second = attr(axis, "name").is_some_and(|n| n.starts_with("secondary"));
            let to = match (attr(axis, "dimension"), second) {
                (Some("x"), false) => &mut chart.x,
                (Some("y"), false) => &mut chart.y,
                (Some("y"), true) => &mut chart.second,
                _ => continue,
            };
            *to = self.axis(axis);
            if let Some(cells) = child(axis, "categories") {
                categories = attr(cells, "cell-range-address").and_then(range);
            }
        }
        if self.is_on(area, "three-dimensional") {
            chart.note = Some("a 3D chart is drawn without depth".to_string());
        }
        let stacking = match (self.is_on(area, "percentage"), self.is_on(area, "stacked")) {
            (true, _) => Stacking::Percent,
            (_, true) => Stacking::Stacked,
            _ => Stacking::None,
        };
        let is_date = chart.x.format.contains('y');
        let categories: Vec<String> = match categories {
            Some(range) if is_date => {
                let date = |cell: &(Option<f64>, String)| match cell.0 {
                    Some(days) => format::number(days, &chart.x.format, format::signs("en")),
                    None => cell.1.clone(),
                };
                self.range(range).into_iter().map(date).collect()
            }
            Some(range) => self.texts(range),
            // The first column, without its title.
            None => {
                let rows = self.cells.iter().skip(1);
                rows.filter_map(|row| Some(row.first()?.1.clone()))
                    .collect()
            }
        };
        let mut xs: Vec<Option<f64>> = Vec::new();
        for (index, item) in (area.children().filter(|n| is(*n, "series"))).enumerate() {
            let name = kind_of(item).unwrap_or(name);
            let name = if name == "bar" && kind_of(node) == Some("stock") {
                "stock"
            } else {
                name
            };
            let mut plot = Plot::new(self.kind(node, area, name)?);
            plot.stacking = stacking;
            plot.second = attr(item, "attached-axis").is_some_and(|n| n.starts_with("secondary"));
            // The bars are set with the axis of their values.
            let axis = area.children().find(|n| {
                is(*n, "axis")
                    && attr(*n, "dimension") == Some("y")
                    && attr(*n, "name").is_some_and(|n| n.starts_with("secondary")) == plot.second
            });
            let share = |key| {
                let text = self.get(axis?, "chart", key)?;
                Some(number(Some(text.trim_end_matches('%')))? / 100.0)
            };
            plot.gap = share("gap-width").unwrap_or(1.0).clamp(0.0, 5.0);
            plot.overlap = share("overlap").unwrap_or(0.0).clamp(-1.0, 1.0);
            // From the right, counterclockwise.
            let angle = number(self.get(area, "chart", "angle-offset")).unwrap_or(90.0);
            plot.angle = (90.0 - angle).rem_euclid(360.0);
            // LibreOffice writes the direction with the axis of the values.
            plot.clockwise = chart.y.reversed;
            let same = chart.plots.last().is_some_and(|last| {
                last.kind == plot.kind && last.second == plot.second && plot.kind != Kind::Stock
                    || last.kind == Kind::Stock && plot.kind == Kind::Stock
            });
            let mut plot = if same {
                chart.plots.pop().unwrap_or(plot)
            } else {
                plot
            };
            let series = self.series(item, index, &plot, &categories, &mut xs);
            let more = chart.keep(&mut plot, series);
            chart.plots.push(plot);
            if !more {
                break;
            }
        }
        // The first ring is the outer one.
        for plot in &mut chart.plots {
            if matches!(plot.kind, Kind::Pie(hole) if hole > 0.0) {
                plot.series.reverse();
            }
        }
        if chart.is_empty() {
            return Err("empty".to_string());
        }
        chart.x.on_edges = chart.plots.iter().all(|p| p.kind == Kind::Area);
        chart.title = child(node, "title").and_then(|n| self.title(n, 13.0));
        chart.legend = child(node, "legend").map(|legend| {
            let side = match attr(legend, "legend-position") {
                Some("top") => Side::Top,
                Some("bottom") => Side::Bottom,
                Some("start") => Side::Left,
                _ => Side::Right,
            };
            (side, self.text(legend, 10.0))
        });
        Ok(chart)
    }

    fn kind(&self, node: Node, area: Node<'a, 'i>, name: &str) -> Result<Kind, String> {
        Ok(match name {
            "bar" if self.is_on(area, "vertical") => Kind::FlatBar,
            "bar" => Kind::Bar,
            "line" => Kind::Line,
            "area" => Kind::Area,
            "ring" => Kind::Pie(0.5),
            // The parts of a ring are also written as those of a circle.
            "circle" if kind_of(node) == Some("ring") => Kind::Pie(0.5),
            "circle" => Kind::Pie(0.0),
            "scatter" | "bubble" => Kind::Points,
            "radar" | "filled-radar" => Kind::Radar,
            "stock" => Kind::Stock,
            other => return Err(short(other)),
        })
    }

    fn series(
        &self,
        node: Node<'a, 'i>,
        index: usize,
        plot: &Plot,
        categories: &[String],
        xs: &mut Vec<Option<f64>>,
    ) -> Series {
        let place = attr(node, "values-cell-range-address").and_then(range);
        // Without its address, the values are in the next column.
        let place = place.unwrap_or(((1, index + 1), (MAX_POINTS, index + 1)));
        let values = self.values(place);
        let name = attr(node, "label-cell-address").and_then(range);
        let name = name.unwrap_or(((0, index + 1), (0, index + 1)));
        let mut domains = node
            .children()
            .filter(|n| is(*n, "domain"))
            .filter_map(|n| attr(n, "cell-range-address").and_then(range))
            .map(|range| self.values(range));
        let (first, other) = (domains.next(), domains.next());
        let (values, sizes) = match (first, other) {
            // A bubble gives its height, then its place, then its size.
            (Some(height), Some(across)) => {
                *xs = across;
                (height, values)
            }
            (Some(across), None) => {
                *xs = across;
                (values, Vec::new())
            }
            _ => (values, Vec::new()),
        };
        let is_line = matches!(
            plot.kind,
            Kind::Line | Kind::Points | Kind::Radar | Kind::Stock
        );
        let usual = || COLORS[index % COLORS.len()].to_string();
        let own_line = (self.get(node, "graphic", "stroke-color")).and_then(hex);
        let fill = self.fill(node);
        let color = if is_line { own_line.or(fill) } else { fill };
        let color = color.unwrap_or_else(usual);
        let width = self.get(node, "graphic", "stroke-width").and_then(length);
        let stroke = self.get(node, "graphic", "stroke");
        let line = match plot.kind {
            Kind::Stock => None,
            _ if stroke == Some("none") => None,
            _ if is_line => Some((width.unwrap_or(0.0).clamp(1.0, 50.0), color.clone())),
            _ => self.stroke(node),
        };
        let mut colors = HashMap::new();
        let mut apart = HashMap::new();
        // All the slices, or some of them.
        if let Some(far) = number(self.get(node, "chart", "pie-offset")) {
            let far = (far / 100.0).clamp(0.0, 1.0);
            apart.extend((0..values.len()).map(|i| (i, far)));
        }
        let mut at = 0usize;
        for point in node.children().filter(|n| is(*n, "data-point")) {
            let count = number(attr(point, "repeated")).unwrap_or(1.0).max(1.0) as usize;
            let color = self.fill(point).filter(|_| !is_line);
            let far = number(self.get(point, "chart", "pie-offset")).map(|v| v / 100.0);
            for i in (at..at.saturating_add(count)).take_while(|i| *i < values.len()) {
                colors.extend(color.clone().map(|c| (i, c)));
                apart.extend(far.map(|far| (i, far.clamp(0.0, 1.0))));
            }
            at = at.saturating_add(count);
        }
        if matches!(plot.kind, Kind::Pie(_)) {
            for i in 0..values.len() {
                let usual = || COLORS[i % COLORS.len()].to_string();
                colors.entry(i).or_insert_with(usual);
            }
        }
        let number_kind = self.get(node, "chart", "data-label-number");
        let both = number_kind == Some("value-and-percentage");
        let labels = Labels {
            value: both || number_kind == Some("value"),
            percent: both || number_kind == Some("percentage"),
            category: self.is_on(node, "data-label-text"),
            series: false,
            format: self.format(node),
            text: self.text(node, 10.0),
        };
        Series {
            name: self.texts(name).into_iter().next().unwrap_or_default(),
            // Those of the first series are enough.
            categories: if index == 0 {
                categories.to_vec()
            } else {
                Vec::new()
            },
            xs: xs.clone(),
            sizes,
            values,
            color,
            line,
            markers: is_line && self.get(node, "chart", "symbol-type").unwrap_or("none") != "none",
            smooth: false,
            colors,
            apart,
            labels: (labels.value || labels.percent || labels.category).then_some(labels),
        }
    }

    fn axis(&self, node: Node<'a, 'i>) -> Axis {
        let get = |key| self.get(node, "chart", key).and_then(value);
        let grid = node.children().find(|n| {
            let class = attr(*n, "class");
            is(*n, "grid") && class != Some("minor")
        });
        Axis {
            title: child(node, "title").and_then(|n| self.title(n, 9.0)),
            hidden: self.get(node, "chart", "display-label") == Some("false"),
            text: self.text(node, 10.0),
            line: self.stroke(node),
            grid: grid.and_then(|n| self.stroke(n)),
            min: get("minimum"),
            max: get("maximum"),
            step: get("interval-major").filter(|v| *v > 0.0),
            log: self.is_on(node, "logarithmic"),
            reversed: self.is_on(node, "reverse-direction"),
            format: self.format(node),
            on_edges: false,
        }
    }

    fn format(&self, node: Node<'a, 'i>) -> String {
        let style = attr(node, "style-name").and_then(|name| self.styles.get(name));
        let name = style.and_then(|n| attr(*n, "data-style-name"));
        let code = name.and_then(|name| self.formats.get(name));
        code.cloned().unwrap_or_default()
    }

    fn title(&self, node: Node<'a, 'i>, size: f64) -> Option<(String, TextStyle)> {
        let text = all_text(node);
        (!text.is_empty()).then(|| (text, self.text(node, size)))
    }

    fn text(&self, node: Node<'a, 'i>, size: f64) -> TextStyle {
        let get = |key| self.get(node, "text", key);
        let font = get("font-family").map(|f| f.trim_matches(['\'', '"']));
        TextStyle {
            font: font.and_then(font_name),
            size: get("font-size")
                .and_then(length)
                .and_then(font_size)
                .or(Some(size)),
            color: get("color").and_then(hex),
            bold: get("font-weight").map(|v| v == "bold"),
            italic: get("font-style").map(|v| v != "normal"),
            ..Default::default()
        }
    }

    fn fill(&self, node: Node<'a, 'i>) -> Option<String> {
        if self.get(node, "graphic", "fill") == Some("none") {
            return Some("none".to_string());
        }
        self.get(node, "graphic", "fill-color").and_then(hex)
    }

    fn stroke(&self, node: Node<'a, 'i>) -> Stroke {
        let get = |key| self.get(node, "graphic", key);
        if get("stroke") == Some("none") {
            return None;
        }
        let width = get("stroke-width").and_then(length).unwrap_or(0.0);
        let color = get("stroke-color").and_then(hex)?;
        Some((width.clamp(0.25, 50.0), color))
    }

    /// Cells of a range, in the order of the file.
    fn range(&self, ((top, left), (bottom, right)): Range) -> Vec<&(Option<f64>, String)> {
        let rows = self.cells.iter().take(bottom.saturating_add(1)).skip(top);
        let cells = rows.flat_map(|row| {
            let cells = row.iter().take(right.saturating_add(1));
            cells.skip(left)
        });
        cells.take(MAX_POINTS).collect()
    }

    fn values(&self, range: Range) -> Vec<Option<f64>> {
        self.range(range).into_iter().map(|c| c.0).collect()
    }

    fn texts(&self, range: Range) -> Vec<String> {
        let cells = self.range(range).into_iter();
        cells.map(|c| c.1.clone()).collect()
    }
}

/// The table that a chart keeps with its values.
fn cells(chart: Node) -> Vec<Vec<(Option<f64>, String)>> {
    let mut left = MAX_CELLS;
    let mut out = Vec::new();
    let Some(table) = find(chart, "table") else {
        return out;
    };
    for row in table.descendants().filter(|n| is(*n, "table-row")) {
        let mut line: Vec<(Option<f64>, String)> = Vec::new();
        for cell in row.children().filter(|n| is(*n, "table-cell")) {
            let count = number(attr(cell, "number-columns-repeated")).unwrap_or(1.0);
            let count = (count.max(1.0) as usize).min(MAX_COLUMNS - line.len());
            let text = all_text(cell);
            let value = attr(cell, "value").and_then(value);
            line.extend(std::iter::repeat_n((value, text), count));
        }
        let Some(rest) = left.checked_sub(line.len() + 1) else {
            break;
        };
        left = rest;
        out.push(line);
    }
    out
}

/// Rows and columns, from 0, of an address such as `local-table.$B$2:.$B$5`.
fn range(address: &str) -> Option<Range> {
    let cell = |text: &str| {
        let place = text.rsplit('.').next()?.replace('$', "");
        let at = place.find(|c: char| c.is_ascii_digit())?;
        let (letters, digits) = place.split_at(at);
        if letters.is_empty() || letters.len() > 3 {
            return None;
        }
        let column = letters.chars().try_fold(0usize, |sum, c| {
            let digit = c.to_ascii_uppercase() as usize;
            (c.is_ascii_alphabetic()).then(|| sum * 26 + digit - 64)
        })?;
        let row: usize = digits.parse().ok()?;
        Some((row.checked_sub(1)?, column - 1))
    };
    // Some series are made of several ranges: the first one is read.
    let address = address.split(' ').next()?;
    let (first, last) = address.split_once(':').unwrap_or((address, address));
    Some((cell(first)?, cell(last)?))
}

/// Format of Excel for a number style.
fn format_code(style: Node) -> String {
    let mut code = String::new();
    for part in style.children().filter(Node::is_element).take(20) {
        match part.tag_name().name() {
            "number" | "scientific-number" => {
                let grouped = attr(part, "grouping") == Some("true");
                let Some(decimals) = number(attr(part, "decimal-places")) else {
                    // As many decimals as needed.
                    return String::new();
                };
                code.push_str(if grouped { "#,##0" } else { "0" });
                if decimals >= 1.0 {
                    code.push('.');
                    code.push_str(&"0".repeat(decimals.min(10.0) as usize));
                }
            }
            name @ ("year" | "month" | "day") => {
                let long = attr(part, "style") == Some("long");
                code.push_str(match (name, long) {
                    ("year", true) => "yyyy",
                    ("year", false) => "yy",
                    ("month", true) => "mm",
                    ("month", false) => "m",
                    (_, true) => "dd",
                    _ => "d",
                });
            }
            "text" | "currency-symbol" => {
                let text = part.text().unwrap_or("");
                if text.contains('%') {
                    code.push_str(text);
                } else {
                    code.push_str(&format!("\"{}\"", text.replace('"', "")));
                }
            }
            _ => {}
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_give_rows_and_columns() {
        assert_eq!(range("local-table.$B$2:.$B$5"), Some(((1, 1), (4, 1))));
        assert_eq!(range("'a.b c'.AA10"), None);
        assert_eq!(range("'a.b'.AA10"), Some(((9, 26), (9, 26))));
        for address in ["", "a", "$A$0", ".é1", "ABCD1", "A99999999999999999999999"] {
            assert_eq!(range(address), None, "{address}");
        }
    }
}
