//! VML, the older drawings of Word: watermarks, images, text boxes and the shapes
//! of converted documents.

use std::collections::HashMap;

use roxmltree::Node;

use super::{LocalName, Reader, Rels, NO_FILE};
use crate::office::model::{Block, Fill, Par, Placed, Run, Segment, Shape, Stroke, TextStyle};
use crate::office::preset;
use crate::office::read::{
    describe, description, is_drawn, known_shape, left_out, whole_image, Inline,
};
use crate::office::theme;
use crate::office::xml::{attr, child, clean, font_name, hex, length, number};

/// Width of one letter, for a size of 1.
const LETTER: f64 = 0.55;

type Css<'a> = HashMap<&'a str, &'a str>;

/// Rules of a `style` attribute.
fn css<'a>(node: Node<'a, '_>) -> Css<'a> {
    attr(node, "style")
        .unwrap_or("")
        .split(';')
        .filter_map(|rule| rule.split_once(':'))
        .map(|(k, v)| (k.trim(), v.trim()))
        .collect()
}

/// `10,20`, as numbers or as lengths.
fn pair(value: Option<&str>) -> Option<(f64, f64)> {
    let (x, y) = value?.split_once(',')?;
    let one = |v: &str| {
        if v.trim().is_empty() {
            Some(0.0)
        } else {
            length(v)
        }
    };
    Some((one(x)?, one(y)?))
}

fn is_off(value: Option<&str>) -> bool {
    matches!(value, Some("f" | "false" | "0"))
}

/// `#4f81bd [3204]`, `#fff`, `red`...
fn color(value: &str) -> Option<String> {
    let name = value.split_whitespace().next()?;
    if let Some(digits) = name.strip_prefix('#').filter(|d| d.chars().count() == 3) {
        return hex(&digits.chars().flat_map(|c| [c, c]).collect::<String>());
    }
    hex(name)
        .filter(|_| name.starts_with('#'))
        .or_else(|| theme::named(name).map(str::to_string))
}

fn is_shape(node: &Node) -> bool {
    let names = [
        "shape",
        "rect",
        "roundrect",
        "oval",
        "line",
        "polyline",
        "arc",
        "curve",
        "image",
        "group",
    ];
    node.is_element() && names.contains(&node.tag_name().name())
}

