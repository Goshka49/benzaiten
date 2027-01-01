//! Reads LibreOffice documents (.odt, .ott).

use std::collections::HashMap;

use anyhow::{bail, Result};
use roxmltree::{Document, Node};

use super::chart::{self, chart_image};
use super::fields::{property, KNOWN};
use super::formula;
use super::images::Images;
use super::lists::{
    bullet, label, number as list_number, symbols, Choice, Level, List, Mark, MAX_LEVELS,
};
use super::model::{
    height, plain, Align, Block, Cell, Fill, Heading, Item, Line, Lost, Model, Page, Par, ParStyle,
    Placed, Point, Role, Run, Section, Segment, Shape, Stroke, Table, TableStyle, TextStyle,
};
use super::package::{Package, MAX_COLUMNS, MAX_NAME, MAX_NESTED, MAX_NODES, MAX_STOPS, MAX_TABS};
use super::preset;
use super::read::{
    align, chain, describe, description, has_look, is_drawn, known_shape, left_out, line,
    style_work, table_look, unknown_text, valign, whole_image, Inline, MAX_VALUE, NUMBER_FORMAT,
};
use super::xml::{attr, child, find, font_name, font_size, hex, language, length, number, path};

fn percent(value: &str) -> Option<f64> {
    Some(number(value.trim().strip_suffix('%'))? / 100.0)
}

/// Where a style is defined. Automatic styles of the text and of the headers
/// can have the same names.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Scope {
    Common,
    /// Automatic styles of styles.xml: headers and footers.
    Pages,
    /// Automatic styles of content.xml.
    Content,
}

type Props = HashMap<String, String>;

/// Longest outline of a shape, in characters.
const MAX_PATH: usize = 1 << 20;

#[derive(Default, Clone)]
struct Style {
    name: String,
    parent: Option<String>,
    text: TextStyle,
    /// Font size relative to the parent style.
    scale: Option<f64>,
    par: ParStyle,
    break_after: bool,
    /// No space between paragraphs of this style.
    contextual: Option<bool>,
    /// Properties of tables, cells, columns and drawings.
    props: Props,
    master: Option<String>,
    list: Option<String>,
    level: Option<usize>,
    /// Number of the page that starts with this style.
    page_number: Option<usize>,
}

#[derive(Default)]
struct Layout {
    page: Page,
    /// The margins of its page were turned with it.
    landscape: bool,
    /// Smallest height of the header and footer, with their distance to the
    /// text, then that distance alone.
    header: (f64, f64),
    footer: (f64, f64),
    /// Color or image behind the pages.
    color: Option<String>,
    image: Option<String>,
    lost: Lost,
}

struct Reader<'p, 'd, 'i> {
    package: &'p mut Package,
    images: Images,
    fonts: HashMap<String, String>,
    styles: HashMap<(Scope, String, String), Style>,
    scope: Scope,
    layouts: HashMap<String, Layout>,
    masters: HashMap<String, Node<'d, 'i>>,
    gradients: HashMap<String, Fill>,
    list_styles: HashMap<(Scope, String), Node<'d, 'i>>,
    /// Lists of the body, each with the style of its paragraphs.
    lists: Choice<(String, String)>,
    fill_images: HashMap<String, String>,
    watermark: Option<String>,
    /// First table of the body: its look is the one of the template.
    table: Option<TableStyle>,
    in_body: bool,
    page: Page,
    /// Style of the paragraphs of a shape that name none.
    shape_text: Option<String>,
    sections: Vec<Section>,
    /// Master page that follows the current one at the next page break.
    next: Option<String>,
    /// Language of the numbers of the charts.
    lang: String,
    /// Styles of the lists being read, the item that starts, and the number of
    /// lists so far.
    open_lists: Vec<String>,
    item: Option<Item>,
    list_count: usize,
    /// Elements at a fixed place, found in a cell or a shape.
    fixed: Vec<Block>,
    /// Tables and shapes that hold what is being read.
    depth: usize,
    /// From the text of the page to the cell being read.
    cell_left: f64,
    /// Texts of the notes of the last element, then of the current page.
    new_notes: Vec<Block>,
    page_notes: Vec<Block>,
    /// Texts of the controls that give a setting.
    values: Vec<(String, String)>,
}

pub fn read(package: &mut Package) -> Result<Model> {
    let (content_xml, styles_xml) = (package.text("content.xml"), package.text("styles.xml"));
    if content_xml.is_none() && styles_xml.is_none() {
        bail!("the main document is missing");
    }
    // Some templates only hold styles.
    let content_xml = content_xml.unwrap_or_else(|| "<content/>".to_string());
    let styles_xml = styles_xml.unwrap_or_else(|| "<styles/>".to_string());
    let content = package.parse(&content_xml)?;
    let styles = package.parse(&styles_xml)?;

    let mut model = Model::default();
    read_properties(package, &mut model);
    if let Some(xml) = package.text("settings.xml") {
        model.adds_spaces = package
            .parse(&xml)?
            .descendants()
            .any(|n| attr(n, "name") == Some("AddParaTableSpacing") && n.text() == Some("true"));
    }
    let mut reader = Reader {
        package,
        images: Images::default(),
        fonts: HashMap::new(),
        styles: HashMap::new(),
        scope: Scope::Pages,
        layouts: HashMap::new(),
        masters: HashMap::new(),
        gradients: HashMap::new(),
        list_styles: HashMap::new(),
        lists: Choice::default(),
        fill_images: HashMap::new(),
        watermark: None,
        table: None,
        in_body: false,
        page: Page::default(),
        shape_text: None,
        sections: Vec::new(),
        next: None,
        lang: String::new(),
        open_lists: Vec::new(),
        item: None,
        list_count: 0,
        fixed: Vec::new(),
        depth: 0,
        cell_left: 0.0,
        new_notes: Vec::new(),
        page_notes: Vec::new(),
        values: Vec::new(),
    };
    let fonts = reader.read_fonts(&[&styles, &content]);
    for (doc, scope) in [(&styles, Scope::Pages), (&content, Scope::Content)] {
        reader.read_styles(doc, scope);
    }
    reader.read_layouts(&styles);
    let locale = styles
        .descendants()
        .find(|n| is(*n, "default-style") && attr(*n, "family") == Some("paragraph"))
        .and_then(|n| child(n, "text-properties"));
    if let Some(node) = locale {
        let known = |key| attr(node, key).filter(|v| !matches!(*v, "none" | "zxx"));
        let lang = known("language").map(|lang| match known("country") {
            Some(country) => format!("{lang}-{country}"),
            None => lang.to_string(),
        });
        model.lang = lang.as_deref().and_then(language);
        reader.lang = model.lang.clone().unwrap_or_default();
    }

    let body = path(content.root_element(), &["body", "text"]);
    let first = if reader.masters.contains_key("Standard") {
        "Standard".to_string()
    } else {
        reader.masters.keys().min().cloned().unwrap_or_default()
    };
    reader.open_section(&first);
    reader.in_body = true;
    reader.scope = Scope::Content;
    for node in body
        .into_iter()
        .flat_map(|b| b.children())
        .filter(Node::is_element)
    {
        reader.body(node);
    }
    reader.end_page();

    reader.scope = Scope::Common;
    (model.text, model.par) = reader.style("paragraph", "Standard");
    for level in 1..=6 {
        let id = format!("Heading_20_{level}");
        if reader.get("paragraph", &id).is_none() {
            break;
        }
        let (text, par) = reader.style("paragraph", &id);
        model.headings.push(Heading { text, par });
    }
    if reader.get("paragraph", "Title").is_some() {
        let (text, par) = reader.style("paragraph", "Title");
        model.title_style = Some(Heading { text, par });
    }
    model.numbering = reader.heading_numbering(&styles);
    model.lists = reader.lists(model.adds_spaces);
    let mut sections = std::mem::take(&mut reader.sections);
    let mut left = MAX_NODES;
    label(&mut sections, |list| {
        left = left.checked_sub(reader.list_style(list)?.descendants().len())?;
        Some(reader.list(list, "Standard", false)?.levels)
    });
    model.table = reader.table.take().unwrap_or_default();
    model.sections = sections;
    model.values = std::mem::take(&mut reader.values);
    model.watermark = reader.watermark.take();
    model.files = std::mem::take(&mut reader.images.files);
    model.files.extend(fonts);
    model.warnings = std::mem::take(&mut reader.images.warnings);
    Ok(model)
}

