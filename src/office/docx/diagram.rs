//! SmartArt: the shapes that Word keeps ready to draw, or else the texts of the
//! diagram.

use std::collections::{HashMap, HashSet};

use roxmltree::Node;

use super::{LocalName, Reader, Rels};
use crate::office::model::{Block, Line, Par, ParStyle, Placed, Run, TextStyle};
use crate::office::read::{align, left_out};
use crate::office::xml::{attr, child, find, font_size, number};

/// Lines read from a diagram without shapes.
const MAX_LINES: usize = 200;

impl Reader<'_> {
    /// Shapes of the diagram that `node` names, in `area`.
    pub(super) fn diagram(
        &mut self,
        node: Node,
        rels: &Rels,
        area: (f64, f64, f64, f64),
        out: &mut Vec<Placed>,
    ) {
        if self.in_diagram {
            return;
        }
        let data = attr(node, "dm").and_then(|id| rels.get(id));
        let xml = data.and_then(|target| self.package.text(target));
        let doc = xml.as_ref().and_then(|xml| self.package.parse(xml).ok());
        let extension = doc.as_ref().and_then(|d| find(d.root(), "dataModelExt"));
        let drawing = extension
            .and_then(|n| rels.get(attr(n, "relId")?))
            .cloned()
            // Files changed by other programs can lose the link, not the name.
            .or_else(|| {
                doc.as_ref()?;
                let name = data?.replace("/data", "/drawing");
                rels.values().find(|target| **target == name).cloned()
            });
        let before = out.len();
        if let Some(target) = &drawing {
            if let Some(xml) = self.package.text(target) {
                let own = super::relations(self.package, target);
                if let Ok(doc) = self.package.parse(&xml) {
                    if let Some(tree) = find(doc.root(), "spTree") {
                        self.in_diagram = true;
                        self.shapes(tree, &own, area, out);
                        self.in_diagram = false;
                    }
                }
            }
        }
        if out.len() > before {
            return;
        }
        let lines = doc.as_ref().map(|d| texts(d.root())).unwrap_or_default();
        if lines.is_empty() {
            out.push(left_out("a SmartArt diagram cannot be read", area));
            return;
        }
        let mut list = left_out(
            "a SmartArt diagram has no drawing in the file: only its texts are kept",
            area,
        );
        // All the lines have to fit.
        let size = (area.3 / lines.len() as f64 / 1.3).clamp(5.0, 12.0);
        for (level, text) in lines {
            let style = TextStyle {
                size: Some(size),
                ..self.text.clone()
            };
            let left = level.min(8) as f64 * size;
            list.text.push(Block::Par(Par {
                style: ParStyle {
                    left: Some(left),
                    ..Default::default()
                },
                mark: style.clone(),
                runs: vec![Run::Text(format!("• {text}"), style)],
                ..Default::default()
            }));
        }
        out.push(list);
    }

    /// Paragraphs of a drawing (`a:p`), which are not those of Word.
    pub(super) fn drawing_text(&mut self, body: Node, color: Option<String>) -> Vec<Block> {
        let base = TextStyle {
            size: Some(18.0),
            color,
            font: self.theme.minor.clone(),
            ..Default::default()
        };
        let mut blocks = Vec::new();
        for node in body.children().filter(|n| n.has_tag_name_local("p")) {
            let properties = child(node, "pPr");
            let get = |key: &str| properties.and_then(|p| attr(p, key));
            let space = |key: &str, size: f64| {
                let node = properties.and_then(|p| child(p, key))?;
                let value = |name| number(child(node, name).and_then(|n| attr(n, "val")));
                let points = value("spcPts").map(|v| v / 100.0);
                points.or(value("spcPct").map(|v| v / 100_000.0 * size))
            };
            let mut style = base.clone();
            let default = properties.and_then(|p| child(p, "defRPr"));
            style.merge(&self.run_look(default));
            let mut par = Par {
                mark: style.clone(),
                ..Default::default()
            };
            par.mark.merge(&self.run_look(child(node, "endParaRPr")));
            let bullet = properties.and_then(|p| attr(child(p, "buChar")?, "char"));
            for part in node.children().filter(Node::is_element) {
                let mut look = style.clone();
                look.merge(&self.run_look(child(part, "rPr")));
                match part.tag_name().name() {
                    "r" | "fld" => {
                        let text = child(part, "t").and_then(|n| n.text()).unwrap_or("");
                        if let (Some(bullet), true) = (bullet, par.runs.is_empty()) {
                            let font = properties.and_then(|p| child(p, "buFont"));
                            let font = font.and_then(|n| attr(n, "typeface"));
                            let bullet = crate::office::lists::bullet(bullet, font);
                            par.runs.push(Run::Text(format!("{bullet} "), look.clone()));
                        }
                        par.runs.push(Run::Text(text.to_string(), look));
                    }
                    "br" => par.runs.push(Run::Break),
                    _ => {}
                }
            }
            let size = par.runs.iter().find_map(|r| match r {
                Run::Text(_, look) => look.size,
                _ => None,
            });
            let size = size.or(par.mark.size).unwrap_or(18.0);
            let line = path_of(properties, "lnSpc");
            par.style = ParStyle {
                align: match get("algn") {
                    Some("ctr") => align("center"),
                    Some("r") => align("right"),
                    _ => None,
                },
                above: space("spcBef", size),
                below: space("spcAft", size),
                left: number(get("marL")).map(|v| v / super::EMU),
                line: line.map(|(name, value)| match name {
                    "spcPct" => Line::Times((value / 100_000.0).clamp(0.5, 5.0)),
                    _ => Line::Exact(value / 100.0),
                }),
                ..Default::default()
            };
            blocks.push(Block::Par(par));
        }
        // The first and last spaces are not shown.
        if let Some(Block::Par(first)) = blocks.first_mut() {
            first.style.above = None;
        }
        if let Some(Block::Par(last)) = blocks.last_mut() {
            last.style.below = None;
        }
        let written = |b: &Block| matches!(b, Block::Par(p) if !p.runs.is_empty());
        if blocks.iter().any(written) {
            blocks
        } else {
            Vec::new()
        }
    }

    fn run_look(&self, node: Option<Node>) -> TextStyle {
        let Some(node) = node else {
            return TextStyle::default();
        };
        let flag = |key| attr(node, key).map(|v| v == "1" || v == "true");
        TextStyle {
            font: child(node, "latin")
                .and_then(|n| attr(n, "typeface"))
                .and_then(|name| self.theme.typeface(name)),
            size: number(attr(node, "sz")).and_then(|v| font_size(v / 100.0)),
            color: child(node, "solidFill").and_then(|n| self.theme.color(n)),
            bold: flag("b"),
            italic: flag("i"),
            underline: attr(node, "u").map(|v| v != "none"),
            caps: attr(node, "cap").map(|v| v == "all"),
            ..Default::default()
        }
    }
}