impl Reader<'_> {
    pub(super) fn vml(&mut self, node: Node, rels: &Rels, line: &mut Inline) {
        let mut found = false;
        for shape in node.children().filter(is_shape) {
            found = true;
            self.vml_drawing(shape, rels, line);
        }
        if let Some(object) = child(node, "OLEObject").filter(|_| !found) {
            let kind = clean(attr(object, "ProgID").unwrap_or("unknown"));
            line.note(format!(
                "an embedded object ({kind}) has no image: it is left out"
            ));
        }
    }

    /// Drawing that is not in a group.
    fn vml_drawing(&mut self, shape: Node, rels: &Rels, line: &mut Inline) {
        if let Some(text) = child(shape, "textpath").and_then(|n| attr(n, "string")) {
            let marked = attr(shape, "id").is_some_and(|id| id.contains("WaterMark"));
            if !self.in_body || marked {
                self.watermark = Some(text.to_string());
                return;
            }
        }
        let css = css(shape);
        let size = |key: &str| css.get(key).and_then(|v| length(v));
        let ends = pair(attr(shape, "from")).zip(pair(attr(shape, "to")));
        let is_line = shape.has_tag_name_local("line");
        let (mut left, mut top) = (
            size("margin-left").or_else(|| size("left")).unwrap_or(0.0),
            size("margin-top").or_else(|| size("top")).unwrap_or(0.0),
        );
        let (mut width, mut height) = (size("width"), size("height"));
        if let Some((from, to)) = ends.filter(|_| is_line) {
            (left, top) = (from.0.min(to.0) + left, from.1.min(to.1) + top);
            width = Some((to.0 - from.0).abs());
            height = Some((to.1 - from.1).abs());
        }
        let page = self.page.clone();
        let [margin_top, margin_right, _, margin_left] = page.margins;
        if attr(shape, "hr").is_some_and(|v| !is_off(Some(v))) {
            // The lines that Word draws between paragraphs.
            let whole = page.width - margin_left - margin_right;
            width = width.filter(|w| *w > 0.0).or(Some(whole));
        }
        let (Some(width), Some(height)) = (width, height) else {
            if shape.descendants().any(|n| n.has_tag_name_local("t")) {
                line.note("an old text box has no size: its text is left out".to_string());
            }
            return;
        };
        let mut shapes = Vec::new();
        self.vml_shape(shape, rels, (0.0, 0.0, width, height), &mut shapes);
        describe(&mut shapes, description(attr(shape, "alt")));
        line.keep_notes(&mut shapes);
        let turn = number(css.get("rotation").copied()).unwrap_or(0.0) % 360.0;
        if css.get("position") != Some(&"absolute") {
            line.push_shapes(shapes, (width, height), self.free_width());
            return;
        }
        let relative = |side: &str| {
            let key = format!("mso-position-{side}-relative");
            css.get(key.as_str()).copied()
        };
        let centered = |side: &str| css.get(format!("mso-position-{side}").as_str());
        let place = |side: &str, offset: f64, total: f64, size: f64, margins: (f64, f64)| {
            let (start, length) = match relative(side) {
                Some("page") => (0.0, total),
                _ => (margins.0, total - margins.0 - margins.1),
            };
            match centered(side) {
                Some(&"center") => start + (length - size) / 2.0,
                Some(&("right" | "bottom")) => start + length - size,
                Some(&("left" | "top")) => start,
                _ => start + offset,
            }
        };
        let margins = (margin_left, margin_right);
        let mut x = place("horizontal", left, page.width, width, margins);
        if matches!(relative("horizontal"), None | Some("text" | "char")) {
            x += self.cell_left;
        }
        // Without anything else, the place is the one of the paragraph.
        let flows = centered("vertical").is_none()
            && matches!(relative("vertical"), None | Some("text" | "line"));
        let y = if flows {
            top
        } else {
            let margins = (margin_top, page.margins[2]);
            place("vertical", top, page.height, height, margins)
        };
        let depth = number(css.get("z-index").copied()).unwrap_or(0.0);
        for mut shape in shapes {
            shape.x += x;
            shape.y += y;
            shape.rotation += turn;
            shape.order = (depth >= 0.0, depth as i64);
            if flows {
                shape.x -= margin_left + self.cell_left;
                line.par.runs.push(Run::Placed(shape));
            } else {
                line.blocks.push(Block::Placed(shape));
            }
        }
    }

    /// Shapes of an element that fills `area`.
    fn vml_shape(
        &mut self,
        node: Node,
        rels: &Rels,
        area: (f64, f64, f64, f64),
        out: &mut Vec<Placed>,
    ) {
        let (x, y, width, height) = area;
        if node.has_tag_name_local("group") {
            let (left, top) = pair(attr(node, "coordorigin")).unwrap_or_default();
            let (wide, tall) = pair(attr(node, "coordsize")).unwrap_or((1000.0, 1000.0));
            let (sx, sy) = (width / wide.max(1.0), height / tall.max(1.0));
            for item in node.children().filter(is_shape) {
                let css = css(item);
                let get = |key: &str| css.get(key).and_then(|v| length(v)).unwrap_or(0.0);
                let ends = pair(attr(item, "from")).zip(pair(attr(item, "to")));
                let [l, t, w, h] = match ends {
                    Some((a, b)) => [
                        a.0.min(b.0),
                        a.1.min(b.1),
                        (b.0 - a.0).abs(),
                        (b.1 - a.1).abs(),
                    ],
                    None => ["left", "top", "width", "height"].map(get),
                };
                let area = (x + (l - left) * sx, y + (t - top) * sy, w * sx, h * sy);
                let start = out.len();
                self.vml_shape(item, rels, area, out);
                describe(&mut out[start..], description(attr(item, "alt")));
            }
            return;
        }
        if let Some(image) =
            child(node, "imagedata").or(Some(node).filter(|n| n.has_tag_name_local("image")))
        {
            let target = ["id", "relid", "pict"]
                .iter()
                .find_map(|key| attr(image, key));
            let target = target.and_then(|id| rels.get(id));
            if let Some(file) = target.and_then(|t| self.images.add(self.package, t)) {
                out.push(Placed::new(
                    whole_image(file, width, height),
                    x,
                    y,
                    width,
                    height,
                ));
            } else if target.is_none() {
                out.push(left_out(NO_FILE, (x, y, width, height)));
            }
            return;
        }
        let kind = attr(node, "type").unwrap_or("");
        let kind = kind.rsplit("_t").next().unwrap_or("");
        let side = width.min(height);
        let shape = |name: &str| {
            preset::outline(name, |_| None, width, height).or_else(|| known_shape(name, side))
        };
        let word_art = child(node, "textpath").and_then(|n| attr(n, "string"));
        let mut known = true;
        let own = match node.tag_name().name() {
            "rect" => Shape::Rect,
            "oval" => Shape::Ellipse,
            "roundrect" => {
                let size = attr(node, "arcsize").map(|v| match v.strip_suffix('f') {
                    // In 65536ths.
                    Some(v) => number(Some(v)).map(|v| v / 65536.0),
                    None => number(Some(v.trim_end_matches('%'))).map(|n| {
                        if v.ends_with('%') {
                            n / 100.0
                        } else {
                            n
                        }
                    }),
                });
                Shape::Round(side * size.flatten().unwrap_or(0.2).clamp(0.0, 0.5))
            }
            "line" => {
                let ends = pair(attr(node, "from")).zip(pair(attr(node, "to")));
                let up = ends.is_some_and(|(a, b)| (b.0 - a.0) * (b.1 - a.1) < 0.0);
                let (a, b) = if up { (1.0, 0.0) } else { (0.0, 1.0) };
                Shape::Path(vec![Segment::Move((0.0, a)), Segment::Line((1.0, b))])
            }
            "shape" => match kind {
                "2" => Shape::Round(side / 6.0),
                "3" => Shape::Ellipse,
                "4" => shape("diamond").unwrap_or(Shape::Rect),
                "5" => shape("triangle").unwrap_or(Shape::Rect),
                "6" => shape("rtTriangle").unwrap_or(Shape::Rect),
                "7" => shape("parallelogram").unwrap_or(Shape::Rect),
                "8" => shape("trapezoid").unwrap_or(Shape::Rect),
                "9" => shape("hexagon").unwrap_or(Shape::Rect),
                "10" => shape("octagon").unwrap_or(Shape::Rect),
                "11" => shape("plus").unwrap_or(Shape::Rect),
                "13" => shape("rightArrow").unwrap_or(Shape::Rect),
                "15" => shape("homePlate").unwrap_or(Shape::Rect),
                "32" => shape("line").unwrap_or(Shape::Rect),
                "55" => shape("chevron").unwrap_or(Shape::Rect),
                "66" => shape("leftArrow").unwrap_or(Shape::Rect),
                "67" => shape("downArrow").unwrap_or(Shape::Rect),
                "68" => shape("upArrow").unwrap_or(Shape::Rect),
                kind => {
                    known = matches!(kind, "1" | "202");
                    Shape::Rect
                }
            },
            _ => {
                known = false;
                Shape::Rect
            }
        };
        let is_line = kind == "32" || node.has_tag_name_local("line");
        let mut placed = Placed::new(own, x, y, width, height);
        let mirror = css(node).get("flip").copied().unwrap_or("");
        placed
            .shape
            .flip(mirror.contains('x'), mirror.contains('y'));
        // The frame of a shape whose outline is not read would be wrong.
        if known && word_art.is_none() {
            placed.fill = vml_fill(node).filter(|_| !is_line);
            placed.stroke = vml_stroke(node);
        }
        if let Some(text) = word_art {
            placed.text = self.word_art(node, text, (width, height));
            placed.valign = "horizon";
        }
        if let Some(holder) = child(node, "textbox") {
            if let Some(content) = holder
                .children()
                .find(|n| n.has_tag_name_local("txbxContent"))
            {
                placed.text = self.nested(content, rels);
            }
            let insets: Vec<Option<f64>> = attr(holder, "inset")
                .unwrap_or("")
                .split(',')
                .map(length)
                .take(4)
                .collect();
            let inset = |i: usize, usual: f64| insets.get(i).copied().flatten().unwrap_or(usual);
            placed.inset = [inset(1, 3.6), inset(2, 7.2), inset(3, 3.6), inset(0, 7.2)];
        }
        if is_drawn(&placed) {
            out.push(placed);
        } else if !known {
            out.push(left_out("an old drawing (VML) is left out", area));
        }
    }

    /// Text drawn as a picture: as large as its box.
    fn word_art(&self, node: Node, text: &str, (width, height): (f64, f64)) -> Vec<Block> {
        let rules = child(node, "textpath").map(css).unwrap_or_default();
        let count = text.chars().count().max(1) as f64;
        let size = (height * 0.8).min(width / count / LETTER).clamp(1.0, 500.0);
        let font = rules
            .get("font-family")
            .and_then(|name| font_name(name.trim_matches(['"', '\''])));
        let style = TextStyle {
            size: Some(size),
            font: font.or_else(|| self.text.font.clone()),
            bold: rules.get("font-weight").map(|v| *v == "bold"),
            color: attr(node, "fillcolor").and_then(color),
            ..Default::default()
        };
        vec![Block::Par(Par {
            mark: style.clone(),
            style: crate::office::model::ParStyle {
                align: crate::office::read::align("center"),
                ..Default::default()
            },
            runs: vec![Run::Text(text.to_string(), style)],
            ..Default::default()
        })]
    }
}