fn is(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

/// Note about an object that only LibreOffice can show.
const NO_IMAGE: &str = "an embedded object cannot be read: put an image of it in the model";

fn is_drawing(node: Node) -> bool {
    matches!(
        node.tag_name().name(),
        "frame"
            | "rect"
            | "custom-shape"
            | "ellipse"
            | "circle"
            | "line"
            | "polygon"
            | "polyline"
            | "path"
            | "g"
            | "caption"
            | "connector"
            | "measure"
            | "regular-polygon"
            | "scene"
            | "control"
            | "page-thumbnail"
    )
}

/// Section that the document does not show.
fn is_hidden(node: Node) -> bool {
    is(node, "section")
        && (attr(node, "display") == Some("none") || attr(node, "is-hidden") == Some("true"))
}

fn read_properties(package: &mut Package, model: &mut Model) {
    let Some(xml) = package.text("meta.xml") else {
        return;
    };
    let Ok(doc) = package.parse(&xml) else {
        package.leave_out("meta.xml");
        return;
    };
    let text = |node: Option<Node>| {
        let text = node?.text()?.trim().to_string();
        (!text.is_empty()).then_some(text)
    };
    let get = |key: &str| text(find(doc.root(), key));
    model.title = get("title");
    model.author = get("initial-creator").or_else(|| get("creator"));
    model.organization = text(doc.descendants().find(|n| {
        is(*n, "user-defined")
            && attr(*n, "name").and_then(property).as_deref() == Some("organization")
    }));
}

/// Description of a drawing.
fn alt_of(node: Node) -> Option<String> {
    let text = |name: &str| description(child(node, name)?.text());
    text("desc").or_else(|| text("title"))
}

/// Where a style is defined. `automatic` is the place of the automatic ones.
fn scope_of(node: Node, automatic: Scope) -> Scope {
    if node.ancestors().any(|n| is(n, "automatic-styles")) {
        automatic
    } else {
        Scope::Common
    }
}

/// `0.5pt solid #000000`.
fn border(value: Option<&String>) -> Stroke {
    let value = value?;
    if value == "none" || value == "hidden" {
        return None;
    }
    let width = value.split_whitespace().find_map(length).unwrap_or(0.5);
    line(width, value.split_whitespace().find_map(hex))
}

/// Border of one side, or the one written for all sides.
fn side_border(props: &Props, side: &str) -> Stroke {
    border(
        props
            .get(&format!("border-{side}"))
            .or_else(|| props.get("border")),
    )
}

/// Top, right, bottom, left.
fn padding(props: &Props) -> [f64; 4] {
    ["top", "right", "bottom", "left"].map(|side| {
        props
            .get(&format!("padding-{side}"))
            .or_else(|| props.get("padding"))
            .and_then(|v| length(v))
            .unwrap_or(0.0)
    })
}

fn props(node: Node) -> Props {
    node.attributes()
        // The useful ones are lengths, colors and names.
        .filter(|a| a.value().len() <= 1000)
        .map(|a| (a.name().to_string(), a.value().to_string()))
        .collect()
}

fn par_style(node: Option<Node>) -> ParStyle {
    let mut style = ParStyle::default();
    let Some(node) = node else { return style };
    let p = props(node);
    let get = |key: &str| p.get(key).or_else(|| p.get("margin"));
    style.align = p.get("text-align").and_then(|v| align(v));
    style.above = get("margin-top").and_then(|v| length(v));
    style.below = get("margin-bottom").and_then(|v| length(v));
    style.left = get("margin-left").and_then(|v| length(v));
    style.right = get("margin-right").and_then(|v| length(v));
    style.line = match p.get("line-height") {
        Some(v) => percent(v).map(Line::Times).or(length(v).map(Line::Exact)),
        None => p
            .get("line-height-at-least")
            .and_then(|v| length(v))
            .map(Line::Exact),
    };
    style.fill = p.get("background-color").and_then(|v| hex(v));
    style.rule_above = side_border(&p, "top");
    style.rule_below = side_border(&p, "bottom");
    let [top, _, bottom, _] = padding(&p);
    style.gap_above = style.rule_above.is_some().then_some(top);
    style.gap_below = style.rule_below.is_some().then_some(bottom);
    style.page_break = p.get("break-before").map(|v| v == "page");
    if let Some(tabs) = child(node, "tab-stops") {
        style.tabs = tabs
            .children()
            .filter_map(|t| {
                let kind = attr(t, "type").and_then(align).unwrap_or(Align::Left);
                Some((length(attr(t, "position")?)?, kind))
            })
            .take(MAX_TABS)
            .collect();
    }
    style
}

/// Page layout, always as a portrait page. Its header and footer are not in the
/// margins yet.
fn read_layout(node: Node) -> Layout {
    let properties = child(node, "page-layout-properties");
    let p = properties.map(props).unwrap_or_default();
    let get = |key: &str| p.get(key).and_then(|v| length(v));
    let side = |key: &str| get(key).or_else(|| get("margin")).unwrap_or(56.7);
    let mut width = get("page-width").unwrap_or(595.3);
    let mut height = get("page-height").unwrap_or(841.9);
    let mut margins = ["margin-top", "margin-right", "margin-bottom", "margin-left"].map(side);
    // The borders are between the margins and the text.
    let inside = ["top", "right", "bottom", "left"]
        .map(|side| side_border(&p, side).map_or(0.0, |(width, _)| width));
    for (margin, more) in margins.iter_mut().zip(inside.iter().zip(padding(&p))) {
        *margin += more.0 + more.1;
    }
    let (header, footer) = (margins[0], margins[2]);
    let landscape = width > height;
    if landscape {
        (width, height) = (height, width);
        margins.rotate_right(1);
    }
    let band = |name: &str, spacing: &str| {
        let p = path(node, &[name, "header-footer-properties"]).map(props)?;
        let get = |key: &str| p.get(key).and_then(|v| length(v)).unwrap_or(0.0);
        // Dynamic spacing shrinks as the content grows.
        let dynamic = p.get("dynamic-spacing").is_some_and(|v| v == "true");
        let spacing = if dynamic { 0.0 } else { get(spacing) };
        Some((get("min-height").max(get("height")), spacing))
    };
    Layout {
        page: Page {
            width,
            height,
            margins,
            header,
            footer,
        },
        landscape,
        header: band("header-style", "margin-bottom").unwrap_or_default(),
        footer: band("footer-style", "margin-top").unwrap_or_default(),
        color: p.get("background-color").and_then(|v| hex(v)),
        image: properties
            .and_then(|n| child(n, "background-image"))
            .and_then(|n| attr(n, "href"))
            .map(str::to_string),
        lost: Lost {
            borders: ["top", "right", "bottom", "left"]
                .iter()
                .any(|side| side_border(&p, side).is_some()),
            columns: properties
                .and_then(|n| child(n, "columns"))
                .and_then(|n| number(attr(n, "column-count")))
                .is_some_and(|count| count > 1.0),
            number_format: p.get("num-format").is_some_and(|f| is_format(f)),
            number_start: false,
        },
    }
}

/// Format of numbers other than `1, 2, 3`.
fn is_format(value: &str) -> bool {
    !matches!(value, "1" | "")
}

impl<'d, 'i> Reader<'_, 'd, 'i> {
    /// Reads the font names, and returns the fonts embedded in the file.
    fn read_fonts(&mut self, docs: &[&Document]) -> Vec<(String, Vec<u8>)> {
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for doc in docs {
            for node in doc.descendants().filter(|n| is(*n, "font-face")) {
                let Some(name) = attr(node, "name") else {
                    continue;
                };
                let family = attr(node, "font-family").unwrap_or(name);
                let family = family
                    .split(',')
                    .next()
                    .unwrap_or(family)
                    .trim_matches(['\'', '"', ' ']);
                if let Some(family) = font_name(family) {
                    self.fonts.insert(name.to_string(), family);
                }
                let uris = node.descendants().filter(|n| is(*n, "font-face-uri"));
                for target in uris.filter_map(|n| attr(n, "href")) {
                    let Some(name) = font_file(target) else {
                        continue;
                    };
                    if files.iter().any(|(n, _)| *n == name) {
                        continue;
                    }
                    if let Some(data) = self.package.bytes(target) {
                        files.push((name, data));
                    }
                }
            }
        }
        files
    }

    fn text_style(&self, node: Option<Node>) -> TextStyle {
        let Some(node) = node else {
            return TextStyle::default();
        };
        let get = |key: &str| attr(node, key);
        TextStyle {
            font: get("font-name")
                .and_then(|name| self.fonts.get(name).cloned().or_else(|| font_name(name)))
                .or_else(|| font_name(get("font-family")?.trim_matches(['\'', '"']))),
            size: get("font-size").and_then(length).and_then(font_size),
            color: get("color").and_then(hex),
            bold: get("font-weight")
                .map(|v| v == "bold" || number(Some(v)).is_some_and(|w| w >= 600.0)),
            italic: get("font-style").map(|v| v != "normal"),
            underline: get("text-underline-style").map(|v| v != "none"),
            caps: get("text-transform").map(|v| v == "uppercase"),
            small_caps: get("font-variant").map(|v| v == "small-caps"),
            hidden: get("display").map(|v| v == "none"),
        }
    }

    fn read_styles(&mut self, doc: &'d Document<'i>, automatic: Scope) {
        for node in doc.descendants().filter(Node::is_element) {
            match node.tag_name().name() {
                "style" | "default-style" => {
                    let default = is(node, "default-style");
                    let name = if default {
                        ""
                    } else {
                        attr(node, "name").unwrap_or("")
                    };
                    let family = attr(node, "family").unwrap_or("");
                    let scope = scope_of(node, automatic);
                    let text = child(node, "text-properties");
                    let par = child(node, "paragraph-properties");
                    let mut all = Props::new();
                    for n in node.children().filter(Node::is_element) {
                        if !is(n, "text-properties") && !is(n, "paragraph-properties") {
                            all.extend(props(n));
                        }
                    }
                    let own =
                        |key| attr(node, key).filter(|v| !v.is_empty() && v.len() <= MAX_NAME);
                    let style = Style {
                        name: name.to_string(),
                        parent: own("parent-style-name").map(str::to_string),
                        text: self.text_style(text),
                        scale: text.and_then(|n| attr(n, "font-size")).and_then(percent),
                        par: par_style(par),
                        contextual: par
                            .and_then(|n| attr(n, "contextual-spacing"))
                            .map(|v| v == "true"),
                        break_after: par.and_then(|n| attr(n, "break-after")) == Some("page"),
                        props: all,
                        master: own("master-page-name").map(str::to_string),
                        list: own("list-style-name").map(str::to_string),
                        level: own("default-outline-level").and_then(|v| v.parse().ok()),
                        page_number: (node.children())
                            .find_map(|n| attr(n, "page-number"))
                            .and_then(|v| v.parse().ok()),
                    };
                    self.styles
                        .insert((scope, family.to_string(), name.to_string()), style);
                }
                "list-style" => {
                    if let Some(name) = attr(node, "name") {
                        let key = (scope_of(node, automatic), name.to_string());
                        self.list_styles.insert(key, node);
                    }
                }
                "gradient" => {
                    if let Some((name, fill)) = gradient(node) {
                        self.gradients.insert(name, fill);
                    }
                }
                "fill-image" => {
                    if let (Some(name), Some(target)) = (attr(node, "name"), attr(node, "href")) {
                        self.fill_images.insert(name.into(), target.into());
                    }
                }
                _ => {}
            }
        }
    }

    fn read_layouts(&mut self, doc: &'d Document<'i>) {
        for node in doc.descendants() {
            let Some(name) = attr(node, "name") else {
                continue;
            };
            if is(node, "page-layout") {
                self.layouts.insert(name.to_string(), read_layout(node));
            } else if is(node, "master-page") {
                self.masters.insert(name.to_string(), node);
            }
        }
    }

    fn get(&self, family: &str, name: &str) -> Option<&Style> {
        let key = |scope| (scope, family.to_string(), name.to_string());
        self.styles
            .get(&key(self.scope))
            .or_else(|| self.styles.get(&key(Scope::Common)))
    }

    /// Style and its parents, nearest first, then the default of the family.
    fn chain(&self, family: &str, name: &str) -> Vec<&Style> {
        let mut chain = chain(self.get(family, name), |s| {
            self.get(family, s.parent.as_deref()?)
        });
        let default = (Scope::Common, family.to_string(), String::new());
        chain.extend(self.styles.get(&default));
        chain
    }

    /// Counts the work to resolve a style. False once the file is refused.
    fn count_style(&mut self, family: &str, name: &str) -> bool {
        let work = |s: &&Style| {
            let names = s.parent.iter().chain(&s.master).chain(&s.list);
            style_work(&s.par, names.chain(s.props.keys()).chain(s.props.values()))
        };
        let work: usize = self.chain(family, name).iter().map(work).sum();
        self.package.count(work / 4)
    }

    /// Full look of a paragraph style, or of a text style when `family` is
    /// `text`.
    fn style(&self, family: &str, name: &str) -> (TextStyle, ParStyle) {
        let mut text = TextStyle {
            size: (family == "paragraph").then_some(12.0),
            ..Default::default()
        };
        let mut par = ParStyle::default();
        for style in self.chain(family, name).iter().rev() {
            text.merge(&style.text);
            if let (Some(size), Some(scale)) = (text.size, style.scale) {
                text.size = font_size(size * scale).or(text.size);
            }
            par.merge(&style.par);
        }
        (text, par)
    }

    fn props(&mut self, family: &str, name: Option<&str>) -> Props {
        let (mut out, name) = (Props::new(), name.unwrap_or(""));
        if self.package.refused.is_some() || !self.count_style(family, name) {
            return out;
        }
        for style in self.chain(family, name).iter().rev() {
            out.extend(style.props.clone());
        }
        out
    }

    fn role(&self, node: Node, name: &str) -> Role {
        for style in self.chain("paragraph", name) {
            let name = style.name.as_str();
            match name {
                "Title" => return Role::Title,
                "Subtitle" => return Role::Subtitle,
                _ => {}
            }
            if name.starts_with("Contents_20_") {
                return Role::Contents;
            }
            let level = name
                .strip_prefix("Heading_20_")
                .and_then(|v| v.parse().ok())
                .or(style.level);
            if let Some(level @ 1..) = level {
                return Role::Heading(level - 1);
            }
        }
        match attr(node, "outline-level").and_then(|v| v.parse::<usize>().ok()) {
            Some(level @ 1..) if is(node, "h") => Role::Heading(level - 1),
            _ => Role::Text,
        }
    }

    /// Typst pattern of the numbering attached to headings.
    fn heading_numbering(&self, doc: &Document) -> Option<String> {
        let list = self
            .chain("paragraph", "Heading_20_1")
            .iter()
            .find_map(|s| s.list.clone());
        let list = doc
            .descendants()
            .find(|n| match &list {
                Some(name) => is(*n, "list-style") && attr(*n, "name") == Some(name),
                None => false,
            })
            .or_else(|| find(doc.root(), "outline-style"))?;
        let level = |i: &str| list.children().find(|n| attr(*n, "level") == Some(i));
        let format = |i: &str| {
            level(i)
                .and_then(|n| attr(n, "num-format"))
                .filter(|f| matches!(*f, "1" | "a" | "A" | "i" | "I"))
        };
        let first = format("1")?;
        let node = level("2").filter(|n| {
            format("2").is_some() && number(attr(*n, "display-levels")).unwrap_or(1.0) >= 2.0
        });
        let (node, numbers) = match (node, format("2")) {
            (Some(node), Some(second)) => (node, format!("{first}.{second}")),
            _ => (level("1")?, first.to_string()),
        };
        let part = |key| attr(node, key).unwrap_or("").trim().to_string();
        let (prefix, suffix) = (part("num-prefix"), part("num-suffix"));
        // Letters around the numbers would be read as counters.
        if format!("{prefix}{suffix}")
            .chars()
            .any(char::is_alphanumeric)
        {
            return None;
        }
        Some(format!("{prefix}{numbers}{suffix}"))
    }

    /// Bullets and numbers of the usual list styles, or else of the lists of
    /// the body.
    fn lists(&self, adds_spaces: bool) -> [Option<List>; 2] {
        let styled = |names: [&str; 2]| {
            names.iter().find_map(|name| {
                let list = self.style_list(name)?;
                self.list(&list, name, adds_spaces)
            })
        };
        let bullets = styled(["List_20_Bullet", "List_20_1"]);
        let numbers = styled(["List_20_Number", "Numbering_20_1"]);
        // Lists can share a definition, which is read again for each one.
        let mut left = MAX_NODES;
        self.lists.finish([bullets, numbers], |(list, style)| {
            left = left.checked_sub(self.list_style(list)?.descendants().len())?;
            self.list(list, style, adds_spaces)
        })
    }

    /// List that a paragraph style gives.
    fn style_list(&self, style: &str) -> Option<String> {
        self.chain("paragraph", style)
            .iter()
            .find_map(|s| s.list.clone())
    }

    fn list_style(&self, name: &str) -> Option<Node<'d, 'i>> {
        let get = |scope| self.list_styles.get(&(scope, name.to_string()));
        get(Scope::Content).or_else(|| get(Scope::Common)).copied()
    }

    fn list(&self, name: &str, style: &str, adds_spaces: bool) -> Option<List> {
        let node = self.list_style(name)?;
        let levels: Vec<Level> = (0..MAX_LEVELS)
            .map_while(|level| self.level(node, level))
            .collect();
        if levels.is_empty() {
            return None;
        }
        let contextual = self
            .chain("paragraph", style)
            .iter()
            .find_map(|s| s.contextual);
        let (_, par) = self.style("paragraph", style);
        let spacing = match contextual {
            Some(true) => 0.0,
            _ => par.between(adds_spaces),
        };
        Some(List {
            levels,
            spacing: Some(spacing),
        })
    }

    /// Level of a list style, from 0. `None` when it shows nothing.
    fn level(&self, list: Node, level: usize) -> Option<Level> {
        let find = |level: usize| {
            let number = (level + 1).to_string();
            let mut levels = list.children();
            levels.find(|n| attr(*n, "level") == Some(number.as_str()))
        };
        let node = find(level)?;
        let mut text = match attr(node, "style-name") {
            Some(name) => self.style("text", name).0,
            None => TextStyle::default(),
        };
        text.merge(&self.text_style(child(node, "text-properties")));
        let counter = |level: usize| {
            let format = find(level).and_then(|n| attr(n, "num-format"));
            ["1", "a", "A", "i", "I"]
                .into_iter()
                .find(|known| format == Some(known))
                .unwrap_or("1")
        };
        let mark = match node.tag_name().name() {
            // An image: the usual bullet replaces it.
            "list-level-style-image" => Mark::Bullet("•".to_string()),
            "list-level-style-bullet" => {
                Mark::Bullet(bullet(attr(node, "bullet-char")?, text.font.as_deref()))
            }
            _ => {
                attr(node, "num-format").filter(|f| !f.is_empty())?;
                let shown = number(attr(node, "display-levels")).unwrap_or(1.0) as usize;
                let first = (level + 1).saturating_sub(shown.max(1));
                let numbers: Vec<String> = (first..=level).map(|i| format!("%{}", i + 1)).collect();
                let part = |key| attr(node, key).unwrap_or("");
                let (prefix, suffix) = (part("num-prefix"), part("num-suffix"));
                let shown = format!("{prefix}{}{suffix}", numbers.join("."));
                list_number(&shown, level, counter)
            }
        };
        if mark == Mark::Bullet(String::new()) {
            return None;
        }
        let place = child(node, "list-level-properties");
        let get = |node: Option<Node>, key: &str| node.and_then(|n| attr(n, key)).and_then(length);
        let label = place.and_then(|n| child(n, "list-level-label-alignment"));
        let (left, hanging) = match label {
            Some(_) => (
                get(label, "margin-left").unwrap_or(0.0),
                -get(label, "text-indent").unwrap_or(0.0),
            ),
            None => {
                let hanging = get(place, "min-label-width").unwrap_or(0.0);
                let before = get(place, "space-before").unwrap_or(0.0);
                (before + hanging, hanging)
            }
        };
        Some(Level {
            mark,
            text,
            left,
            hanging,
        })
    }

    /// Reads the parts of a list, or of another holder, with `read`.
    fn inside(&mut self, node: Node, mut read: impl FnMut(&mut Self, Node)) {
        let is_list = is(node, "list");
        if is_list {
            let own = attr(node, "style-name").map(str::to_string);
            let name = own.or_else(|| self.open_lists.last().cloned());
            let name = name.or_else(|| {
                // The style of its first text can bring the list.
                let first = node.descendants().find(|n| is(*n, "p"))?;
                self.style_list(attr(first, "style-name")?)
            });
            if self.open_lists.is_empty() && attr(node, "continue-numbering") != Some("true") {
                self.list_count += 1;
            }
            self.open_lists.push(name.unwrap_or_default());
        }
        self.item = match self.open_lists.last() {
            Some(list) if is(node, "list-item") => Some(Item {
                list: list.clone(),
                start: self.list_count,
                level: (self.open_lists.len() - 1).min(MAX_LEVELS - 1),
            }),
            _ => None,
        };
        for n in node.children().filter(Node::is_element) {
            read(self, n);
        }
        self.item = None;
        if is_list {
            self.open_lists.pop();
        }
    }

    /// Counts the items of a list of the body, with those of the lists inside.
    fn count_list(&mut self, node: Node) {
        let first = node.descendants().find(|n| is(*n, "p") || is(*n, "h"));
        let Some(first) = first.filter(|n| is(*n, "p")) else {
            return;
        };
        let style = attr(first, "style-name").unwrap_or("Standard").to_string();
        let own = attr(node, "style-name").map(str::to_string);
        if let Some(list) = own.or_else(|| self.style_list(&style)) {
            let items = node.descendants().filter(|n| is(*n, "list-item")).count();
            self.lists.count((list, style), items);
        }
    }

    /// Starts a section that uses a master page.
    fn open_section(&mut self, master: &str) {
        let mut section = Section {
            valign: "top",
            ..Default::default()
        };
        self.next = None;
        // The header and footer are read again for each section.
        let node = self.masters.get(master).copied();
        let node = node.filter(|n| self.package.count(n.descendants().count()));
        let Some(node) = node else {
            section.page = Layout::default().page;
            if section.page.width == 0.0 {
                section.page = Page {
                    width: 595.3,
                    height: 841.9,
                    margins: [56.7; 4],
                    header: 56.7,
                    footer: 56.7,
                };
            }
            self.page = section.page.clone();
            self.sections.push(section);
            return;
        };
        self.next = attr(node, "next-style-name")
            .filter(|next| *next != master && self.masters.contains_key(*next))
            .map(str::to_string);
        let layout = attr(node, "page-layout-name").unwrap_or("");
        let lost = self.layouts.get(layout).map(|l| l.lost.clone());
        section.lost = lost.unwrap_or_default();
        let landscape = self.layouts.get(layout).is_some_and(|l| l.landscape);
        let (mut page, header, footer, color, image) = match self.layouts.get(layout) {
            Some(l) => (
                l.page.clone(),
                l.header,
                l.footer,
                l.color.clone(),
                l.image.clone(),
            ),
            None => (read_layout(node).page, (0.0, 0.0), (0.0, 0.0), None, None),
        };
        let part = |name: &str| child(node, name).filter(|n| attr(*n, "display") != Some("false"));
        // The room of the header is needed to place its elements.
        let room =
            |blocks: &[Block], (least, spacing): (f64, f64)| least.max(height(blocks) + spacing);
        let (scope, in_body) = (self.scope, self.in_body);
        (self.scope, self.in_body) = (Scope::Pages, false);
        let bands = |reader: &mut Self, page: &Page, suffix: &str| {
            reader.page = page.clone();
            ["header", "footer"].map(|name| {
                part(&format!("{name}{suffix}")).map(|n| {
                    let mut blocks = reader.band(n);
                    blocks.append(&mut reader.fixed);
                    blocks
                })
            })
        };
        let mut read = bands(self, &page, "");
        for (blocks, band, side) in [(&read[0], header, 0), (&read[1], footer, 2)] {
            if let Some(blocks) = blocks {
                // The top of a landscape page is on the right of a portrait one.
                let side = if landscape { side + 1 } else { side };
                page.margins[side] += room(blocks, band);
            }
        }
        if read.iter().any(Option::is_some) {
            read = bands(self, &page, "");
        }
        let first = bands(self, &page, "-first");
        let left = bands(self, &page, "-left");
        (self.scope, self.in_body) = (scope, in_body);
        let [header, footer] = read.map(Option::unwrap_or_default);
        section.first = first.iter().any(Option::is_some).then(|| {
            let [header, footer] = first.map(Option::unwrap_or_default);
            (header, footer)
        });
        section.even = left.iter().any(Option::is_some).then(|| {
            // One of them can be the same on all the pages.
            let [own_header, own_footer] = left;
            (
                own_header.unwrap_or_else(|| header.clone()),
                own_footer.unwrap_or_else(|| footer.clone()),
            )
        });
        section.header = header;
        section.footer = footer;

        // The background of the page: a color or an image, on every page.
        let drawing = self.props("drawing-page", attr(node, "style-name"));
        let image = image.or_else(|| {
            let bitmap = drawing.get("fill").map(String::as_str) == Some("bitmap");
            let name = drawing.get("fill-image-name").filter(|_| bitmap)?;
            self.fill_images.get(name).cloned()
        });
        let mut back = Vec::new();
        let full = |shape| Placed::new(shape, 0.0, 0.0, page.width, page.height);
        if let Some(color) = color.filter(|c| c != "#ffffff") {
            let mut placed = full(Shape::Rect);
            placed.fill = Some(Fill::Color(color));
            back.push(Block::Placed(placed));
        }
        if let Some(file) = image.and_then(|t| self.images.add(self.package, &t)) {
            back.push(Block::Placed(full(whole_image(
                file,
                page.width,
                page.height,
            ))));
        }
        section.header.splice(0..0, back.clone());
        for (header, _) in [&mut section.first, &mut section.even]
            .into_iter()
            .flatten()
        {
            header.splice(0..0, back.clone());
        }
        self.page = page.clone();
        section.page = page;
        self.sections.push(section);
    }

    /// Reads an element of the text into the current section.
    fn body(&mut self, node: Node) {
        if self.package.refused.is_some() || is_hidden(node) {
            return;
        }
        if matches!(
            node.tag_name().name(),
            "section" | "list" | "list-item" | "list-header" | "numbered-paragraph"
        ) {
            if is(node, "list") && !node.parent().is_some_and(|n| is(n, "list-item")) {
                self.count_list(node);
            }
            self.inside(node, Self::body);
            return;
        }
        let family = if is(node, "table") {
            "table"
        } else {
            "paragraph"
        };
        let master = attr(node, "style-name")
            .filter(|_| matches!(node.tag_name().name(), "p" | "h" | "table"))
            .and_then(|name| self.get(family, name))
            .and_then(|s| s.master.clone())
            .filter(|m| self.masters.contains_key(m));
        let mut opened = false;
        if let Some(master) = master {
            self.end_page();
            if self.sections.iter().all(|s| s.blocks.is_empty()) {
                self.sections.clear();
                self.open_section(&master);
            } else {
                self.open_section(&master);
                self.push(Block::PageBreak);
            }
            opened = true;
            let style = attr(node, "style-name").and_then(|name| self.get(family, name));
            let number = style.and_then(|s| s.page_number);
            let usual = if self.sections.len() == 1 { 1 } else { 0 };
            if let Some(section) = self.sections.last_mut() {
                // Older versions write 0 for a page that follows the others.
                section.lost.number_start = number.is_some_and(|n| n > usual);
            }
        }
        for block in self.block(node) {
            let breaks = matches!(block, Block::PageBreak | Block::SoftBreak);
            if breaks && std::mem::take(&mut opened) {
                continue;
            }
            opened &= matches!(block, Block::Placed(_));
            if breaks {
                self.end_page();
            }
            if breaks && self.next.is_some() && !self.is_page_empty() {
                let next = self.next.take().unwrap_or_default();
                self.open_section(&next);
            }
            self.push(block);
        }
        for block in std::mem::take(&mut self.fixed) {
            self.push(block);
        }
        self.page_notes.append(&mut self.new_notes);
    }

    /// Adds the notes of a page after its text.
    fn end_page(&mut self) {
        for block in std::mem::take(&mut self.page_notes) {
            self.push(block);
        }
    }

    fn push(&mut self, block: Block) {
        if let Some(section) = self.sections.last_mut() {
            section.blocks.push(block);
        }
    }

    fn is_page_empty(&self) -> bool {
        self.sections.last().is_none_or(|s| s.blocks.is_empty())
    }

    fn blocks(&mut self, parent: Node) -> Vec<Block> {
        parent
            .children()
            .filter(Node::is_element)
            .flat_map(|n| self.block(n))
            .collect()
    }

    /// Content of a header or footer, which can have three parts side by side.
    fn band(&mut self, node: Node) -> Vec<Block> {
        let part = |name: &str| child(node, name);
        let parts = ["region-left", "region-center", "region-right"].map(part);
        if parts.iter().all(Option::is_none) {
            return self.blocks(node);
        }
        let cells = parts.map(|part| Cell {
            blocks: part.map_or(Vec::new(), |n| self.nested(n)),
            valign: "top",
            span: 1,
            rows: 1,
            ..Default::default()
        });
        vec![Block::Table(Table {
            rows: vec![cells.into()],
            inset: Some(0.0),
            ..Default::default()
        })]
    }

    fn block(&mut self, node: Node) -> Vec<Block> {
        if self.package.refused.is_some() || is_hidden(node) {
            return Vec::new();
        }
        match node.tag_name().name() {
            "p" | "h" => self.paragraph(node),
            "table" => {
                let own = attr(node, "style-name").and_then(|name| self.get("table", name));
                let page = own.is_some_and(|s| {
                    s.props.get("break-before").map(String::as_str) == Some("page")
                });
                let table = Block::Table(self.table(node));
                if page {
                    vec![Block::PageBreak, table]
                } else {
                    vec![table]
                }
            }
            "section" | "list" | "list-item" | "list-header" | "numbered-paragraph" => {
                let mut blocks = Vec::new();
                self.inside(node, |reader, n| blocks.extend(reader.block(n)));
                blocks
            }
            "soft-page-break" => vec![Block::SoftBreak],
            "table-of-content" => vec![Block::Par(Par {
                role: Role::Contents,
                ..Default::default()
            })],
            // Made again for each document, or not shown.
            "illustration-index" | "table-index" | "object-index" | "user-index"
            | "alphabetical-index" | "bibliography" | "tracked-changes" => Vec::new(),
            _ => {
                // Elements anchored to the page.
                let mut line = Inline::default();
                self.drawing(node, &mut line);
                if !line.par.runs.is_empty() {
                    line.blocks.push(Block::Par(line.par));
                }
                line.blocks
            }
        }
    }

    fn paragraph(&mut self, node: Node) -> Vec<Block> {
        let name = attr(node, "style-name")
            .map(str::to_string)
            .or_else(|| self.shape_text.clone())
            .unwrap_or_else(|| "Standard".to_string());
        if !self.count_style("paragraph", &name) {
            return Vec::new();
        }
        let (text, style) = self.style("paragraph", &name);
        self.package.count(style.tabs.len());
        let break_after = self.get("paragraph", &name).is_some_and(|s| s.break_after);
        let mut line = Inline {
            par: Par {
                role: self.role(node, &name),
                mark: text.clone(),
                style,
                item: self.item.take().filter(|_| self.in_body),
                runs: Vec::new(),
            },
            ..Default::default()
        };
        if line.par.style.page_break.take() == Some(true) {
            line.blocks.push(Block::PageBreak);
        }
        let hides = |n: Node| is(n, "hidden-paragraph") && attr(n, "is-hidden") == Some("true");
        if node.children().any(hides) {
            return line.blocks;
        }
        self.inline(node, &text, &mut line);
        // The space at the end of a paragraph is not shown.
        if let Some(Run::Text(text, _)) = line.par.runs.last_mut() {
            text.truncate(text.trim_end_matches(' ').len());
        }
        line.par
            .runs
            .retain(|r| !matches!(r, Run::Text(t, _) if t.is_empty()));
        let mut blocks = line.end();
        if break_after {
            blocks.push(Block::PageBreak);
        }
        blocks
    }

    /// Reads the content of a paragraph.
    fn inline(&mut self, parent: Node, base: &TextStyle, line: &mut Inline) {
        for node in parent.children() {
            if node.is_text() {
                add_text(&mut line.par, node.text().unwrap_or(""), base);
                continue;
            }
            let field = |name: &str| Run::Field(name.to_string(), base.clone());
            let hidden = base.hidden == Some(true);
            match node.tag_name().name() {
                "content-control" | "ruby-text" | "note" | "s" | "tab" | "line-break" | "title"
                | "subject" | "author-name" | "initial-creator" | "creator" | "date"
                | "creation-date" | "modification-date" | "print-date" | "page-number"
                | "page-count" | "user-defined" | "placeholder" | "chapter" | "style-ref"
                    if hidden => {}
                _ if hidden && is_drawing(node) => {}
                "span" => {
                    let mut style = base.clone();
                    if let Some(name) = attr(node, "style-name") {
                        if !self.count_style("text", name) {
                            return;
                        }
                        for s in self.chain("text", name).iter().rev() {
                            style.merge(&s.text);
                            if let (Some(size), Some(scale)) = (style.size, s.scale) {
                                style.size = font_size(size * scale).or(style.size);
                            }
                        }
                    }
                    self.inline(node, &style, line);
                }
                "content-control" => {
                    let waiting = attr(node, "showing-place-holder") == Some("true");
                    let name = ["alias", "tag"]
                        .iter()
                        .find_map(|key| attr(node, key))
                        .and_then(property)
                        .filter(|name| waiting || KNOWN.contains(&name.as_str()));
                    let Some(name) = name else {
                        self.inline(node, base, line);
                        continue;
                    };
                    if !waiting {
                        self.keep_value(&name, node);
                    }
                    // The field takes the place and the style of the first
                    // text. Page breaks and drawings are kept.
                    let mut shown = Inline::default();
                    self.inline(node, base, &mut shown);
                    let mut field = Some(name);
                    let mut replace = |runs: Vec<Run>, line: &mut Inline| {
                        let style = runs.into_iter().find_map(|r| match r {
                            Run::Text(_, s) | Run::Field(_, s) => Some(s),
                            _ => None,
                        });
                        if let Some(name) = field.take() {
                            let style = style.unwrap_or_else(|| base.clone());
                            line.par.runs.push(Run::Field(name, style));
                        }
                    };
                    for block in shown.blocks {
                        match block {
                            Block::SoftBreak => line.page_break(block),
                            Block::Par(par)
                                if !par.runs.iter().any(|r| matches!(r, Run::Image(_))) =>
                            {
                                replace(par.runs, line)
                            }
                            _ => line.blocks.push(block),
                        }
                    }
                    replace(shown.par.runs, line);
                }
                // The reading of a word goes after it.
                "ruby-text" => {
                    if node.text().is_some_and(|text| !text.trim().is_empty()) {
                        line.par
                            .runs
                            .push(Run::Text(" (".to_string(), base.clone()));
                        self.inline(node, base, line);
                        line.par.runs.push(Run::Text(")".to_string(), base.clone()));
                    }
                }
                "note" => {
                    let label = child(node, "note-citation").and_then(|n| n.text());
                    let label = label.unwrap_or("").trim();
                    let label = match label.parse() {
                        Ok(number) => formula::raised(number),
                        Err(_) => label.to_string(),
                    };
                    let body = child(node, "note-body");
                    let mut blocks = body.map_or(Vec::new(), |n| self.nested(n));
                    line.par.runs.push(Run::Text(label.clone(), base.clone()));
                    if let Some(Block::Par(par)) = blocks.first_mut() {
                        let label = format!("{label} ");
                        par.runs.insert(0, Run::Text(label, par.mark.clone()));
                    }
                    self.new_notes.append(&mut blocks);
                }
                "hidden-text" if attr(node, "is-hidden") == Some("true") => {}
                // Comments, code and deleted texts are not shown.
                "script" | "annotation" | "annotation-end" | "tracked-changes" | "number"
                | "event-listeners" => {}
                "s" => {
                    let count = number(attr(node, "c")).unwrap_or(1.0) as usize;
                    let count = count.min(500);
                    // Long ones weigh more than a few elements.
                    self.package.count(count / 50);
                    let spaces = " ".repeat(count);
                    line.par.runs.push(Run::Text(spaces, base.clone()));
                }
                "tab" => line.par.runs.push(Run::Tab),
                "line-break" => line.par.runs.push(Run::Break),
                "soft-page-break" => line.page_break(Block::SoftBreak),
                "title" => line.par.runs.push(field("title")),
                "subject" => line.par.runs.push(field("subject")),
                "author-name" | "initial-creator" | "creator" => {
                    line.par.runs.push(field("author"))
                }
                "date" | "creation-date" | "modification-date" | "print-date" => {
                    line.par.runs.push(field("date"))
                }
                "page-number" => {
                    line.par.runs.push(field("page"));
                    if attr(node, "num-format").is_some_and(is_format) {
                        line.note(NUMBER_FORMAT.to_string());
                    }
                }
                "page-count" => line.par.runs.push(field("pages")),
                "chapter" => {
                    line.note("a field shows the current chapter: it is left out".to_string())
                }
                "style-ref" => {
                    let shown: String = attr(node, "ref-name")
                        .unwrap_or("")
                        .chars()
                        .take(100)
                        .collect();
                    let name = shown.replace(' ', "_20_");
                    if !self.count_style("paragraph", &name) {
                        return;
                    }
                    if self.role(node, &name) == Role::Title {
                        line.par.runs.push(field("title"));
                    } else {
                        line.note(unknown_text(&shown));
                    }
                }
                "user-defined" | "placeholder" => {
                    let label = if is(node, "user-defined") {
                        attr(node, "name")
                    } else {
                        node.text()
                    };
                    match label.and_then(property) {
                        Some(name) => line.par.runs.push(field(&name)),
                        None => self.inline(node, base, line),
                    }
                }
                _ if is_drawing(node) => self.drawing(node, line),
                // Links and other fields keep the text they show.
                _ => self.inline(node, base, line),
            }
        }
    }

    /// Keeps the text of a control that gives a setting.
    fn keep_value(&mut self, field: &str, control: Node) {
        if self.values.iter().any(|(name, _)| name == field) {
            return;
        }
        let text: String = control
            .descendants()
            .filter(|n| n.is_text())
            .filter_map(|n| n.text())
            .flat_map(str::chars)
            .take(MAX_VALUE)
            .collect();
        self.values.push((field.to_string(), text));
    }

    /// Reads a drawing, and adds it to the page or to the paragraph.
    fn drawing(&mut self, node: Node, line: &mut Inline) {
        if !is_drawing(node) && !is(node, "a") {
            return;
        }
        if is(node, "a") {
            for n in node.children().filter(Node::is_element) {
                self.drawing(n, line);
            }
            return;
        }
        let mut shapes = Vec::new();
        let shape_text = self.shape_text.take();
        self.shapes(node, &mut shapes);
        self.shape_text = shape_text;
        describe(&mut shapes, alt_of(node));
        line.keep_notes(&mut shapes);
        if attr(node, "name").is_some_and(|n| n.contains("PowerPlusWaterMarkObject")) {
            let text: String = shapes.iter().map(|s| plain(&s.text)).collect();
            if !text.trim().is_empty() {
                self.watermark = Some(text.trim().to_string());
                return;
            }
        }
        let style = self.props("graphic", attr(node, "style-name"));
        let get = |key: &str| style.get(key).map(String::as_str);
        let anchor = attr(node, "anchor-type").unwrap_or("paragraph");
        if let ("as-char", [shape], true) = (anchor, &shapes[..], child(node, "object").is_some()) {
            // A formula is a part of the text.
            if let [Block::Par(par)] = &shape.text[..] {
                line.par.runs.extend(par.runs.iter().cloned());
                return;
            }
        }
        if anchor == "as-char" {
            // A group starts at its own corner.
            let least =
                |side: fn(&Placed) -> f64| shapes.iter().map(side).fold(f64::INFINITY, f64::min);
            let (left, top) = (least(|s| s.x), least(|s| s.y));
            let most = |side: fn(&Placed) -> f64| {
                shapes.iter().map(side).fold(f64::NEG_INFINITY, f64::max)
            };
            let size = (
                most(|s| s.x + s.width) - left,
                most(|s| s.y + s.height) - top,
            );
            for shape in &mut shapes {
                shape.x -= left + self.cell_left;
                shape.y -= top;
            }
            let [_, right, _, left] = self.page.margins;
            let free = self.in_body.then_some(self.page.width - left - right);
            line.push_shapes(shapes, size, free);
            return;
        }
        let page = self.page.clone();
        let [top, right, bottom, left] = page.margins;
        let default = if anchor == "page" {
            "page"
        } else {
            "paragraph"
        };
        let (h_rel, v_rel) = (
            get("horizontal-rel").unwrap_or(default),
            get("vertical-rel").unwrap_or(default),
        );
        let (h_start, h_length) = match h_rel {
            "page" => (0.0, page.width),
            "page-start-margin" => (0.0, left),
            "page-end-margin" => (page.width - right, right),
            "page-content" => (left, page.width - left - right),
            _ => (left + self.cell_left, page.width - left - right),
        };
        let fixed = v_rel.starts_with("page") || anchor == "page";
        let (v_start, v_length) = match v_rel {
            "page-content" => (top, page.height - top - bottom),
            _ if fixed => (0.0, page.height),
            _ => (0.0, 0.0),
        };
        // An image that text does not run around takes its own line.
        if let ([image], false, Some("none")) = (shapes.as_slice(), fixed, get("wrap")) {
            if let Shape::Image(image) = &image.shape {
                line.blocks.push(Block::Par(Par {
                    style: ParStyle {
                        align: Some(match get("horizontal-pos") {
                            Some("center") => Align::Center,
                            Some("right") => Align::Right,
                            _ => Align::Left,
                        }),
                        ..Default::default()
                    },
                    runs: vec![Run::Image(image.clone())],
                    ..Default::default()
                }));
                return;
            }
        }
        for mut shape in shapes {
            let (width, height) = (shape.width, shape.height);
            shape.x = h_start
                + match get("horizontal-pos") {
                    Some("center") => (h_length - width) / 2.0,
                    Some("right" | "outside") => h_length - width,
                    Some("left" | "inside") => 0.0,
                    _ => shape.x,
                };
            shape.y = v_start
                + match get("vertical-pos") {
                    Some("middle") if fixed => (v_length - height) / 2.0,
                    Some("bottom") if fixed => v_length - height,
                    Some("top") => 0.0,
                    _ => shape.y,
                };
            if fixed {
                line.blocks.push(Block::Placed(shape));
            } else {
                // In the flow, horizontal positions start at the text.
                shape.x -= left;
                line.par.runs.push(Run::Placed(shape));
            }
        }
    }

    /// Shapes of a drawing, at the position written in the file.
    fn shapes(&mut self, node: Node, out: &mut Vec<Placed>) {
        if is(node, "g") {
            for n in node.children().filter(Node::is_element) {
                self.shapes(n, out);
            }
            return;
        }
        let style = self.props("graphic", attr(node, "style-name"));
        let get = |key: &str| style.get(key).map(String::as_str);
        let own = |key: &str| attr(node, key).and_then(length);
        let text_box = child(node, "text-box");
        let least = |key: &str| text_box.and_then(|n| attr(n, key)).and_then(length);
        let mut width = own("width").or_else(|| least("min-width")).unwrap_or(0.0);
        let mut height = own("height").or_else(|| least("min-height")).unwrap_or(0.0);
        let (mut x, mut y) = (own("x").unwrap_or(0.0), own("y").unwrap_or(0.0));
        let mut rotation = 0.0;
        if let Some((angle, move_x, move_y)) = attr(node, "transform").and_then(transform) {
            // The shape turns around its corner, then moves.
            let (sin, cos) = angle.sin_cos();
            let (cx, cy) = (width / 2.0, height / 2.0);
            x = cx * cos + cy * sin + move_x - cx;
            y = cy * cos - cx * sin + move_y - cy;
            rotation = -angle.to_degrees();
        }

        let area = (x, y, width, height);
        if let Some(object) = child(node, "object").filter(|_| is(node, "frame")) {
            self.object(object, area, out);
            return;
        }
        let shape = match node.tag_name().name() {
            "frame" => {
                let target = node
                    .children()
                    .filter(|n| is(*n, "image"))
                    .filter_map(|n| attr(n, "href"))
                    // Old formats come with a second image for other software.
                    .max_by_key(|t| {
                        t.ends_with(".svg") || t.ends_with(".png") || t.ends_with(".jpg")
                    });
                match target {
                    Some(target) => {
                        let target = target.trim_start_matches("./");
                        let replaces = target.starts_with("ObjectReplacements/");
                        let file = if replaces {
                            self.images.add_replacement(self.package, target)
                        } else {
                            self.images.add(self.package, target)
                        };
                        let Some(file) = file else {
                            if replaces {
                                out.push(left_out(NO_IMAGE, area));
                            }
                            return;
                        };
                        whole_image(file, width, height)
                    }
                    None if text_box.is_some() => Shape::Rect,
                    None => match child(node, "table") {
                        Some(_) => Shape::Rect,
                        None => {
                            out.push(left_out("an embedded object is left out", area));
                            return;
                        }
                    },
                }
            }
            "rect" => match own("corner-radius") {
                Some(radius) if radius > 0.0 => Shape::Round(radius),
                _ => Shape::Rect,
            },
            "ellipse" | "circle" => Shape::Ellipse,
            "custom-shape" => custom_shape(node, width, height),
            "caption" => Shape::Rect,
            "regular-polygon" => {
                let count = number(attr(node, "corners"))
                    .unwrap_or(4.0)
                    .clamp(3.0, 100.0);
                let point = |i: usize| {
                    let (sin, cos) = (i as f64 / count * std::f64::consts::TAU).sin_cos();
                    (0.5 + sin / 2.0, 0.5 - cos / 2.0)
                };
                let mut path = vec![Segment::Move(point(0))];
                path.extend((1..count as usize).map(|i| Segment::Line(point(i))));
                path.push(Segment::Close);
                Shape::Path(path)
            }
            "line" | "connector" | "measure" => {
                let [x1, y1, x2, y2] = ["x1", "y1", "x2", "y2"].map(|k| own(k).unwrap_or(0.0));
                (x, y) = (x1.min(x2), y1.min(y2));
                (width, height) = ((x2 - x1).abs(), (y2 - y1).abs());
                let up = (x2 - x1) * (y2 - y1) < 0.0;
                let (a, b) = if up { (1.0, 0.0) } else { (0.0, 1.0) };
                Shape::Path(vec![Segment::Move((0.0, a)), Segment::Line((1.0, b))])
            }
            "polygon" | "polyline" => {
                let points = attr(node, "points").unwrap_or("");
                let end = if is(node, "polygon") { "Z" } else { "" };
                let path = format!("M {} {end}", points.trim().replacen(' ', " L ", 1));
                outline(&path, attr(node, "viewBox")).unwrap_or(Shape::Rect)
            }
            "path" => attr(node, "d")
                .and_then(|d| outline(d, attr(node, "viewBox")))
                .unwrap_or(Shape::Rect),
            name => {
                let note = match name {
                    "control" => "a form control is left out",
                    "scene" => "a 3D drawing is left out",
                    _ => "a drawing is left out",
                };
                out.push(left_out(note, area));
                return;
            }
        };
        let mut placed = Placed::new(shape, x, y, width, height);
        describe(std::slice::from_mut(&mut placed), alt_of(node));
        placed.rotation = rotation;
        placed.inset = padding(&style);
        placed.valign = valign(get("textarea-vertical-align"));

        let frame = is(node, "frame");
        let opacity = get("opacity").and_then(percent).unwrap_or(1.0);
        placed.fill = match get("fill") {
            Some("solid") => get("fill-color")
                .and_then(hex)
                .map(|c| Fill::Color(translucent(c, opacity))),
            Some("gradient") => get("fill-gradient-name")
                .and_then(|name| self.gradients.get(name))
                .cloned(),
            Some("bitmap") => {
                let target = get("fill-image-name").and_then(|n| self.fill_images.get(n).cloned());
                if let Some(file) = target.and_then(|t| self.images.add(self.package, &t)) {
                    placed.shape = whole_image(file, width, height);
                }
                None
            }
            Some(_) => None,
            None => get("background-color").and_then(hex).map(Fill::Color),
        };
        placed.stroke = if frame {
            side_border(&style, "top")
        } else if matches!(get("stroke"), None | Some("none")) {
            None
        } else {
            let color = get("stroke-color").and_then(hex);
            let width = get("stroke-width").and_then(length).unwrap_or(0.0);
            line(width, color)
        };
        self.shape_text = attr(node, "text-style-name")
            .filter(|name| name.len() <= MAX_NAME)
            .map(str::to_string);
        let text = self.blocks_in_shape(text_box.unwrap_or(node));
        self.shape_text = None;
        let drawn = |b: &Block| matches!(b, Block::Par(p) if !p.runs.is_empty());
        if text
            .iter()
            .any(|b| drawn(b) || matches!(b, Block::Table(_)))
        {
            placed.text = text;
        }
        if is_drawn(&placed) {
            out.push(placed);
        }
    }

    /// Chart, formula or document held by the file, each in its own folder.
    fn object(&mut self, node: Node, area: (f64, f64, f64, f64), out: &mut Vec<Placed>) {
        let folder = attr(node, "href").unwrap_or("");
        let folder = folder.trim_start_matches("./").trim_end_matches('/');
        let xml = if folder.is_empty() || folder.len() > MAX_NAME {
            None
        } else {
            self.package.text(&format!("{folder}/content.xml"))
        };
        let doc = xml.as_ref().and_then(|xml| self.package.parse(xml).ok());
        // A formula can be written in the text itself.
        let math = doc.as_ref().map(Document::root_element);
        let math = math.or_else(|| node.first_element_child());
        if let Some(math) = math.filter(|n| is(*n, "math")) {
            let (text, changed) = formula::text(math);
            let (style, par) = self.style("paragraph", "Standard");
            let mut runs = vec![Run::Text(text, style.clone())];
            if changed {
                runs.push(Run::Note(
                    "a formula is written on one line: check it".to_string(),
                ));
            }
            let mut placed = Placed::new(Shape::Rect, area.0, area.1, area.2, area.3);
            placed.valign = "horizon";
            placed.text = vec![Block::Par(Par {
                mark: style,
                style: ParStyle {
                    above: None,
                    below: None,
                    ..par
                },
                runs,
                ..Default::default()
            })];
            out.push(placed);
            return;
        }
        let read = doc.as_ref().and_then(chart::read_odf);
        if let Some(Ok(chart)) = &read {
            let svg = chart.svg((area.2, area.3), &self.lang);
            match self.images.add_chart(svg) {
                Some(file) => {
                    out.push(chart_image(chart, file, area));
                    out.extend(chart.note.as_ref().map(|note| left_out(note, area)));
                }
                None => out.push(left_out(chart::TOO_MANY, area)),
            }
            return;
        }
        // The image that shows the object, unless only LibreOffice reads it.
        let images = node.parent().into_iter().flat_map(|n| n.children());
        let mut images = images.filter(|n| is(*n, "image"));
        let file = images.find_map(|n| {
            let path = attr(n, "href")?.trim_start_matches("./");
            self.images.add_replacement(self.package, path)
        });
        let (x, y, width, height) = area;
        out.push(match (file, read) {
            (Some(file), _) => Placed::new(whole_image(file, width, height), x, y, width, height),
            (None, Some(Err(kind))) => left_out(&chart::undrawn(&kind), area),
            _ => left_out(NO_IMAGE, area),
        });
    }

    fn blocks_in_shape(&mut self, node: Node) -> Vec<Block> {
        if is(node, "text-box") {
            return self.nested(node);
        }
        let content = node.children().filter(|n| {
            matches!(
                n.tag_name().name(),
                "p" | "h" | "list" | "table" | "section" | "numbered-paragraph"
            )
        });
        self.kept(content)
    }

    fn nested(&mut self, node: Node) -> Vec<Block> {
        self.kept(node.children().filter(Node::is_element))
    }

    /// What is inside a shape, a cell or a note, up to a number of levels.
    fn kept<'a, 'b: 'a>(&mut self, content: impl Iterator<Item = Node<'a, 'b>>) -> Vec<Block> {
        if self.depth == MAX_NESTED {
            self.images.too_nested();
            return Vec::new();
        }
        self.depth += 1;
        let blocks = content.flat_map(|n| self.unbroken(n)).collect();
        self.depth -= 1;
        blocks
    }

    /// Content of a shape or a cell, which cannot change page. What is at a fixed
    /// place of the page is kept apart.
    fn unbroken(&mut self, node: Node) -> Vec<Block> {
        let mut inside = Vec::new();
        for block in self.block(node) {
            match block {
                Block::PageBreak | Block::SoftBreak => {}
                Block::Placed(_) => self.fixed.push(block),
                block => inside.push(block),
            }
        }
        inside
    }

    fn table(&mut self, node: Node) -> Table {
        let mut table = Table::default();
        let columns = node
            .descendants()
            .filter(|n| is(*n, "table-column") && owner(*n) == Some(node));
        for column in columns {
            let width = self
                .props("table-column", attr(column, "style-name"))
                .get("column-width")
                .and_then(|v| length(v))
                .unwrap_or(0.0);
            let count = number(attr(column, "number-columns-repeated")).unwrap_or(1.0);
            let count = (count as usize).min(MAX_COLUMNS - table.widths.len());
            table.widths.extend(std::iter::repeat_n(width, count));
        }
        let rows: Vec<Node> = node
            .descendants()
            .filter(|n| is(*n, "table-row") && owner(*n) == Some(node))
            .collect();
        for row in rows {
            let row_fill = self
                .props("table-row", attr(row, "style-name"))
                .get("background-color")
                .and_then(|v| hex(v));
            let mut line = Vec::new();
            let (mut column, mut left, outer) = (0usize, 0.0, self.cell_left);
            for cell in row.children().filter(|n| is(*n, "table-cell")) {
                let style = self.props("table-cell", attr(cell, "style-name"));
                let spanned = |key| {
                    let count = number(attr(cell, key));
                    count.map_or(1, |v| v as usize).max(1)
                };
                let span = spanned("number-columns-spanned");
                self.cell_left = outer + left;
                let own = table.widths.iter().skip(column).take(span.min(MAX_COLUMNS));
                left += own.sum::<f64>();
                column = column.saturating_add(span);
                line.push(Cell {
                    blocks: self.nested(cell),
                    fill: style
                        .get("background-color")
                        .and_then(|v| hex(v))
                        .or_else(|| row_fill.clone()),
                    strokes: ["top", "right", "bottom", "left"].map(|s| side_border(&style, s)),
                    valign: valign(style.get("vertical-align").map(String::as_str)),
                    span,
                    rows: spanned("number-rows-spanned"),
                });
            }
            self.cell_left = outer;
            table.rows.push(line);
        }
        self.images.check_table(&mut table);
        if self.in_body && self.table.is_none() {
            self.table = table_look(&table).filter(has_look);
        }
        table
    }
}

