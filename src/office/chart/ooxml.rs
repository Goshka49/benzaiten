//! Reads the chart parts of a Word document.

use std::collections::HashMap;

use roxmltree::Node;

use super::*;
use crate::office::model::Fill;
use crate::office::theme::Theme;
use crate::office::xml::{attr, child, find, font_size, number, path};

/// Drawing unit: 12700 per point.
const EMU: f64 = 12700.0;

/// Reads a `chartSpace`. The error is the kind of a chart that is not drawn.
pub fn read(root: Node, theme: &Theme) -> Result<Chart, String> {
    let reader = Reader { theme };
    reader.chart(root)
}

fn is_on(node: Option<Node>) -> bool {
    node.is_some_and(|n| !matches!(attr(n, "val"), Some("0" | "false")))
}

fn val<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    attr(child(node, name)?, "val")
}

fn children<'a, 'i>(node: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(move |n| n.is_element() && n.tag_name().name() == name)
}

struct Reader<'t> {
    theme: &'t Theme,
}

impl Reader<'_> {
    fn chart(&self, root: Node) -> Result<Chart, String> {
        let node = child(root, "chart").ok_or("unknown")?;
        let area = child(node, "plotArea").ok_or("unknown")?;
        let text = self.text(root, &TextStyle::default());
        let mut chart = Chart {
            fill: self
                .fill(root)
                .or_else(|| self.theme.colors.get("lt1").cloned()),
            outline: self.line(root, Some((0.75, "#d9d9d9".to_string()))),
            wall: self.fill(area),
            ..Default::default()
        };
        let mut axes: HashMap<&str, Node> = HashMap::new();
        for axis in area.children().filter(Node::is_element) {
            if axis.tag_name().name().ends_with("Ax") {
                axes.extend(val(axis, "axId").map(|id| (id, axis)));
            }
        }
        let mut used: [Option<Node>; 3] = [None; 3];
        let mut index = 0;
        for plot in area.children().filter(Node::is_element) {
            let Some(name) = plot.tag_name().name().strip_suffix("Chart") else {
                continue;
            };
            let Some(mut read) = self.plot(plot, name, &mut chart)? else {
                continue;
            };
            let ids = children(plot, "axId").filter_map(|n| axes.get(attr(n, "val")?).copied());
            let ids: Vec<Node> = ids.take(3).collect();
            // The values of a chart of points are on both axes.
            let is_flat = |n: &Node| {
                let places = if read.kind == Kind::FlatBar {
                    ["l", "r"]
                } else {
                    ["b", "t"]
                };
                match (read.kind, n.tag_name().name()) {
                    (Kind::Points, _) => places.contains(&val(*n, "axPos").unwrap_or("b")),
                    (_, name) => name != "valAx",
                }
            };
            let x = ids.iter().copied().find(is_flat);
            let y = ids.iter().copied().find(|n| !is_flat(n));
            used[0] = used[0].or(x);
            match used[1] {
                None => used[1] = y,
                Some(first) if y.is_some_and(|y| y != first) => {
                    read.second = true;
                    used[2] = used[2].or(y);
                }
                _ => {}
            }
            for series in children(plot, "ser") {
                let series = self.series(series, plot, &read, index, &text);
                index += 1;
                if !chart.keep(&mut read, series) {
                    break;
                }
            }
            chart.plots.push(read);
            if chart.plots.len() == MAX_PLOTS {
                break;
            }
        }
        if chart.plots.is_empty() {
            return Err("unknown".to_string());
        }
        for (to, from) in [&mut chart.x, &mut chart.y, &mut chart.second]
            .into_iter()
            .zip(used)
        {
            match from {
                Some(node) => *to = self.axis(node, &text),
                None => to.hidden = true,
            }
        }
        // Whether the first category is on the edge is written with the values.
        let between = used[1].and_then(|n| val(n, "crossBetween"));
        chart.x.on_edges = match between {
            Some(between) => between == "midCat",
            None => chart.plots.iter().all(|p| p.kind == Kind::Area),
        };
        chart.title = self.title(node, &text, 14.0);
        let mut series = chart.plots.iter().flat_map(|p| &p.series);
        if let (None, Some(only), None) = (child(node, "title"), series.next(), series.next()) {
            // Without its own text, the title is the name of the only series.
            if !is_on(child(node, "autoTitleDeleted")) && !only.name.is_empty() {
                let style = self.sized(&text, 14.0);
                chart.title = Some((only.name.clone(), style));
            }
        }
        chart.legend = child(node, "legend").map(|legend| {
            let side = match val(legend, "legendPos") {
                Some("t") => Side::Top,
                Some("b") => Side::Bottom,
                Some("l") => Side::Left,
                _ => Side::Right,
            };
            (side, self.text(legend, &text))
        });
        Ok(chart)
    }

    /// `None` for an element that is not a plot.
    fn plot(&self, node: Node, name: &str, chart: &mut Chart) -> Result<Option<Plot>, String> {
        let flat = |name: &str| name.strip_suffix("3D").unwrap_or(name).to_string();
        let kind = match flat(name).as_str() {
            "bar" if val(node, "barDir") == Some("bar") => Kind::FlatBar,
            "bar" => Kind::Bar,
            "line" => Kind::Line,
            "area" => Kind::Area,
            "pie" | "ofPie" => Kind::Pie(0.0),
            "doughnut" => {
                let hole = number(val(node, "holeSize")).unwrap_or(50.0);
                Kind::Pie((hole / 100.0).clamp(0.0, 0.95))
            }
            "scatter" | "bubble" => Kind::Points,
            "radar" => Kind::Radar,
            "stock" => Kind::Stock,
            other => return Err(short(other)),
        };
        if name.ends_with("3D") {
            chart.note = Some("a 3D chart is drawn without depth".to_string());
        } else if name == "ofPie" {
            chart.note = Some("a pie of pie chart is drawn as one pie".to_string());
        }
        let mut plot = Plot::new(kind);
        plot.stacking = match val(node, "grouping") {
            Some("stacked") => Stacking::Stacked,
            Some("percentStacked") => Stacking::Percent,
            _ => Stacking::None,
        };
        let share = |key: &str| number(val(node, key)).map(|v| v / 100.0);
        plot.gap = share("gapWidth").unwrap_or(1.5).clamp(0.0, 5.0);
        plot.overlap = share("overlap").unwrap_or(0.0).clamp(-1.0, 1.0);
        plot.angle = number(val(node, "firstSliceAng")).unwrap_or(0.0) % 360.0;
        plot.varied = is_on(child(node, "varyColors"));
        Ok(Some(plot))
    }

    fn series(
        &self,
        node: Node,
        group: Node,
        plot: &Plot,
        index: usize,
        base: &TextStyle,
    ) -> Series {
        let place = val(node, "idx").and_then(|v| v.parse().ok());
        let place: usize = place.unwrap_or(index);
        let properties = child(node, "spPr");
        let line_node = properties.and_then(|p| child(p, "ln"));
        let own_line = line_node.and_then(|n| self.stroke(n));
        let own_fill = self.fill(node);
        let is_line = matches!(
            plot.kind,
            Kind::Line | Kind::Points | Kind::Radar | Kind::Stock
        );
        let automatic = self.accent(place);
        let color = if is_line {
            // A line without color has points, which can have one.
            let marker = child(node, "marker").and_then(|n| self.fill(n));
            let line = own_line.as_ref().map(|(_, color)| color.clone());
            line.or(marker.filter(|c| c != "none"))
        } else {
            own_fill
        };
        let color = color.unwrap_or(automatic);
        let hidden = line_node.is_some_and(|n| child(n, "noFill").is_some());
        let line = match own_line {
            Some(line) => Some(line),
            None if hidden || !is_line || plot.kind == Kind::Stock => None,
            None => {
                let width = line_node.and_then(|n| number(attr(n, "w")));
                let width = width.map_or(2.25, |w| (w / EMU).clamp(0.0, 50.0));
                Some((width, color.clone()))
            }
        };
        // The plot, then the series, tell whether the points are shown.
        let symbol = path(node, &["marker", "symbol"]).and_then(|n| attr(n, "val"));
        let markers = match plot.kind {
            Kind::Line => symbol.map_or(is_on(child(group, "marker")), |s| s != "none"),
            Kind::Points => symbol != Some("none"),
            Kind::Radar => {
                symbol.is_some_and(|s| s != "none") || val(group, "radarStyle") == Some("marker")
            }
            _ => false,
        };
        let categories = child(node, "cat").map(texts).unwrap_or_default();
        let (mut colors, mut apart) = (HashMap::new(), HashMap::new());
        let explosion = |node| number(val(node, "explosion")).map(|v| (v / 100.0).clamp(0.0, 1.0));
        if let Some(far) = explosion(node) {
            apart.extend((0..100).map(|i| (i, far)));
        }
        for point in children(node, "dPt").take(MAX_POINTS) {
            let index = val(point, "idx").and_then(|v| v.parse::<usize>().ok());
            let Some(index) = index else { continue };
            let color = self.fill(point).or_else(|| {
                let line = path(point, &["spPr", "ln"]).filter(|_| is_line)?;
                Some(self.stroke(line)?.1)
            });
            colors.extend(color.map(|c| (index, c)));
            apart.extend(explosion(point).map(|far| (index, far)));
        }
        if plot.varied || matches!(plot.kind, Kind::Pie(_)) {
            let single = children(group, "ser").count() == 1;
            let count = if single || matches!(plot.kind, Kind::Pie(_)) {
                child(node, "val").map_or(0, |n| values(n).len())
            } else {
                0
            };
            for i in 0..count {
                colors.entry(i).or_insert_with(|| self.accent(i));
            }
        }
        let labels = child(node, "dLbls").or_else(|| child(group, "dLbls"));
        Series {
            name: child(node, "tx").map(first_text).unwrap_or_default(),
            categories,
            xs: child(node, "xVal").map(values).unwrap_or_default(),
            sizes: child(node, "bubbleSize").map(values).unwrap_or_default(),
            values: child(node, "val")
                .or_else(|| child(node, "yVal"))
                .map(values)
                .unwrap_or_default(),
            color,
            line,
            markers,
            smooth: is_on(child(node, "smooth")),
            colors,
            apart,
            labels: labels.and_then(|n| self.labels(n, base)),
        }
    }

    fn labels(&self, node: Node, base: &TextStyle) -> Option<Labels> {
        let shows = |key| is_on(child(node, key));
        let labels = Labels {
            value: shows("showVal"),
            percent: shows("showPercent"),
            category: shows("showCatName"),
            series: shows("showSerName"),
            format: child(node, "numFmt")
                .and_then(|n| attr(n, "formatCode"))
                .map(str::to_string)
                .or_else(|| {
                    let code = node.parent().and_then(|n| find(n, "val"))?;
                    Some(find(code, "formatCode")?.text()?.to_string())
                })
                .unwrap_or_default(),
            text: self.text(node, base),
        };
        (labels.value || labels.percent || labels.category || labels.series).then_some(labels)
    }

    fn axis(&self, node: Node, base: &TextStyle) -> Axis {
        let scaling = |key: &str| {
            let text = attr(path(node, &["scaling", key])?, "val")?;
            Some(text)
        };
        let grid = child(node, "majorGridlines");
        let gray = || Some((0.75, "#868686".to_string()));
        let source = child(node, "numFmt").and_then(|n| attr(n, "formatCode"));
        let labels = val(node, "tickLblPos") != Some("none");
        Axis {
            title: self.title(node, base, 10.0),
            hidden: is_on(child(node, "delete")) || !labels,
            text: self.text(node, base),
            line: self.line(node, gray()),
            grid: grid.and_then(|n| self.line(n, gray())),
            min: scaling("min").and_then(value),
            max: scaling("max").and_then(value),
            step: val(node, "majorUnit").and_then(value).filter(|v| *v > 0.0),
            log: scaling("logBase").is_some(),
            reversed: scaling("orientation") == Some("maxMin"),
            format: source.unwrap_or("").to_string(),
            on_edges: false,
        }
    }

    /// Title of the chart or of an axis. `size` is the usual one.
    fn title(&self, node: Node, base: &TextStyle, size: f64) -> Option<(String, TextStyle)> {
        let title = child(node, "title")?;
        let text = child(title, "tx").map(first_text).unwrap_or_default();
        let style = self.text(title, &self.sized(base, size));
        (!text.is_empty()).then_some((text, style))
    }

    /// Look of a title, which follows the size of the other texts when it is known.
    fn sized(&self, base: &TextStyle, size: f64) -> TextStyle {
        TextStyle {
            size: Some(
                base.size
                    .map_or(size, |own| own * if size > 10.0 { 1.2 } else { 1.0 }),
            ),
            bold: Some(true),
            ..base.clone()
        }
    }

    /// Look of the texts of an element, from its paragraphs then its first run.
    fn text(&self, node: Node, base: &TextStyle) -> TextStyle {
        let mut style = base.clone();
        let holder = child(node, "txPr").or_else(|| path(node, &["tx", "rich"]));
        let first = holder.and_then(|n| child(n, "p"));
        let default = first.and_then(|n| path(n, &["pPr", "defRPr"]));
        let run = first.and_then(|n| path(n, &["r", "rPr"]));
        for node in [default, run].into_iter().flatten() {
            let flag = |key| attr(node, key).map(|v| v == "1" || v == "true");
            style.merge(&TextStyle {
                font: child(node, "latin")
                    .and_then(|n| attr(n, "typeface"))
                    .and_then(|name| self.theme.typeface(name)),
                size: number(attr(node, "sz")).and_then(|v| font_size(v / 100.0)),
                color: child(node, "solidFill").and_then(|n| self.theme.color(n)),
                bold: flag("b"),
                italic: flag("i"),
                ..Default::default()
            });
        }
        style.font = style.font.or_else(|| self.theme.minor.clone());
        style
    }

    /// Fill of an element: a gradient becomes one of its colors.
    fn fill(&self, node: Node) -> Option<String> {
        let properties = child(node, "spPr")?;
        if child(properties, "noFill").is_some() {
            return Some("none".to_string());
        }
        self.plain(properties)
    }

    fn plain(&self, node: Node) -> Option<String> {
        match self.theme.fill(node)? {
            Fill::Color(color) => Some(color),
            Fill::Gradient(_, stops) => stops.into_iter().next().map(|(color, _)| color),
        }
    }

    fn stroke(&self, line: Node) -> Stroke {
        let width = number(attr(line, "w")).map_or(0.75, |w| w / EMU);
        Some((width.clamp(0.0, 50.0), self.plain(line)?))
    }

    /// Line around an element, or the usual one.
    fn line(&self, node: Node, usual: Stroke) -> Stroke {
        let Some(line) = path(node, &["spPr", "ln"]) else {
            return usual;
        };
        if child(line, "noFill").is_some() {
            return None;
        }
        self.stroke(line).or(usual)
    }

    /// Color of a series or point that has none: those of the theme, then darker
    /// ones.
    fn accent(&self, index: usize) -> String {
        const OFFICE: [&str; 6] = [
            "#4472c4", "#ed7d31", "#a5a5a5", "#ffc000", "#5b9bd5", "#70ad47",
        ];
        let key = format!("accent{}", index % 6 + 1);
        let color = self.theme.colors.get(&key).map(String::as_str);
        let color = color.unwrap_or(OFFICE[index % 6]);
        let share = [1.0, 0.6, 0.8, 0.5][index / 6 % 4];
        let channel = |i: usize| {
            let digits = color.get(i..i + 2).unwrap_or("0");
            (f64::from(u8::from_str_radix(digits, 16).unwrap_or(0)) * share) as u8
        };
        format!("#{:02x}{:02x}{:02x}", channel(1), channel(3), channel(5))
    }
}