fn vml_fill(node: Node) -> Option<Fill> {
    let own = child(node, "fill");
    if is_off(attr(node, "filled")) || own.is_some_and(|n| is_off(attr(n, "on"))) {
        return None;
    }
    let value = attr(node, "fillcolor").or_else(|| own.and_then(|n| attr(n, "color")));
    let mut color = value.map_or(Some("#ffffff".to_string()), color)?;
    let opacity = own
        .and_then(|n| attr(n, "opacity"))
        .and_then(|v| match v.strip_suffix('f') {
            Some(v) => number(Some(v)).map(|v| v / 65536.0),
            None => number(Some(v)),
        });
    if let Some(opacity) = opacity.filter(|v| (0.0..1.0).contains(v)) {
        color.push_str(&format!("{:02x}", (opacity * 255.0) as u8));
    }
    Some(Fill::Color(color))
}

fn vml_stroke(node: Node) -> Stroke {
    let own = child(node, "stroke");
    if is_off(attr(node, "stroked")) || own.is_some_and(|n| is_off(attr(n, "on"))) {
        return None;
    }
    let width = attr(node, "strokeweight").and_then(length).unwrap_or(0.75);
    let color = attr(node, "strokecolor").and_then(color);
    Some((
        width.clamp(0.0, 100.0),
        color.unwrap_or_else(|| "#000000".to_string()),
    ))
}