/// Path in the template folder of an embedded font. `None` if Typst cannot
/// read it. Windows keeps some names, such as `CON.ttf`, for its devices.
fn font_file(target: &str) -> Option<String> {
    let file = target.rsplit('/').next().unwrap_or(target);
    let (name, ext) = file.rsplit_once('.')?;
    let known = ["ttf", "otf", "ttc", "otc"].contains(&ext.to_lowercase().as_str());
    if !known || name.is_empty() || name.len() > 100 {
        return None;
    }
    let safe = |c: char| {
        if c.is_alphanumeric() || c == '.' {
            c
        } else {
            '-'
        }
    };
    let mut name: String = name.chars().map(safe).collect();
    let stem = name.split('.').next().unwrap_or("").to_lowercase();
    let numbered = |device| {
        stem.strip_prefix(device)
            .is_some_and(|n| n.chars().count() == 1)
    };
    if ["con", "prn", "aux", "nul"].contains(&stem.as_str()) || numbered("com") || numbered("lpt") {
        name.insert(0, '-');
    }
    Some(format!("fonts/{name}.{ext}"))
}

/// Table that directly holds a row or a column.
fn owner<'a, 'i>(node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    node.ancestors().skip(1).find(|n| is(*n, "table"))
}

/// Adds text; line ends and repeated spaces of the file count as one space.
fn add_text(par: &mut Par, text: &str, style: &TextStyle) {
    if style.hidden == Some(true) {
        return;
    }
    let mut space = match par.runs.last() {
        None | Some(Run::Break) => true,
        Some(Run::Text(t, _)) => t.ends_with(' '),
        _ => false,
    };
    let mut out = String::new();
    for c in text.chars() {
        let blank = matches!(c, ' ' | '\t' | '\n' | '\r');
        if !(blank && space) {
            out.push(if blank { ' ' } else { c });
        }
        space = blank;
    }
    if out.is_empty() {
        return;
    }
    let mut style = style.clone();
    // The characters of the fonts of symbols become usual ones.
    if let Some((text, unknown)) = symbols(&out, style.font.as_deref()) {
        if unknown > 0 {
            let font = style.font.as_deref().unwrap_or("of symbols");
            par.runs.push(Run::Note(format!(
                "a symbol of the font {font} is not known: it is left out"
            )));
        }
        (out, style.font) = (text, None);
    }
    par.runs.push(Run::Text(out, style));
}