/// Kind and value of the space between the lines.
fn path_of<'a>(properties: Option<Node<'a, '_>>, name: &str) -> Option<(&'a str, f64)> {
    let node = child(properties?, name)?.first_element_child()?;
    Some((node.tag_name().name(), number(attr(node, "val"))?))
}

/// Texts of the data of a diagram, each with its level, in their order.
fn texts(root: Node) -> Vec<(usize, String)> {
    let Some(model) = find(root, "dataModel") else {
        return Vec::new();
    };
    let list = |name: &str| child(model, name).into_iter().flat_map(|n| n.children());
    let mut points: HashMap<&str, String> = HashMap::new();
    let mut start = Vec::new();
    for point in list("ptLst").filter(|n| n.has_tag_name_local("pt")) {
        let Some(id) = attr(point, "modelId") else {
            continue;
        };
        match attr(point, "type") {
            None | Some("node" | "asst") => {}
            Some("doc") => start.push(id),
            _ => continue,
        }
        let parts = child(point, "t").into_iter().flat_map(|t| t.descendants());
        let parts = parts.filter(|n| n.has_tag_name_local("t"));
        let text: String = parts.filter_map(|n| n.text()).collect();
        points.insert(id, text.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    let mut links: HashMap<&str, Vec<(f64, &str)>> = HashMap::new();
    for link in list("cxnLst").filter(|n| n.has_tag_name_local("cxn")) {
        if !matches!(attr(link, "type"), None | Some("parOf")) {
            continue;
        }
        if let (Some(from), Some(to)) = (attr(link, "srcId"), attr(link, "destId")) {
            let order = number(attr(link, "srcOrd")).unwrap_or(0.0);
            links.entry(from).or_default().push((order, to));
        }
    }
    links
        .values_mut()
        .for_each(|to| to.sort_by(|a, b| a.0.total_cmp(&b.0)));
    let mut out = Vec::new();
    // A damaged file can have links that go round.
    let mut seen = HashSet::new();
    let mut stack: Vec<(usize, &str)> = start.into_iter().map(|id| (0, id)).collect();
    while let Some((level, id)) = stack.pop() {
        if !seen.insert(id) || out.len() == MAX_LINES {
            continue;
        }
        if let Some(text) = points.get(id).filter(|t| !t.is_empty()) {
            out.push((level.max(1) - 1, text.clone()));
        }
        let next = links.get(id).into_iter().flatten().rev();
        stack.extend(next.map(|(_, to)| (level + 1, *to)));
    }
    out
}