/// Points of the cache of a reference, or of a literal, each at its index.
fn points<'a, 'i>(node: Node<'a, 'i>) -> Vec<(usize, Node<'a, 'i>)> {
    let level = find(node, "lvl").unwrap_or(node);
    let points = level.descendants().filter(|n| {
        let name = n.tag_name().name();
        n.is_element() && name == "pt"
    });
    let points = points.filter_map(|n| {
        let index: usize = attr(n, "idx")?.parse().ok()?;
        (index < MAX_POINTS).then_some((index, n))
    });
    points.take(MAX_POINTS).collect()
}

fn values(node: Node) -> Vec<Option<f64>> {
    let mut out = Vec::new();
    for (index, point) in points(node) {
        if out.len() <= index {
            out.resize(index + 1, None);
        }
        out[index] = child(point, "v").and_then(|n| n.text()).and_then(value);
    }
    out
}

fn texts(node: Node) -> Vec<String> {
    let code = find(node, "formatCode").and_then(|n| n.text());
    let code = code.filter(|_| find(node, "strCache").is_none());
    let mut out = Vec::new();
    for (index, point) in points(node) {
        if out.len() <= index {
            out.resize(index + 1, String::new());
        }
        let text = child(point, "v").and_then(|n| n.text()).unwrap_or("");
        out[index] = match (code, value(text)) {
            (Some(code), Some(number)) => format::number(number, code, format::signs("en")),
            _ => short(text),
        };
    }
    out
}

/// Text of a title or of a series: written there, or cached from a cell.
fn first_text(node: Node) -> String {
    let texts = |name: &'static str| {
        let nodes = node.descendants().filter(move |n| {
            let own = n.tag_name().name();
            n.is_element() && own == name
        });
        nodes.filter_map(|n| n.text()).take(100)
    };
    let rich = child(node, "rich").is_some();
    let paragraphs: Vec<String> = if rich {
        let lines = node.descendants().filter(|n| n.tag_name().name() == "p");
        let line = |n: Node| -> String {
            let parts = n.descendants().filter(|n| n.tag_name().name() == "t");
            parts.filter_map(|n| n.text()).collect()
        };
        lines.take(20).map(line).collect()
    } else {
        texts("v").map(str::to_string).collect()
    };
    short(&paragraphs.join(" "))
}