/// `#rrggbb`, with its opacity when it is not full.
fn translucent(color: String, opacity: f64) -> String {
    if opacity >= 1.0 {
        color
    } else {
        format!("{color}{:02x}", (opacity * 255.0) as u8)
    }
}

/// Named gradient. In ODF, angle 0 goes from top to bottom and turns
/// counterclockwise.
fn gradient(node: Node) -> Option<(String, Fill)> {
    let angle = attr(node, "angle").unwrap_or("0");
    let angle = match angle.strip_suffix("deg") {
        Some(degrees) => number(Some(degrees))?,
        None => number(Some(angle))? / 10.0,
    };
    let mut stops: Vec<(String, f64)> = node
        .children()
        .filter_map(|n| {
            let color = attr(n, "color-value").and_then(hex)?;
            Some((color, number(attr(n, "offset"))?))
        })
        .take(MAX_STOPS)
        .collect();
    if stops.len() < 2 {
        let start = attr(node, "start-color").and_then(hex)?;
        let end = attr(node, "end-color").and_then(hex)?;
        stops = vec![(start, 0.0), (end, 1.0)];
    }
    if attr(node, "style") == Some("axial") {
        // From the center to both sides.
        let half = stops.iter().map(|(c, p)| (c.clone(), 0.5 + p / 2.0));
        let mirror = stops.iter().rev().map(|(c, p)| (c.clone(), 0.5 - p / 2.0));
        stops = mirror.chain(half).collect();
    }
    let name = attr(node, "name")?.to_string();
    Some((
        name,
        Fill::Gradient((90.0 - angle).rem_euclid(360.0), stops),
    ))
}

/// `rotate (1.57) translate (2cm 3cm)`: angle in radians, then offset.
fn transform(value: &str) -> Option<(f64, f64, f64)> {
    let argument = |name: &str| {
        let rest = &value[value.find(name)? + name.len()..];
        let rest = &rest[rest.find('(')? + 1..];
        Some(rest[..rest.find(')')?].trim())
    };
    let angle = number(argument("rotate")).unwrap_or(0.0);
    let mut offset = argument("translate")
        .unwrap_or("")
        .split([' ', ','])
        .filter_map(length);
    Some((angle, offset.next()?, offset.next().unwrap_or(0.0)))
}

fn custom_shape(node: Node, width: f64, height: f64) -> Shape {
    let mut shape = geometry(node, width, height);
    let mirrored =
        |axis: &str| child(node, "enhanced-geometry").and_then(|n| attr(n, axis)) == Some("true");
    shape.flip(mirrored("mirror-horizontal"), mirrored("mirror-vertical"));
    shape
}

fn geometry(node: Node, width: f64, height: f64) -> Shape {
    let Some(geometry) = child(node, "enhanced-geometry") else {
        return Shape::Rect;
    };
    let kind = attr(geometry, "type").unwrap_or("");
    let known = match kind.strip_prefix("ooxml-") {
        // Its handles are those of Word, in the same order.
        Some(name) => {
            let handles: Vec<f64> = attr(geometry, "modifiers")
                .unwrap_or("")
                .split_whitespace()
                .take(8)
                .map(|v| number(Some(v)).unwrap_or(0.0) / 100_000.0)
                .collect();
            let handle = |key: &str| {
                let place = key.strip_prefix("adj")?.parse().unwrap_or(1usize);
                handles.get(place.checked_sub(1)?).copied()
            };
            preset::outline(name, handle, width, height)
        }
        None => {
            let name = match kind {
                "right-arrow" => "rightArrow",
                "left-arrow" => "leftArrow",
                "up-arrow" => "upArrow",
                "down-arrow" => "downArrow",
                "left-right-arrow" => "leftRightArrow",
                "up-down-arrow" => "upDownArrow",
                name => name,
            };
            preset::outline(name, |_| None, width, height)
        }
    };
    let side = width.min(height);
    let known = known.or_else(|| known_shape(kind.trim_start_matches("ooxml-"), side));
    known.unwrap_or_else(|| {
        // Shapes that come from Word give their size apart.
        let size = attr(geometry, "sub-view-size").map(|v| {
            let size: Vec<&str> = v.split_whitespace().take(2).collect();
            format!("0 0 {}", size.join(" "))
        });
        attr(geometry, "enhanced-path")
            .and_then(|path| outline(path, size.as_deref().or(attr(geometry, "viewBox"))))
            .unwrap_or(Shape::Rect)
    })
}

/// Outline written as an SVG path. `None` for commands or formulas that are not
/// handled.
fn outline(path: &str, view: Option<&str>) -> Option<Shape> {
    if path.len() > MAX_PATH {
        return None;
    }
    let view: Vec<f64> = view?
        .split([' ', ','])
        .filter_map(|v| number(Some(v)))
        .take(5)
        .collect();
    let [left, top, width, height] = view[..] else {
        return None;
    };
    if width <= 0.0 && height <= 0.0 {
        return None;
    }
    let mut tokens: Vec<String> = Vec::new();
    for c in path.chars() {
        let last = tokens.last_mut();
        match c {
            ' ' | ',' | '\n' | '\t' | '\r' => tokens.push(String::new()),
            '-' if last
                .as_ref()
                .is_some_and(|t| !t.is_empty() && !t.ends_with('e')) =>
            {
                tokens.push("-".into())
            }
            'e' | '.' | '-' | '+' | '0'..='9' => match last {
                Some(t) if !t.starts_with(char::is_alphabetic) => t.push(c),
                _ => tokens.push(c.to_string()),
            },
            c if c.is_ascii_alphabetic() => tokens.push(c.to_string()),
            _ => return None,
        }
    }
    let mut tokens = tokens.into_iter().filter(|t| !t.is_empty()).peekable();
    let mut segments = Vec::new();
    let mut command = 'M';
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let scale = |(x, y): Point| {
        let part = |v: f64, size: f64| if size > 0.0 { v / size } else { 0.0 };
        (part(x - left, width), part(y - top, height))
    };
    while let Some(token) = tokens.peek() {
        if token.starts_with(char::is_alphabetic) {
            command = tokens.next()?.chars().next()?;
            match command {
                'Z' | 'z' => {
                    segments.push(Segment::Close);
                    at = start;
                    continue;
                }
                // End of a sub-path, without fill or without stroke.
                'N' | 'F' | 'S' => continue,
                _ => {}
            }
        }
        let relative = command.is_ascii_lowercase();
        let origin = if relative { at } else { (0.0, 0.0) };
        let mut value = || number(tokens.next().as_deref());
        match command.to_ascii_uppercase() {
            kind @ ('M' | 'L') => {
                at = (origin.0 + value()?, origin.1 + value()?);
                if kind == 'M' {
                    start = at;
                    segments.push(Segment::Move(scale(at)));
                    // More points after a move are lines.
                    command = if relative { 'l' } else { 'L' };
                } else {
                    segments.push(Segment::Line(scale(at)));
                }
            }
            'H' => {
                at.0 = origin.0 + value()?;
                segments.push(Segment::Line(scale(at)));
            }
            'V' => {
                at.1 = origin.1 + value()?;
                segments.push(Segment::Line(scale(at)));
            }
            'C' => {
                let mut point = || Some((origin.0 + value()?, origin.1 + value()?));
                let (a, b, end) = (point()?, point()?, point()?);
                at = end;
                segments.push(Segment::Cubic(scale(a), scale(b), scale(end)));
            }
            _ => return None,
        }
    }
    (!segments.is_empty()).then_some(Shape::Path(segments))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_are_scaled_to_their_box() {
        let shape = outline("M 0 0 L 200 0 l 0 50-200 0 Z N", Some("0 0 200 100"));
        let expected = vec![
            Segment::Move((0.0, 0.0)),
            Segment::Line((1.0, 0.0)),
            Segment::Line((1.0, 0.5)),
            Segment::Line((0.0, 0.5)),
            Segment::Close,
        ];
        assert_eq!(shape, Some(Shape::Path(expected)));
        assert_eq!(outline("M ?f1 0", Some("0 0 1 1")), None);
    }

    #[test]
    fn fonts_have_a_safe_file_name() {
        for (target, expected) in [
            ("Fonts/My Font.ttf", Some("fonts/My-Font.ttf")),
            ("../a/../b.otf", Some("fonts/b.otf")),
            ("Fonts/con.ttf", Some("fonts/-con.ttf")),
            ("NUL.a.ttf", Some("fonts/-NUL.a.ttf")),
            ("COM1.ttf", Some("fonts/-COM1.ttf")),
            ("lpt¹.ttf", Some("fonts/-lpt¹.ttf")),
            ("Common.ttf", Some("fonts/Common.ttf")),
            ("a.exe", None),
        ] {
            assert_eq!(font_file(target).as_deref(), expected);
        }
    }

    #[test]
    fn transforms_give_the_angle_and_the_offset() {
        let value = transform("rotate (0.5) translate (1in 2in)");
        assert_eq!(value, Some((0.5, 72.0, 144.0)));
    }
}
