//! Reads Word documents (.docx, .dotx).

mod diagram;
mod vml;

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};
use roxmltree::{Document, Node, NodeId};

use super::chart::{self, chart_image};
use super::fields::{property, slug, KNOWN};
use super::formula;
use super::images::Images;
use super::lists::{label, symbols, Choice, List, MAX_LEVELS};
use super::model::{
    weight, Align, Block, Cell, Fill, Heading, Image, Item, Line, Lost, Model, Page, Par, ParStyle,
    Placed, Point, Role, Run, Section, Segment, Shape, Stroke, Table, TableStyle, TextStyle,
};
use super::numbering::{indents, Numbering};
use super::package::{Package, MAX_COLUMNS, MAX_NAME, MAX_NESTED, MAX_NODES, MAX_TABS};
use super::preset;
use super::read::{
    align, chain, describe, description, has_look, has_only_notes, is_drawn, known_shape, left_out,
    line, style_work, table_look, unknown_text, valign, whole_image, Inline, NUMBER_FORMAT,
};
use super::theme::Theme;
use super::xml::{
    attr, child, clean, find, font_name, font_size, hex, language, number, path, twips,
};

/// Drawing unit: 12700 per point.
const EMU: f64 = 12700.0;

/// Note about an image that the file only names.
const NO_FILE: &str = "an image of the model is not in its file: insert it in the model again";

/// Characters kept from the text of a control.
const MAX_VALUE: usize = 1000;

#[derive(Default, Clone)]
struct Style {
    name: String,
    parent: Option<String>,
    text: TextStyle,
    par: ParStyle,
    level: Option<usize>,
    /// List of the paragraphs, and their level in it.
    numbering: Option<(String, Option<usize>)>,
    /// Space before the text and from the bullet to the text.
    indents: (Option<f64>, Option<f64>),
    /// No space between paragraphs of this style.
    contextual: Option<bool>,
    table: TableStyle,
    borders: [Stroke; 6],
}

struct Reader<'p> {
    package: &'p mut Package,
    images: Images,
    theme: Theme,
    styles: HashMap<String, Style>,
    default_par: String,
    text: TextStyle,
    par: ParStyle,
    watermark: Option<String>,
    values: Vec<(String, String)>,
    /// First table of the body: its look is the one of the template.
    table: Option<TableStyle>,
    /// Lists of the body, each with the style of its paragraphs.
    lists: Choice<(String, String)>,
    in_body: bool,
    page: Page,
    /// Language of the numbers of the charts.
    lang: String,
    /// Tables and shapes that hold what is being read.
    depth: usize,
    /// In the drawing of a diagram, which could hold itself.
    in_diagram: bool,
    /// From the text of the page to the cell being read.
    cell_left: f64,
    /// Elements at a fixed place, found inside them.
    fixed: Vec<Block>,
    /// Texts of the footnotes and endnotes, by kind and number in the file.
    notes: HashMap<(char, String), Vec<Block>>,
    /// Those of the current page, and how many came before.
    page_notes: Vec<Block>,
    numbered: usize,
}

type Rels = HashMap<String, String>;

pub fn read(package: &mut Package) -> Result<Model> {
    let root = package.text("_rels/.rels");
    let main = root
        .and_then(|xml| {
            let doc = package.parse(&xml).ok()?;
            let rel = doc
                .descendants()
                .find(|n| attr(*n, "Type").is_some_and(|t| t.ends_with("/officeDocument")))?;
            Some(attr(rel, "Target")?.trim_start_matches('/').to_string())
        })
        .unwrap_or_else(|| "word/document.xml".to_string());
    let xml = package
        .text(&main)
        .context("the main document is missing")?;
    let rels = relations(package, &main);
    let target = |kind: &str| {
        let mut rels = rels.iter();
        let (_, target) = rels.find(|(k, _)| k.starts_with(&format!("{kind}:")))?;
        Some(target.as_str())
    };
    let part = |package: &mut Package, kind: &str| package.text(target(kind)?);

    let mut model = Model::default();
    let theme = part(package, "theme")
        .map(|xml| Theme::read(package, &xml))
        .transpose()?
        .unwrap_or_default();
    model.accent = theme.colors.get("accent1").cloned();
    let styles_xml = part(package, "styles").unwrap_or_else(|| "<styles/>".to_string());
    let numbering_xml = part(package, "numbering");
    let fonts_xml = part(package, "fontTable");
    let mut even_pages = false;
    if let Some(xml) = part(package, "settings") {
        let settings = package.parse(&xml)?;
        let is_on = |name: &str| on(find(settings.root(), name)) == Some(true);
        model.adds_spaces = is_on("doNotUseHTMLParagraphAutoSpacing");
        even_pages = is_on("evenAndOddHeaders");
    }

    let mut reader = Reader {
        package,
        images: Images::default(),
        theme,
        styles: HashMap::new(),
        default_par: String::new(),
        text: TextStyle::default(),
        par: ParStyle::default(),
        watermark: None,
        values: Vec::new(),
        table: None,
        lists: Choice::default(),
        in_body: false,
        page: Page::default(),
        lang: String::new(),
        depth: 0,
        in_diagram: false,
        cell_left: 0.0,
        fixed: Vec::new(),
        notes: HashMap::new(),
        page_notes: Vec::new(),
        numbered: 0,
    };
    let styles = reader.package.parse(&styles_xml)?;
    reader.read_styles(&styles);
    reader.read_properties(&mut model);
    model.lang = find(styles.root(), "rPrDefault")
        .and_then(|n| find(n, "lang"))
        .and_then(|n| attr(n, "val"))
        .and_then(language);
    reader.lang = model.lang.clone().unwrap_or_default();
    for (kind, letter) in [("footnotes", 'f'), ("endnotes", 'e')] {
        reader.read_notes(target(kind).unwrap_or_default(), letter);
    }

    let document = reader.package.parse(&xml)?;
    let body = find(document.root(), "body").context("the document has no body")?;
    model.sections = reader.sections(body, &rels, even_pages);

    let (text, par) = reader.style(&reader.default_par.clone());
    model.text = text;
    model.par = par;
    for level in 0..6 {
        let id = reader
            .styles
            .iter()
            .filter(|(_, s)| is_heading(&s.name) == Some(level))
            .map(|(id, _)| id.clone())
            .min();
        let Some(id) = id else { break };
        let (text, par) = reader.style(&id);
        model.headings.push(Heading { text, par });
    }
    let title = reader.styles.iter().find(|(_, s)| s.name == "title");
    model.title_style = title.map(|(id, _)| id.clone()).map(|id| {
        let (text, par) = reader.style(&id);
        Heading { text, par }
    });
    if let Some(xml) = numbering_xml {
        let doc = reader.package.parse(&xml);
        if doc.is_err() {
            reader
                .package
                .leave_out(target("numbering").unwrap_or_default());
        }
        if let Ok(doc) = doc {
            let numbering = Numbering::new(&doc);
            model.numbering = reader.heading_numbering(&numbering);
            model.lists = reader.lists(&numbering, model.adds_spaces);
            let mut left = MAX_NODES;
            label(&mut model.sections, |num| {
                let linked = |style: &str| reader.linked_list(style);
                let shared = numbering.definition(num, linked)?;
                left = left.checked_sub(shared.descendants().len())?;
                Some(numbering.levels(num, linked, |node| reader.text_style(node)))
            });
        }
    }
    model.table = reader.table.take().unwrap_or_else(|| {
        let custom = reader
            .styles
            .values()
            .filter(|s| s.table.header_fill.is_some());
        custom
            .min_by_key(|s| s.name.clone())
            .filter(|_| {
                reader
                    .styles
                    .values()
                    .filter(|s| s.table.header_fill.is_some())
                    .count()
                    == 1
            })
            .map(|s| s.table.clone())
            .unwrap_or_default()
    });
    model.values = std::mem::take(&mut reader.values);
    model.watermark = reader.watermark.take();
    model.files = std::mem::take(&mut reader.images.files);
    model.warnings = std::mem::take(&mut reader.images.warnings);
    if let Some(xml) = fonts_xml {
        let table = target("fontTable").unwrap_or_default();
        let rels = relations(reader.package, table);
        match embedded_fonts(reader.package, &xml, &rels) {
            Some(fonts) => model.files.extend(fonts),
            None => reader.package.leave_out(table),
        }
    }
    Ok(model)
}

/// Relations of a part: identifier → path, and `kind:id` → path.
fn relations(package: &mut Package, part: &str) -> Rels {
    let (dir, name) = part.rsplit_once('/').unwrap_or(("", part));
    let mut rels = Rels::new();
    // The document can be at the root of the file.
    let path = format!("{dir}/_rels/{name}.rels");
    let path = path.trim_start_matches('/');
    let Some(xml) = package.text(path) else {
        return rels;
    };
    let Ok(doc) = package.parse(&xml) else {
        package.leave_out(path);
        return rels;
    };
    for rel in doc.descendants() {
        let (Some(id), Some(target)) = (attr(rel, "Id"), attr(rel, "Target")) else {
            continue;
        };
        if target.len() > MAX_NAME {
            continue;
        }
        let full = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_string(),
            None => {
                let mut parts: Vec<&str> = dir.split('/').collect();
                for piece in target.split('/') {
                    match piece {
                        ".." => drop(parts.pop()),
                        "." => {}
                        _ => parts.push(piece),
                    }
                }
                parts.join("/").trim_start_matches('/').to_string()
            }
        };
        let kind = attr(rel, "Type").and_then(|t| t.rsplit('/').next());
        rels.insert(format!("{}:{id}", kind.unwrap_or("")), full.clone());
        rels.insert(id.to_string(), full);
    }
    rels
}

/// Level (from 0) of a built-in heading style. Word stores its English name
/// whatever the language.
fn is_heading(name: &str) -> Option<usize> {
    let level: usize = name.strip_prefix("heading ")?.parse().ok()?;
    (1..=9).contains(&level).then(|| level - 1)
}

fn on(node: Option<Node>) -> Option<bool> {
    node.map(|n| !matches!(attr(n, "val"), Some("0" | "false" | "none" | "off")))
}

fn border(node: Option<Node>) -> Stroke {
    let node = node?;
    if matches!(attr(node, "val"), None | Some("nil" | "none")) {
        return None;
    }
    let width = number(attr(node, "sz")).unwrap_or(4.0) / 8.0;
    line(width, attr(node, "color").and_then(hex))
}

fn shading(node: Option<Node>) -> Option<String> {
    child(node?, "shd")
        .and_then(|n| attr(n, "fill"))
        .and_then(hex)
}

fn par_style(node: Option<Node>) -> ParStyle {
    let mut style = ParStyle::default();
    let Some(p) = node else { return style };
    style.align = child(p, "jc").and_then(|n| attr(n, "val")).and_then(align);
    if let Some(spacing) = child(p, "spacing") {
        style.above = twips(attr(spacing, "before"));
        style.below = twips(attr(spacing, "after"));
        style.line = number(attr(spacing, "line")).map(|v| match attr(spacing, "lineRule") {
            Some("exact" | "atLeast") => Line::Exact(v / 20.0),
            _ => Line::Times(v / 240.0),
        });
    }
    if let Some(ind) = child(p, "ind") {
        style.left = twips(attr(ind, "left").or_else(|| attr(ind, "start")));
        style.right = twips(attr(ind, "right").or_else(|| attr(ind, "end")));
    }
    style.fill = shading(node);
    style.rule_above = border(path(p, &["pBdr", "top"]));
    style.rule_below = border(path(p, &["pBdr", "bottom"]));
    let gap = |side| number(attr(path(p, &["pBdr", side])?, "space"));
    style.gap_above = gap("top");
    style.gap_below = gap("bottom");
    if let Some(tabs) = child(p, "tabs") {
        style.tabs = tabs
            .children()
            .filter_map(|t| Some((twips(attr(t, "pos"))?, attr(t, "val").and_then(align)?)))
            .take(MAX_TABS)
            .collect();
        let cleared = tabs.children().filter(|t| attr(*t, "val") == Some("clear"));
        let cleared = cleared.filter_map(|t| twips(attr(t, "pos")));
        style.cleared_tabs = Some(cleared.take(MAX_TABS).collect());
    }
    style.page_break = on(child(p, "pageBreakBefore"));
    style
}

/// List of a paragraph or of a style, and the level in it.
fn list_of(properties: Node) -> Option<(String, Option<usize>)> {
    let list = child(properties, "numPr")?;
    let value = |key| {
        let value = child(list, key).and_then(|n| attr(n, "val"));
        value.filter(|v| v.len() <= MAX_NAME)
    };
    let level = value("ilvl").and_then(|v| v.parse().ok());
    Some((value("numId").unwrap_or("").to_string(), level))
}

/// Description of a drawing. `None` when it is marked as decorative.
fn alt_of(properties: Option<Node>) -> Option<String> {
    let node = properties?;
    if find(node, "decorative").is_some_and(|n| attr(n, "val") == Some("1")) {
        return None;
    }
    description(attr(node, "descr")).or_else(|| description(attr(node, "title")))
}

/// Name of a `$name$` field for a Word field instruction.
fn field_name(instruction: &str) -> Option<String> {
    let mut words = instruction.split_whitespace();
    let name = match words.next()?.to_uppercase().as_str() {
        "PAGE" => "page",
        "NUMPAGES" | "SECTIONPAGES" => "pages",
        "TITLE" => "title",
        "STYLEREF" => "title",
        "SUBJECT" => "subject",
        "AUTHOR" | "USERNAME" | "LASTSAVEDBY" => "author",
        "DATE" | "SAVEDATE" | "CREATEDATE" | "PRINTDATE" | "TIME" => "date",
        "DOCPROPERTY" | "MERGEFIELD" => {
            let rest: Vec<&str> = words.take_while(|w| !w.starts_with('\\')).collect();
            return property(rest.join(" ").trim_matches('"'));
        }
        _ => return None,
    };
    Some(name.to_string())
}

/// Style named by a field that shows a text of the page.
fn named_style(instruction: &str) -> Option<String> {
    let (name, rest) = instruction.trim().split_once(char::is_whitespace)?;
    if !name.eq_ignore_ascii_case("STYLEREF") {
        return None;
    }
    let style = match rest.trim_start().strip_prefix('"') {
        Some(quoted) => quoted.split('"').next(),
        None => rest.split_whitespace().find(|word| !word.starts_with('\\')),
    };
    Some(style.unwrap_or("").chars().take(100).collect())
}

/// Whether a field writes its number in letters or in Roman numerals.
fn has_format(instruction: &str) -> bool {
    let formats = instruction.split("\\*").skip(1);
    let mut formats = formats.filter_map(|rest| rest.split_whitespace().next());
    let formatted = [
        "roman",
        "alphabetic",
        "ordinal",
        "cardtext",
        "ordtext",
        "arabicdash",
    ];
    formats.any(|format| formatted.contains(&format.to_lowercase().as_str()))
}

/// Field shown by a content control.
fn control_field(sdt: Node) -> Option<String> {
    let properties = child(sdt, "sdtPr")?;
    if child(properties, "docPartObj").is_some() || child(properties, "picture").is_some() {
        return None;
    }
    let label = ["alias", "tag"]
        .iter()
        .find_map(|key| child(properties, key).and_then(|n| attr(n, "val")))
        .and_then(property);
    // The label tells more than the property when it names a standard field:
    // the subject of the document often holds its subtitle.
    if let Some(name) = label.as_ref().filter(|l| KNOWN.contains(&l.as_str())) {
        return Some(name.clone());
    }
    let bound = child(properties, "dataBinding")
        .and_then(|n| attr(n, "xpath"))
        .and_then(|xpath| {
            let last = xpath.trim_end_matches('/').rsplit([':', '/']).next()?;
            property(last.split('[').next()?)
        });
    if bound.is_some() {
        return bound;
    }
    if child(properties, "date").is_some() {
        return Some("date".to_string());
    }
    // A control still showing its placeholder waits for a value.
    child(properties, "showingPlcHdr")?;
    label
}

impl Reader<'_> {
    fn font(&self, node: Node) -> Option<String> {
        let themed = attr(node, "asciiTheme").or_else(|| attr(node, "hAnsiTheme"));
        match themed {
            Some(t) if t.starts_with("major") => self.theme.major.clone(),
            Some(_) => self.theme.minor.clone(),
            None => attr(node, "ascii")
                .or_else(|| attr(node, "hAnsi"))
                .and_then(font_name),
        }
    }

    fn text_style(&self, node: Option<Node>) -> TextStyle {
        let Some(r) = node else {
            return TextStyle::default();
        };
        TextStyle {
            font: child(r, "rFonts").and_then(|n| self.font(n)),
            size: number(child(r, "sz").and_then(|n| attr(n, "val")))
                .and_then(|v| font_size(v / 2.0)),
            color: child(r, "color").and_then(|n| attr(n, "val")).and_then(hex),
            bold: on(child(r, "b")),
            italic: on(child(r, "i")),
            underline: on(child(r, "u")),
            caps: on(child(r, "caps")),
            small_caps: on(child(r, "smallCaps")),
            hidden: on(child(r, "vanish")),
        }
    }

    fn read_styles(&mut self, doc: &Document) {
        let root = doc.root();
        self.text = TextStyle {
            size: Some(10.0),
            ..Default::default()
        };
        let defaults = find(root, "rPrDefault").and_then(|n| child(n, "rPr"));
        let defaults = self.text_style(defaults);
        self.text.merge(&defaults);
        self.par = par_style(find(root, "pPrDefault").and_then(|n| child(n, "pPr")));
        for node in doc.descendants().filter(|n| n.has_tag_name_local("style")) {
            let Some(id) = attr(node, "styleId").filter(|id| id.len() <= MAX_NAME) else {
                continue;
            };
            let kind = attr(node, "type").unwrap_or("");
            let p = child(node, "pPr");
            if kind == "paragraph" && matches!(attr(node, "default"), Some("1" | "true")) {
                self.default_par = id.to_string();
            }
            let mut style = Style {
                name: child(node, "name")
                    .and_then(|n| attr(n, "val"))
                    .unwrap_or("")
                    .to_lowercase(),
                parent: child(node, "basedOn")
                    .and_then(|n| attr(n, "val"))
                    .filter(|id| id.len() <= MAX_NAME)
                    .map(str::to_string),
                text: self.text_style(child(node, "rPr")),
                par: par_style(p),
                level: p
                    .and_then(|p| child(p, "outlineLvl"))
                    .and_then(|n| attr(n, "val"))
                    .and_then(|v| v.parse().ok()),
                numbering: p.and_then(list_of),
                indents: indents(p.and_then(|p| child(p, "ind"))),
                contextual: on(p.and_then(|p| child(p, "contextualSpacing"))),
                ..Default::default()
            };
            if kind == "table" {
                style.borders = table_borders(path(node, &["tblPr", "tblBorders"]));
                let first = node
                    .children()
                    .find(|n| attr(*n, "type") == Some("firstRow"));
                style.table = TableStyle {
                    header_fill: first.and_then(|n| shading(child(n, "tcPr"))),
                    header_text: first.and_then(|n| self.text_style(child(n, "rPr")).color),
                    border: style.borders.iter().flatten().next().cloned(),
                };
            }
            self.styles.insert(id.to_string(), style);
        }
    }

    /// Style and its parents, nearest first.
    fn chain(&self, id: &str) -> Vec<&Style> {
        chain(self.styles.get(id), |s| {
            self.styles.get(s.parent.as_deref()?)
        })
    }

    /// Counts the work to resolve a style. False once the file is refused.
    fn count_style(&mut self, id: &str) -> bool {
        let work = |s: &&Style| {
            let list = s.numbering.as_ref().map(|(num, _)| num);
            style_work(&s.par, s.parent.iter().chain(list))
        };
        let work: usize = self.chain(id).iter().map(work).sum();
        self.package.count(work / 4)
    }

    /// Full look of a paragraph style.
    fn style(&self, id: &str) -> (TextStyle, ParStyle) {
        let (mut text, mut par) = (self.text.clone(), self.par.clone());
        for style in self.chain(id).iter().rev() {
            text.merge(&style.text);
            par.merge(&style.par);
        }
        (text, par)
    }

    fn role(&self, id: &str) -> Role {
        for style in self.chain(id) {
            if style.name == "title" {
                return Role::Title;
            }
            if style.name == "subtitle" {
                return Role::Subtitle;
            }
            if let Some(level) = is_heading(&style.name).or(style.level.filter(|l| *l < 9)) {
                return Role::Heading(level);
            }
            if style.name.starts_with("toc ") && style.name != "toc heading" {
                return Role::Contents;
            }
        }
        Role::Text
    }

    fn read_properties(&mut self, model: &mut Model) {
        let mut get = |part: &str, key: &str| {
            let xml = self.package.text(part)?;
            let Ok(doc) = self.package.parse(&xml) else {
                self.package.leave_out(part);
                return None;
            };
            let text = find(doc.root(), key)?.text()?.trim().to_string();
            (!text.is_empty()).then_some(text)
        };
        model.title = get("docProps/core.xml", "title");
        model.author = get("docProps/core.xml", "creator");
        model.organization = get("docProps/app.xml", "Company");
    }

    /// Typst pattern of the numbering attached to heading styles.
    fn heading_numbering(&self, numbering: &Numbering) -> Option<String> {
        let id = (0..2).find_map(|level| {
            self.styles
                .values()
                .find(|s| is_heading(&s.name) == Some(level))
                .and_then(|s| s.numbering.clone())
        });
        let (num, _) = id?;
        let list = numbering.definition(&num, |style| self.linked_list(style))?;
        let level = |i: usize| {
            list.children()
                .find(|n| attr(*n, "ilvl") == Some(&i.to_string()))
        };
        let symbol = |i: usize| {
            let format = level(i).and_then(|l| child(l, "numFmt"))?;
            Some(match attr(format, "val")? {
                "decimal" => "1",
                "decimalZero" => "01",
                "upperRoman" => "I",
                "lowerRoman" => "i",
                "upperLetter" => "A",
                "lowerLetter" => "a",
                _ => return None,
            })
        };
        // The second level shows how numbers are joined.
        [1, 0].iter().find_map(|&depth| {
            let text = attr(child(level(depth)?, "lvlText")?, "val")?;
            let mut pattern = text.to_string();
            for i in 0..=depth {
                pattern = pattern.replace(&format!("%{}", i + 1), symbol(i)?);
            }
            let plain = text.replace(|c: char| c.is_ascii_digit(), "");
            // Letters around the numbers would be read as counters.
            (text.contains("%1") && !plain.chars().any(char::is_alphabetic)).then_some(pattern)
        })
    }

    /// List held by a numbering style.
    fn linked_list(&self, style: &str) -> Option<String> {
        let (num, _) = self.styles.get(style)?.numbering.as_ref()?;
        Some(num.clone())
    }

    /// Bullets and numbers of the usual list styles, or else of the lists of
    /// the body.
    fn lists(&self, numbering: &Numbering, adds_spaces: bool) -> [Option<List>; 2] {
        let styled = ["list bullet", "list number"]
            .map(|name| self.styled_list(numbering, name, adds_spaces));
        // Lists can share a definition, which is read again for each one.
        let mut left = MAX_NODES;
        self.lists.finish(styled, |(num, style)| {
            let shared = numbering.definition(num, |style| self.linked_list(style))?;
            left = left.checked_sub(shared.descendants().len())?;
            self.list(numbering, num, 0, style, adds_spaces)
        })
    }

    /// List of a built-in style. Word stores its English name whatever the
    /// language.
    fn styled_list(&self, numbering: &Numbering, name: &str, adds_spaces: bool) -> Option<List> {
        let read = |name: &str| {
            let named = self.styles.iter().filter(|(_, s)| s.name == name);
            let id = named.map(|(id, _)| id).min()?;
            let (num, level) = self.chain(id).iter().find_map(|s| s.numbering.clone())?;
            let level = level.unwrap_or_else(|| {
                let definition = numbering.definition(&num, |style| self.linked_list(style));
                definition.map_or(0, |node| numbering.level_of(node, id))
            });
            self.list(numbering, &num, level, id, adds_spaces)
        };
        let mut list = read(name)?;
        if list.levels.len() == 1 {
            // The next levels have their own styles.
            let next = (2..=5).map_while(|level| read(&format!("{name} {level}")));
            list.levels
                .extend(next.map(|mut list| list.levels.swap_remove(0)));
        }
        Some(list)
    }

    /// Levels of a list from the one of paragraphs of this style.
    fn list(
        &self,
        numbering: &Numbering,
        num: &str,
        level: usize,
        style: &str,
        adds_spaces: bool,
    ) -> Option<List> {
        let linked = |style: &str| self.linked_list(style);
        let mut levels = numbering.levels(num, linked, |node| self.text_style(node));
        levels.drain(..level.min(levels.len()));
        let first = levels.first_mut()?;
        let chain = self.chain(style);
        // The indents of a style that brings its list replace those of the list.
        if let Some(own) = chain.iter().find(|s| s.numbering.is_some()) {
            if own.numbering.as_ref().is_some_and(|(n, _)| n == num) {
                first.left = own.indents.0.unwrap_or(first.left);
                first.hanging = own.indents.1.unwrap_or(first.hanging);
            }
        }
        let contextual = chain.iter().find_map(|s| s.contextual) == Some(true);
        let (_, par) = self.style(style);
        let spacing = if contextual {
            0.0
        } else {
            par.between(adds_spaces)
        };
        Some(List {
            levels,
            spacing: Some(spacing),
        })
    }

    fn sections<'a, 'b: 'a>(
        &mut self,
        body: Node<'a, 'b>,
        rels: &Rels,
        even_pages: bool,
    ) -> Vec<Section> {
        let properties: Vec<Node> = body
            .descendants()
            .filter(|n| {
                n.has_tag_name_local("sectPr")
                    && !n.ancestors().any(|a| a.has_tag_name_local("sectPrChange"))
            })
            .collect();
        let mut sections: Vec<Section> = Vec::new();
        let mut parts: HashMap<String, (Vec<Block>, Vec<Block>)> = HashMap::new();
        for node in &properties {
            let page = read_page(*node);
            self.page = page.clone();
            // Headers and footers are inherited from the previous section.
            for reference in node.children().filter(|n| {
                n.has_tag_name_local("headerReference") || n.has_tag_name_local("footerReference")
            }) {
                let header = reference.has_tag_name_local("headerReference");
                let kind = attr(reference, "type").unwrap_or("default").to_string();
                let target = reference
                    .attributes()
                    .find(|a| a.name() == "id")
                    .and_then(|a| rels.get(a.value()));
                let Some(target) = target else {
                    let name = if header { "header" } else { "footer" };
                    self.package.leave_out(name);
                    continue;
                };
                let blocks = self.part(target);
                let entry = parts.entry(kind).or_default();
                if header {
                    entry.0 = blocks;
                } else {
                    entry.1 = blocks;
                }
            }
            let (header, footer) = parts.get("default").cloned().unwrap_or_default();
            let first = on(child(*node, "titlePg"))
                .unwrap_or(false)
                .then(|| parts.get("first").cloned().unwrap_or_default());
            let even = even_pages.then(|| parts.get("even").cloned().unwrap_or_default());
            // The next sections get copies of these blocks.
            let copied = [
                Some((&header, &footer)),
                first.as_ref().map(|(h, f)| (h, f)),
                even.as_ref().map(|(h, f)| (h, f)),
            ];
            let copied = copied.into_iter().flatten();
            if !(self.package).count(copied.map(|(h, f)| weight(h) + weight(f)).sum()) {
                break;
            }
            sections.push(Section {
                page,
                header,
                footer,
                first,
                even,
                valign: valign(child(*node, "vAlign").and_then(|n| attr(n, "val"))),
                blocks: Vec::new(),
                lost: lost(*node, sections.is_empty()),
            });
        }
        if sections.is_empty() {
            sections.push(Section {
                page: read_page(body),
                valign: "top",
                ..Default::default()
            });
        }

        self.in_body = true;
        let mut index = 0;
        // Section ends inside each element.
        let mut ends: HashMap<NodeId, usize> = HashMap::new();
        for node in &properties {
            for parent in node.ancestors().skip(1).take_while(|a| *a != body) {
                *ends.entry(parent.id()).or_default() += 1;
            }
        }
        self.page = sections[0].page.clone();
        let mut waiting = Vec::new();
        let elements = |parent: Node<'a, 'b>| parent.children().rev().filter(Node::is_element);
        let mut left: Vec<Node> = elements(body).collect();
        while let Some(element) = left.pop() {
            let ends = ends.get(&element.id()).copied().unwrap_or(0);
            let holder = match element.tag_name().name() {
                "sdt" => child(element, "sdtContent"),
                "ins" | "moveTo" | "customXml" | "smartTag" => Some(element),
                _ => None,
            };
            // One element can hold several sections.
            if let Some(holder) = holder.filter(|_| ends > 1) {
                left.extend(elements(holder));
                continue;
            }
            let blocks = self.block(element, rels);
            let mut fixed = std::mem::take(&mut self.fixed);
            let page_notes = std::mem::take(&mut self.page_notes);
            let to = &mut sections[index].blocks;
            // Those of a page go after its text.
            for block in blocks {
                if matches!(block, Block::PageBreak | Block::SoftBreak) {
                    to.append(&mut waiting);
                }
                to.push(block);
            }
            to.append(&mut fixed);
            waiting.extend(page_notes);
            if ends > 0 && index + 1 < sections.len() {
                sections[index].blocks.append(&mut waiting);
                let next = properties[index + 1];
                let kind = child(next, "type").and_then(|n| attr(n, "val"));
                index += 1;
                if kind != Some("continuous") {
                    sections[index].blocks.push(Block::PageBreak);
                }
                self.page = sections[index].page.clone();
            }
        }
        sections[index].blocks.append(&mut waiting);
        sections
    }

    /// Blocks of a header or footer part.
    fn part(&mut self, target: &str) -> Vec<Block> {
        let Some(xml) = self.package.text(target) else {
            // The document asks for it, even if it is not in the file.
            self.package.leave_out(target);
            return Vec::new();
        };
        let rels = relations(self.package, target);
        let Ok(doc) = self.package.parse(&xml) else {
            self.package.leave_out(target);
            return Vec::new();
        };
        let mut blocks = self.blocks(doc.root_element(), &rels);
        blocks.append(&mut self.fixed);
        blocks
    }

    /// Reads the texts of the footnotes or of the endnotes.
    fn read_notes(&mut self, target: &str, kind: char) {
        if target.is_empty() {
            return;
        }
        let Some(xml) = self.package.text(target) else {
            self.package.leave_out(target);
            return;
        };
        let rels = relations(self.package, target);
        let Ok(doc) = self.package.parse(&xml) else {
            self.package.leave_out(target);
            return;
        };
        for note in doc.root_element().children().filter(Node::is_element) {
            // The others are the lines above the notes.
            let usual = matches!(attr(note, "type"), None | Some("normal"));
            if let Some(id) = attr(note, "id").filter(|id| usual && id.len() <= MAX_NAME) {
                let blocks = self.nested(note, &rels);
                self.notes.insert((kind, id.to_string()), blocks);
            }
        }
        self.fixed.clear();
    }

    /// Content of a table cell, a shape or a note. What is at a fixed place of the
    /// page is kept apart.
    fn nested(&mut self, parent: Node, rels: &Rels) -> Vec<Block> {
        if self.depth == MAX_NESTED {
            self.images.too_nested();
            return Vec::new();
        }
        self.depth += 1;
        let (fixed, inside) = (self.blocks(parent, rels).into_iter())
            .partition(|block| matches!(block, Block::Placed(_)));
        self.depth -= 1;
        self.fixed.extend::<Vec<Block>>(fixed);
        inside
    }

    fn blocks(&mut self, parent: Node, rels: &Rels) -> Vec<Block> {
        parent
            .children()
            .filter(Node::is_element)
            .flat_map(|n| self.block(n, rels))
            .collect()
    }

    fn block(&mut self, node: Node, rels: &Rels) -> Vec<Block> {
        if self.package.refused.is_some() {
            return Vec::new();
        }
        match node.tag_name().name() {
            "p" => self.paragraph(node, rels),
            "tbl" => vec![Block::Table(self.table(node, rels))],
            "sdt" => {
                let Some(content) = child(node, "sdtContent") else {
                    return Vec::new();
                };
                let gallery = path(node, &["sdtPr", "docPartObj", "docPartGallery"])
                    .and_then(|n| attr(n, "val"))
                    .unwrap_or("");
                let mut blocks = self.blocks(content, rels);
                if gallery == "Table of Contents" {
                    // Its title comes before the entries.
                    let entries = blocks
                        .iter()
                        .position(|b| matches!(b, Block::Par(p) if p.role == Role::Contents))
                        .unwrap_or(0);
                    blocks.truncate(entries);
                    blocks.push(Block::Par(Par {
                        role: Role::Contents,
                        ..Default::default()
                    }));
                    return blocks;
                }
                if gallery == "Cover Pages" && !blocks.contains(&Block::PageBreak) {
                    blocks.push(Block::PageBreak);
                }
                if let Some(field) = control_field(node) {
                    self.keep_value(&field, node);
                    replace_text(&mut blocks, &field);
                }
                blocks
            }
            "ins" | "moveTo" | "customXml" | "smartTag" => self.blocks(node, rels),
            // A part of another file, or a formula alone.
            "AlternateContent" if holds_blocks(node) => {
                let versions = node.children().filter(Node::is_element).take(5);
                let blocks = versions.map(|n| self.blocks(n, rels));
                let mut blocks = blocks.skip_while(|blocks| weight(blocks) <= blocks.len());
                blocks.next().unwrap_or_default()
            }
            "AlternateContent" | "altChunk" | "subDoc" | "oMath" | "oMathPara" => {
                let mut text = Text::new(Inline::default(), self.text.clone());
                self.part_of(node, rels, &mut text);
                let mut line = text.line;
                if !line.par.runs.is_empty() {
                    line.blocks.push(Block::Par(line.par));
                }
                line.blocks
            }
            _ => Vec::new(),
        }
    }

    /// Keeps the text of a control that gives a setting, unless it is a
    /// placeholder.
    fn keep_value(&mut self, field: &str, control: Node) {
        let placeholder = path(control, &["sdtPr", "showingPlcHdr"]).is_some();
        let known = self.values.iter().any(|(name, _)| name == field);
        if placeholder || known || !KNOWN.contains(&field) {
            return;
        }
        let text: String = control
            .descendants()
            .filter(|n| n.has_tag_name_local("t"))
            .filter_map(|n| n.text())
            .flat_map(str::chars)
            .take(MAX_VALUE)
            .collect();
        self.values.push((field.to_string(), text));
    }

    fn paragraph(&mut self, node: Node, rels: &Rels) -> Vec<Block> {
        let properties = child(node, "pPr");
        let id = properties
            .and_then(|p| child(p, "pStyle"))
            .and_then(|n| attr(n, "val"))
            .map(str::to_string)
            .unwrap_or_else(|| self.default_par.clone());
        if !self.count_style(&id) {
            return Vec::new();
        }
        let (text, mut style) = self.style(&id);
        style.merge(&par_style(properties));
        self.package.count(style.tabs.len());
        let mut item = None;
        if self.in_body && self.role(&id) == Role::Text {
            let list = properties.and_then(list_of);
            let list = list.or_else(|| self.chain(&id).iter().find_map(|s| s.numbering.clone()));
            // A paragraph leaves the list of its style with the number 0.
            if let Some((num, level)) = list.filter(|(num, _)| num != "0") {
                self.lists.count((num.clone(), id.clone()), 1);
                item = level
                    .or(Some(0))
                    .filter(|l| *l < MAX_LEVELS)
                    .map(|level| Item {
                        list: num,
                        start: 0,
                        level,
                    });
            }
        }
        let mut mark = text.clone();
        mark.merge(&self.text_style(properties.and_then(|p| child(p, "rPr"))));
        let mut line = Inline {
            par: Par {
                role: self.role(&id),
                mark,
                style,
                item,
                runs: Vec::new(),
            },
            ..Default::default()
        };
        if line.par.style.page_break.take() == Some(true) {
            line.blocks.push(Block::PageBreak);
        }
        let mut text = Text::new(line, text);
        self.inline(node, rels, &mut text);
        text.line.end()
    }

    /// Reads the runs of a paragraph.
    fn inline(&mut self, parent: Node, rels: &Rels, out: &mut Text) {
        for node in parent.children().filter(Node::is_element) {
            self.part_of(node, rels, out);
        }
    }

    /// Reads an element of a paragraph.
    fn part_of(&mut self, node: Node, rels: &Rels, out: &mut Text) {
        match node.tag_name().name() {
            "r" => self.run(node, rels, out),
            "sdt" => {
                let Some(content) = child(node, "sdtContent") else {
                    return;
                };
                let start = out.line.par.runs.len();
                self.inline(content, rels, out);
                if let Some(field) = control_field(node) {
                    self.keep_value(&field, node);
                    replace_runs(&mut out.line.par.runs, start, &field);
                }
            }
            "fldSimple" => {
                let start = out.line.par.runs.len();
                self.inline(node, rels, out);
                let instruction = attr(node, "instr").unwrap_or("");
                if let Some(style) = self.other_style(instruction) {
                    out.line.par.runs.truncate(start);
                    out.line.note(unknown_text(&style));
                } else if let Some(field) = field_name(instruction) {
                    replace_runs(&mut out.line.par.runs, start, &field);
                    if field == "page" && has_format(instruction) {
                        out.line.note(NUMBER_FORMAT.to_string());
                    }
                }
            }
            "hyperlink" | "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" => {
                self.inline(node, rels, out)
            }
            "oMath" | "oMathPara" => {
                let (text, changed) = formula::text(node);
                if changed {
                    out.line
                        .note("a formula is written on one line: check it".to_string());
                }
                out.line.par.runs.push(Run::Text(text, out.base.clone()));
            }
            "AlternateContent" => self.alternate(node, rels, out),
            "altChunk" | "subDoc" => out.line.note(
                "a part of the model is in another file: insert its text in the model".to_string(),
            ),
            // Content that is not in a run, in files of other programs.
            "drawing" | "pict" => self.run_part(node, rels, &out.base.clone(), out),
            _ => {}
        }
    }

    /// Word writes some elements twice. The first version is the modern one; the
    /// other takes its place when nothing can be read from it.
    fn alternate(&mut self, node: Node, rels: &Rels, out: &mut Text) {
        let mark = (out.line.par.runs.len(), out.line.blocks.len());
        let versions = node
            .children()
            .filter(|n| n.has_tag_name_local("Choice") || n.has_tag_name_local("Fallback"));
        let is_note = |run: &Run| matches!(run, Run::Note(_));
        let mut notes = Vec::new();
        for version in versions.take(5) {
            for part in version.children().filter(Node::is_element) {
                if part.has_tag_name_local("r") || part.has_tag_name_local("p") {
                    self.inline(version, rels, out);
                    break;
                }
                let style = out.style.clone();
                self.run_part(part, rels, &style, out);
            }
            let (runs, blocks) = (&out.line.par.runs, &out.line.blocks);
            let start = mark.0.min(runs.len());
            if runs[start..].iter().any(|r| !is_note(r)) || blocks.len() > mark.1 {
                return;
            }
            let found: Vec<Run> = out.line.par.runs.drain(start..).collect();
            if notes.is_empty() {
                notes = found;
            }
        }
        out.line.par.runs.extend(notes);
    }

    fn run(&mut self, run: Node, rels: &Rels, out: &mut Text) {
        let properties = child(run, "rPr");
        let mut style = out.base.clone();
        if let Some(id) = properties
            .and_then(|p| child(p, "rStyle"))
            .and_then(|n| attr(n, "val"))
        {
            if !self.count_style(id) {
                return;
            }
            for s in self.chain(id).iter().rev() {
                style.merge(&s.text);
            }
        }
        style.merge(&self.text_style(properties));
        out.style = style.clone();
        for node in run.children().filter(Node::is_element) {
            self.run_part(node, rels, &style, out);
        }
    }

    /// Reads an element of a run.
    fn run_part(&mut self, node: Node, rels: &Rels, style: &TextStyle, out: &mut Text) {
        let hidden = style.hidden == Some(true);
        match node.tag_name().name() {
            // The numbers and the marks of a field are read even when it is hidden.
            "t" | "sym" | "noBreakHyphen" | "softHyphen" | "tab" | "ptab" | "br" | "cr"
            | "drawing" | "pict" | "object" | "ruby" | "AlternateContent" | "pgNum"
            | "footnoteReference" | "endnoteReference"
                if hidden => {}
            "t" => self.text(node.text().unwrap_or(""), style, out),
            "sym" => {
                let code = attr(node, "char").and_then(|v| u32::from_str_radix(v, 16).ok());
                let Some(c) = code.and_then(char::from_u32) else {
                    return;
                };
                let font = attr(node, "font").and_then(font_name);
                let style = TextStyle {
                    font: font.or_else(|| style.font.clone()),
                    ..style.clone()
                };
                self.text(&c.to_string(), &style, out);
            }
            "noBreakHyphen" => out.push("-", style),
            "softHyphen" => out.push("\u{ad}", style),
            "tab" => out.line.par.runs.push(Run::Tab),
            "ptab" => {
                self.margin_tab(node, &mut out.line.par);
                out.line.par.runs.push(Run::Tab);
            }
            "cr" => out.line.par.runs.push(Run::Break),
            "br" => match attr(node, "type") {
                Some("page") => out.line.page_break(Block::PageBreak),
                Some("column") => {}
                _ => out.line.par.runs.push(Run::Break),
            },
            "lastRenderedPageBreak" => out.line.page_break(Block::SoftBreak),
            // The reading of a word goes after it.
            "ruby" => {
                let part = |name| child(node, name);
                if let Some(base) = part("rubyBase") {
                    self.inline(base, rels, out);
                }
                if let Some(above) =
                    part("rt").filter(|n| n.descendants().any(|n| n.has_tag_name_local("t")))
                {
                    out.push(" (", style);
                    self.inline(above, rels, out);
                    out.push(")", style);
                }
            }
            // Fields of the first versions of Word.
            "pgNum" => {
                let field = Run::Field("page".to_string(), style.clone());
                out.line.par.runs.push(field);
            }
            "dayShort" | "dayLong" | "monthShort" | "monthLong" | "yearShort" | "yearLong" => {
                let field = Run::Field("date".to_string(), style.clone());
                // The parts of a date are close to each other.
                let mut last = out.line.par.runs.iter().rev().take(10);
                if !last.any(|run| *run == field) {
                    out.line.par.runs.push(field);
                }
            }
            "footnoteReference" | "endnoteReference" => {
                let kind = if node.has_tag_name_local("footnoteReference") {
                    'f'
                } else {
                    'e'
                };
                let id = attr(node, "id").unwrap_or("").to_string();
                if let Some(mut blocks) = self.notes.remove(&(kind, id)) {
                    self.numbered += 1;
                    let mark = formula::raised(self.numbered);
                    // Some notes have their own mark, written in the text.
                    if on_value(attr(node, "customMarkFollows")) {
                        self.page_notes.append(&mut blocks);
                        return;
                    }
                    out.push(&mark, style);
                    if let Some(Block::Par(par)) = blocks.first_mut() {
                        par.runs.insert(0, Run::Text(mark, par.mark.clone()));
                    }
                    self.page_notes.append(&mut blocks);
                }
            }
            "fldChar" => match attr(node, "fldCharType") {
                Some("begin") => {
                    if out.fields.len() < MAX_FIELDS {
                        out.fields.push(OpenField {
                            text: String::new(),
                            start: out.line.par.runs.len(),
                            result: false,
                            form: child(node, "ffData").and_then(form_value),
                        });
                    }
                }
                Some("separate") => {
                    let runs = &mut out.line.par.runs;
                    if let Some(field) = out.fields.last_mut() {
                        // Fields inside the instruction are not shown.
                        runs.truncate(field.start);
                        field.start = runs.len();
                        field.result = true;
                    }
                }
                Some("end") => {
                    if let Some(field) = out.fields.pop() {
                        self.end_field(field, style, out);
                    }
                }
                _ => {}
            },
            "instrText" => {
                if let Some(field) = out.fields.last_mut() {
                    field.text.push_str(node.text().unwrap_or(""));
                }
            }
            "drawing" => self.drawing(node, rels, &mut out.line),
            "pict" | "object" => self.vml(node, rels, &mut out.line),
            "AlternateContent" => self.alternate(node, rels, out),
            _ => {}
        }
    }

    /// Adds a text. The characters of the fonts of symbols become usual ones.
    fn text(&mut self, text: &str, style: &TextStyle, out: &mut Text) {
        let Some((text, unknown)) = symbols(text, style.font.as_deref()) else {
            return out.push(text, style);
        };
        if unknown > 0 {
            let font = style.font.as_deref().unwrap_or("of symbols");
            out.line.note(format!(
                "a symbol of the font {font} is not known: it is left out"
            ));
        }
        let style = TextStyle {
            font: None,
            ..style.clone()
        };
        out.push(&text, &style);
    }

    /// Tab that goes to a place of the line, whatever the tab stops.
    fn margin_tab(&self, node: Node, par: &mut Par) {
        let [_, right, _, left] = self.page.margins;
        let width = self.page.width - left - right;
        let stop = match attr(node, "alignment") {
            Some("center") => (width / 2.0, Align::Center),
            Some("right") => (width, Align::Right),
            _ => return,
        };
        let stops = &mut par.style.tabs;
        // After too many of them, the next ones are usual tabs.
        if stops.len() > MAX_TABS {
            return;
        }
        let tabs = par.runs.iter().filter(|r| **r == Run::Tab);
        let before = tabs.take(MAX_TABS).count();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        stops.truncate(before);
        stops.retain(|(at, _)| *at < stop.0 - 20.0);
        // The stops are read in their order: the tabs before need theirs.
        while stops.len() < before {
            let at = stops.last().map_or(0.0, |(at, _)| *at);
            stops.push((at + (stop.0 - 20.0 - at) / 2.0, Align::Left));
        }
        stops.push(stop);
    }

    /// Style whose text a field shows, unless it is the one of the title: what the
    /// text of each page holds is not known here.
    fn other_style(&mut self, instruction: &str) -> Option<String> {
        let style = named_style(instruction)?;
        // The field holds the name shown by Word, in its language. The identifier of
        // the style comes from it.
        let id = style.replace(' ', "");
        let id = if self.styles.contains_key(&id) {
            Some(id)
        } else {
            self.package.count(self.styles.len());
            let name = style.to_lowercase();
            let mut styles = self.styles.iter();
            styles
                .find(|(_, s)| s.name == name)
                .map(|(id, _)| id.clone())
        };
        // A number is a level of heading.
        let is_level = matches!(style.as_bytes(), [b'1'..=b'9']);
        let is_title = !is_level && id.is_some_and(|id| self.role(&id) == Role::Title);
        (!is_title).then_some(style)
    }

    fn end_field(&mut self, field: OpenField, style: &TextStyle, out: &mut Text) {
        let runs = &mut out.line.par.runs;
        let instruction = field.text.trim();
        let mut words = instruction.split_whitespace();
        let name = words.next().unwrap_or("").to_uppercase();
        if !field.result {
            runs.truncate(field.start);
        }
        let is_empty = runs.len() <= field.start;
        if name == "TOC" {
            out.line.par.role = Role::Contents;
        } else if let Some(style) = self.other_style(instruction) {
            runs.truncate(field.start);
            out.line.note(unknown_text(&style));
        } else if let Some(name) = field_name(instruction) {
            if is_empty {
                runs.push(Run::Text(String::new(), style.clone()));
            }
            replace_runs(runs, field.start, &name);
            if name == "page" && has_format(instruction) {
                out.line.note(NUMBER_FORMAT.to_string());
            }
        } else if let Some(text) = field.form.filter(|_| is_empty) {
            out.push(&text, style);
        } else if name == "MACROBUTTON" && is_empty {
            // The text of the button follows the name of its macro.
            let text = instruction.splitn(3, char::is_whitespace).nth(2);
            out.push(text.unwrap_or("").trim(), style);
        } else if name == "SYMBOL" && is_empty {
            let code = words.next().and_then(|v| {
                let hex = v
                    .strip_prefix("0x")
                    .map(|v| u32::from_str_radix(v, 16).ok());
                hex.unwrap_or_else(|| v.parse().ok())
            });
            let font = instruction.split("\\f").nth(1).map(|rest| {
                let rest = rest.trim_start();
                let quoted = rest.strip_prefix('"').and_then(|r| r.split('"').next());
                quoted
                    .or_else(|| rest.split_whitespace().next())
                    .unwrap_or("")
            });
            if let Some(c) = code.and_then(char::from_u32) {
                let style = TextStyle {
                    font: font.and_then(font_name).or_else(|| style.font.clone()),
                    ..style.clone()
                };
                self.text(&c.to_string(), &style, out);
            }
        } else if is_empty && matches!(name.as_str(), "EQ" | "INCLUDETEXT" | "INCLUDEPICTURE") {
            out.line.note(format!(
                "a field {name} has no result in the model: it is left out"
            ));
        }
    }

    fn drawing(&mut self, node: Node, rels: &Rels, line: &mut Inline) {
        let Some(holder) = node.first_element_child() else {
            return;
        };
        let size = child(holder, "extent").map(|n| {
            let get = |key| number(attr(n, key)).unwrap_or(0.0) / EMU;
            (get("cx"), get("cy"))
        });
        let (width, height) = size.unwrap_or_default();
        let Some(graphic) = path(holder, &["graphic", "graphicData"]) else {
            return;
        };
        let mut shapes = Vec::new();
        for content in graphic.children().filter(Node::is_element) {
            self.shapes(content, rels, (0.0, 0.0, width, height), &mut shapes);
        }
        describe(&mut shapes, alt_of(child(holder, "docPr")));
        line.keep_notes(&mut shapes);
        if holder.has_tag_name_local("inline") {
            line.push_shapes(shapes, (width, height), self.free_width());
            return;
        }
        let page = self.page.clone();
        let (x, _) = position(child(holder, "positionH"), &page, width, true);
        let (y, fixed) = position(child(holder, "positionV"), &page, height, false);
        let (mut x, mut y) = (x, y);
        let from = child(holder, "positionH").and_then(|n| attr(n, "relativeFrom"));
        if matches!(from, None | Some("column" | "character")) {
            x += self.cell_left;
        }
        if let (Some("1"), Some(simple)) = (attr(holder, "simplePos"), child(holder, "simplePos")) {
            x = number(attr(simple, "x")).unwrap_or(0.0) / EMU;
            y = number(attr(simple, "y")).unwrap_or(0.0) / EMU;
        }
        let order = (
            !matches!(attr(holder, "behindDoc"), Some("1" | "true")),
            number(attr(holder, "relativeHeight")).unwrap_or(0.0) as i64,
        );
        for mut shape in shapes {
            shape.order = order;
            shape.x += x;
            shape.y += y;
            if fixed {
                line.blocks.push(Block::Placed(shape));
            } else {
                if child(holder, "wrapTopAndBottom").is_some() {
                    // The text goes below the drawing.
                    let above = line.par.style.above.get_or_insert(0.0);
                    *above = above.max(shape.y + shape.height);
                }
                // In the flow, horizontal positions start at the text.
                shape.x -= page.margins[3] + self.cell_left;
                line.par.runs.push(Run::Placed(shape));
            }
        }
    }

    /// Width that an aligned drawing has. A cell does not tell its own.
    fn free_width(&self) -> Option<f64> {
        let [_, right, _, left] = self.page.margins;
        (self.depth == 0).then_some(self.page.width - left - right)
    }

    /// Chart of a drawing, which has its own part.
    fn chart(
        &mut self,
        node: Node,
        rels: &Rels,
        area: (f64, f64, f64, f64),
        out: &mut Vec<Placed>,
    ) {
        let target = attr(node, "id").and_then(|id| rels.get(id));
        let xml = target.and_then(|target| self.package.text(target));
        let read = xml.as_ref().and_then(|xml| {
            let doc = self.package.parse(xml).ok()?;
            let root = doc.root_element();
            // The kinds of charts added by Word 2016.
            let new = find(root, "plotAreaRegion").and_then(|n| child(n, "series"));
            if let Some(series) = new {
                let kind = attr(series, "layoutId").unwrap_or("unknown");
                return Some(Err(clean(kind)));
            }
            Some(chart::read_ooxml(root, &self.theme))
        });
        let chart = match read {
            Some(Ok(chart)) => chart,
            Some(Err(kind)) => return out.push(left_out(&chart::undrawn(&kind), area)),
            None => return out.push(left_out("a chart cannot be read: it is left out", area)),
        };
        let svg = chart.svg((area.2, area.3), &self.lang);
        let Some(file) = self.images.add_chart(svg) else {
            return out.push(left_out(chart::TOO_MANY, area));
        };
        out.push(chart_image(&chart, file, area));
        out.extend(chart.note.map(|note| left_out(&note, area)));
    }

    /// Shapes of a drawing, placed in `area` (x, y, width, height).
    fn shapes(
        &mut self,
        node: Node,
        rels: &Rels,
        area: (f64, f64, f64, f64),
        out: &mut Vec<Placed>,
    ) {
        let (x, y, width, height) = area;
        match node.tag_name().name() {
            "chart" => self.chart(node, rels, area, out),
            "relIds" => self.diagram(node, rels, area, out),
            "graphicFrame" => {
                let content = find(node, "graphicData").into_iter();
                for content in content.flat_map(|n| n.children()).filter(Node::is_element) {
                    self.shapes(content, rels, area, out);
                }
            }
            "AlternateContent" => {
                let start = out.len();
                for version in ["Choice", "Fallback"] {
                    let version = child(node, version).into_iter();
                    for item in version.flat_map(|n| n.children()).filter(Node::is_element) {
                        self.shapes(item, rels, area, out);
                    }
                    if out.len() > start && !out[start..].iter().all(has_only_notes) {
                        break;
                    }
                }
            }
            "pic" => {
                let Some(blip) = find(node, "blip") else {
                    return;
                };
                let vector = find(blip, "svgBlip").and_then(|n| attr(n, "embed"));
                let target = vector
                    .or_else(|| attr(blip, "embed"))
                    .and_then(|id| rels.get(id));
                let duotone: Vec<[u8; 3]> = child(blip, "duotone")
                    .into_iter()
                    .flat_map(|n| n.children().filter(Node::is_element))
                    .filter_map(|n| self.theme.color_value(n))
                    .map(|(rgb, _)| rgb)
                    .collect();
                let file = target.and_then(|t| match duotone[..] {
                    [dark, light] => self.images.add_duotone(self.package, t, [dark, light]),
                    _ => self.images.add(self.package, t),
                });
                let Some(file) = file else {
                    // `Images` tells about those that it cannot read.
                    if target.is_none() {
                        out.push(left_out(NO_FILE, area));
                    }
                    return;
                };
                let transform = path(node, &["spPr", "xfrm"]);
                let mirrored = |key| transform.and_then(|t| attr(t, key)) == Some("1");
                let alpha = child(blip, "alphaModFix").and_then(|n| attr(n, "amt"));
                let crop = path(node, &["blipFill", "srcRect"]).map(|n| {
                    ["l", "t", "r", "b"]
                        .map(|k| (number(attr(n, k)).unwrap_or(0.0) / 100_000.0).clamp(-5.0, 0.95))
                });
                let image = Image {
                    file,
                    width,
                    height,
                    crop: crop.unwrap_or_default(),
                    flip: (mirrored("flipH"), mirrored("flipV")),
                    fade: 1.0 - number(alpha).unwrap_or(100_000.0) / 100_000.0,
                    alt: alt_of(path(node, &["nvPicPr", "cNvPr"])),
                };
                let mut placed = Placed::new(Shape::Image(image), x, y, width, height);
                placed.rotation = rotation(path(node, &["spPr", "xfrm"]));
                out.push(placed);
            }
            "wsp" | "sp" | "cxnSp" => {
                let properties = child(node, "spPr");
                let mut shape = geometry(properties, width, height);
                let transform = properties.and_then(|p| child(p, "xfrm"));
                let flipped = |key| transform.and_then(|t| attr(t, key)) == Some("1");
                shape.flip(flipped("flipH"), flipped("flipV"));
                let mut placed = Placed::new(shape, x, y, width, height);
                placed.rotation = rotation(transform);
                placed.fill = properties.and_then(|p| self.theme.fill(p));
                if let Some(id) = properties
                    .and_then(|p| path(p, &["blipFill", "blip"]))
                    .and_then(|n| attr(n, "embed"))
                {
                    let file = rels.get(id).and_then(|t| self.images.add(self.package, t));
                    if let Some(file) = file {
                        placed.shape = whole_image(file, width, height);
                    }
                }
                let outline = properties.and_then(|p| child(p, "ln"));
                placed.stroke = outline
                    .filter(|n| child(*n, "noFill").is_none())
                    .and_then(|n| match self.theme.fill(n)? {
                        Fill::Color(c) => Some((number(attr(n, "w")).unwrap_or(9525.0) / EMU, c)),
                        Fill::Gradient(..) => None,
                    });
                // Without their own colors, shapes take those of the theme.
                if let Some(style) = child(node, "style") {
                    let explicit = |names: &[&str]| {
                        properties.is_some_and(|p| names.iter().any(|n| child(p, n).is_some()))
                    };
                    let used = |n: Node| attr(n, "idx") != Some("0");
                    if !explicit(&["solidFill", "gradFill", "noFill", "blipFill"]) {
                        placed.fill = child(style, "fillRef")
                            .filter(|n| used(*n))
                            .and_then(|n| self.theme.color(n))
                            .map(Fill::Color);
                    }
                    if !explicit(&["ln"]) {
                        placed.stroke = child(style, "lnRef")
                            .filter(|n| used(*n))
                            .and_then(|n| self.theme.color(n))
                            .map(|c| (1.0, c));
                    }
                }
                // The color of the texts that have none.
                let color = path(node, &["style", "fontRef"]).and_then(|n| self.theme.color(n));
                if let Some(content) = find(node, "txbxContent") {
                    let usual = self.text.color.clone();
                    self.text.color = usual.clone().or_else(|| color.clone());
                    placed.text = self.nested(content, rels);
                    self.text.color = usual;
                }
                let drawn = child(node, "txBody").or_else(|| find(node, "txBody"));
                if let Some(body) = drawn {
                    placed.text = self.drawing_text(body, color);
                }
                let body = child(node, "bodyPr").or_else(|| child(drawn?, "bodyPr"));
                let inset = |key: &str, default: f64| {
                    number(body.and_then(|n| attr(n, key))).unwrap_or(default) / EMU
                };
                placed.inset = [
                    inset("tIns", 45720.0),
                    inset("rIns", 91440.0),
                    inset("bIns", 45720.0),
                    inset("lIns", 91440.0),
                ];
                placed.valign = valign(body.and_then(|n| attr(n, "anchor")));
                // SmartArt gives the text a place of its own.
                let own = child(node, "txXfrm").filter(|_| !placed.text.is_empty());
                let own = own.and_then(|n| {
                    let transform = transform?;
                    let get = |node, name, key| number(attr(child(node, name)?, key));
                    let along = |name, key| Some(get(n, name, key)? - get(transform, name, key)?);
                    let size = |key| get(n, "ext", key).map(|v| v / EMU);
                    let mut text = Placed::new(
                        Shape::Rect,
                        x + along("off", "x")? / EMU,
                        y + along("off", "y")? / EMU,
                        size("cx")?,
                        size("cy")?,
                    );
                    text.rotation = rotation(Some(n));
                    text.inset = placed.inset;
                    text.valign = placed.valign;
                    Some(text)
                });
                let own = own.map(|mut text| {
                    text.text = std::mem::take(&mut placed.text);
                    text
                });
                out.extend([Some(placed), own].into_iter().flatten().filter(is_drawn));
            }
            "wgp" | "grpSp" | "spTree" | "wpc" | "lockedCanvas" => {
                let transform = path(node, &["grpSpPr", "xfrm"]);
                let point = |name: &str, a: &str, b: &str| {
                    transform
                        .and_then(|t| child(t, name))
                        .and_then(|n| Some((number(attr(n, a))? / EMU, number(attr(n, b))? / EMU)))
                };
                let (cx, cy) = point("chOff", "x", "y").unwrap_or_default();
                let (cw, ch) = point("chExt", "cx", "cy").unwrap_or((width, height));
                let scale = |size: f64, inner: f64| if inner > 0.0 { size / inner } else { 1.0 };
                let (sx, sy) = (scale(width, cw), scale(height, ch));
                for item in node.children().filter(Node::is_element) {
                    // Without a place of its own, an item takes the whole group.
                    let transform =
                        find(item, "xfrm").filter(|_| !item.has_tag_name_local("grpSpPr"));
                    let Some(transform) = transform else {
                        self.shapes(item, rels, area, out);
                        continue;
                    };
                    let pair = |name: &str, a: &str, b: &str| {
                        child(transform, name)
                            .map(|n| {
                                (
                                    number(attr(n, a)).unwrap_or(0.0) / EMU,
                                    number(attr(n, b)).unwrap_or(0.0) / EMU,
                                )
                            })
                            .unwrap_or_default()
                    };
                    let (ox, oy) = pair("off", "x", "y");
                    let (w, h) = pair("ext", "cx", "cy");
                    let area = (x + (ox - cx) * sx, y + (oy - cy) * sy, w * sx, h * sy);
                    self.shapes(item, rels, area, out);
                }
            }
            _ => {}
        }
    }

    fn table(&mut self, node: Node, rels: &Rels) -> Table {
        let properties = child(node, "tblPr");
        let style = properties
            .and_then(|p| child(p, "tblStyle"))
            .and_then(|n| attr(n, "val"))
            .unwrap_or("")
            .to_string();
        let mut borders: [Stroke; 6] = Default::default();
        let mut look = TableStyle::default();
        for s in self.chain(&style).iter().rev() {
            for (to, from) in borders.iter_mut().zip(&s.borders) {
                if from.is_some() {
                    *to = from.clone();
                }
            }
            if s.table.header_fill.is_some() {
                look.header_fill = s.table.header_fill.clone();
                look.header_text = s.table.header_text.clone();
            }
        }
        if let Some(own) = properties.and_then(|p| child(p, "tblBorders")) {
            borders = table_borders(Some(own));
        }
        look.border = borders.iter().flatten().next().cloned();

        let widths: Vec<f64> = child(node, "tblGrid")
            .into_iter()
            .flat_map(|g| g.children().collect::<Vec<_>>())
            .filter_map(|n| twips(attr(n, "w")))
            .collect();
        let rows = inside(node, "tr");
        let mut table = Table {
            widths,
            rows: Vec::new(),
            inset: properties
                .and_then(|p| path(p, &["tblCellMar", "left"]))
                .and_then(|n| twips(attr(n, "w"))),
        };
        // Row and place of the last cell of each column, which the next rows can extend.
        let mut above: HashMap<usize, (usize, usize)> = HashMap::new();
        for (y, row) in rows.iter().enumerate() {
            let cells = inside(*row, "tc");
            let last = cells.len().saturating_sub(1);
            let (mut column, mut left) = (0usize, 0.0);
            let outer = self.cell_left;
            let mut line = Vec::new();
            for (x, cell) in cells.iter().enumerate() {
                let p = child(*cell, "tcPr");
                let own = p.and_then(|p| child(p, "tcBorders"));
                let side = |names: [&str; 2], outer: usize, inner: usize, edge: bool| {
                    let direct = own.and_then(|b| names.iter().find_map(|n| child(b, n)));
                    match direct {
                        Some(node) => border(Some(node)),
                        None => borders[if edge { outer } else { inner }].clone(),
                    }
                };
                let strokes = [
                    side(["top", "top"], 0, 4, y == 0),
                    side(["right", "end"], 1, 5, x == last),
                    side(["bottom", "bottom"], 2, 4, y + 1 == rows.len()),
                    side(["left", "start"], 3, 5, x == 0),
                ];
                let mut fill = shading(p);
                if y == 0 {
                    fill = fill.or_else(|| look.header_fill.clone());
                }
                let span = number(
                    p.and_then(|p| child(p, "gridSpan"))
                        .and_then(|n| attr(n, "val")),
                )
                .map_or(1, |v| v as usize)
                .max(1);
                self.cell_left = outer + left;
                let own = table.widths.iter().skip(column).take(span.min(MAX_COLUMNS));
                left += own.sum::<f64>();
                let start = column;
                column = column.saturating_add(span);
                let merge = p.and_then(|p| child(p, "vMerge"));
                if merge.is_some_and(|n| !matches!(attr(n, "val"), Some("restart"))) {
                    let first = above.get(&start).and_then(|(from, x)| {
                        let tall = table.rows.get_mut(*from)?.get_mut(*x)?;
                        (tall.span == span && from + tall.rows == y).then_some(tall)
                    });
                    // The content of the next ones is not shown.
                    if let Some(tall) = first {
                        tall.rows += 1;
                        let [_, _, bottom, _] = strokes;
                        tall.strokes[2] = bottom;
                        continue;
                    }
                }
                if merge.is_some() {
                    above.insert(start, (y, line.len()));
                } else {
                    above.remove(&start);
                }
                line.push(Cell {
                    blocks: self.nested(*cell, rels),
                    fill,
                    strokes,
                    valign: valign(
                        p.and_then(|p| child(p, "vAlign"))
                            .and_then(|n| attr(n, "val")),
                    ),
                    span,
                    rows: 1,
                });
            }
            self.cell_left = outer;
            table.rows.push(line);
        }
        self.images.check_table(&mut table);
        if self.in_body && self.table.is_none() {
            self.table = table_look(&table)
                .map(|own| TableStyle {
                    header_text: own.header_text.or(look.header_text),
                    ..own
                })
                .filter(has_look);
        }
        table
    }
}

/// Whether the versions of an element are paragraphs or tables.
fn holds_blocks(node: Node) -> bool {
    let parts = node.children().flat_map(|n| n.children());
    let mut names = parts.map(|n| n.tag_name().name());
    names.any(|name| matches!(name, "p" | "tbl" | "sdt"))
}

/// Rows of a table or cells of a row, also when a control or a revision holds them.
fn inside<'a, 'i>(parent: Node<'a, 'i>, name: &str) -> Vec<Node<'a, 'i>> {
    let mut found = Vec::new();
    let mut holders = vec![parent.children()];
    while let Some(nodes) = holders.last_mut() {
        let Some(node) = nodes.next() else {
            holders.pop();
            continue;
        };
        if node.has_tag_name_local(name) {
            found.push(node);
        } else if [
            "sdt",
            "sdtContent",
            "customXml",
            "ins",
            "moveTo",
            "smartTag",
        ]
        .iter()
        .any(|holder| node.has_tag_name_local(holder))
        {
            holders.push(node.children());
        }
    }
    found
}

/// Fields inside each other. Real ones have two or three levels.
const MAX_FIELDS: usize = 50;

/// Field being read.
struct OpenField {
    /// Its instruction.
    text: String,
    /// Index of its first result run.
    start: usize,
    /// Whether the result has started.
    result: bool,
    /// What a form shows, when it is not a text.
    form: Option<String>,
}

/// Value of a box to tick or of a list, in the forms of the first versions of Word.
fn form_value(data: Node) -> Option<String> {
    if let Some(tick) = child(data, "checkBox") {
        let ticked = child(tick, "checked").or_else(|| child(tick, "default"));
        let ticked = on(ticked) == Some(true);
        return Some(if ticked { "☒" } else { "☐" }.to_string());
    }
    let list = child(data, "ddList")?;
    let index = child(list, "result").or_else(|| child(list, "default"));
    let index = index
        .and_then(|n| attr(n, "val")?.parse().ok())
        .unwrap_or(0);
    let mut entries = list
        .children()
        .filter(|n| n.has_tag_name_local("listEntry"));
    Some(attr(entries.nth(index)?, "val")?.to_string())
}

fn on_value(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true" | "on"))
}

/// Paragraph being read, and what its next runs depend on.
struct Text {
    line: Inline,
    base: TextStyle,
    /// Look of the current run.
    style: TextStyle,
    /// Fields being read, each one inside the previous one.
    fields: Vec<OpenField>,
}

impl Text {
    fn new(line: Inline, base: TextStyle) -> Self {
        Text {
            line,
            style: base.clone(),
            base,
            fields: Vec::new(),
        }
    }

    fn push(&mut self, text: &str, style: &TextStyle) {
        let run = Run::Text(text.to_string(), style.clone());
        self.line.par.runs.push(run);
    }
}

/// Replaces the runs from `start` with a field that keeps their look.
fn replace_runs(runs: &mut Vec<Run>, start: usize, field: &str) {
    let start = start.min(runs.len());
    let style = runs[start..].iter().find_map(|r| match r {
        Run::Text(_, style) | Run::Field(_, style) => Some(style.clone()),
        _ => None,
    });
    if let Some(style) = style {
        runs.truncate(start);
        runs.push(Run::Field(field.to_string(), style));
    }
}

/// Replaces the first text paragraph with a field and drops the others.
fn replace_text(blocks: &mut [Block], field: &str) {
    let mut done = false;
    for block in blocks {
        match block {
            Block::Par(par) if done => par.runs.clear(),
            Block::Par(par) => {
                replace_runs(&mut par.runs, 0, field);
                done = matches!(par.runs.first(), Some(Run::Field(..)));
            }
            _ => {}
        }
    }
}

/// Settings of a section that have no place in the template.
fn lost(section: Node, first: bool) -> Lost {
    let borders = child(section, "pgBorders");
    let mut borders = borders.into_iter().flat_map(|n| n.children());
    let columns = child(section, "cols");
    let count = number(columns.and_then(|n| attr(n, "num"))).unwrap_or(1.0);
    let numbers = child(section, "pgNumType");
    let start = number(numbers.and_then(|n| attr(n, "start")));
    let format = numbers.and_then(|n| attr(n, "fmt"));
    Lost {
        borders: borders.any(|n| border(Some(n)).is_some()),
        columns: count > 1.0,
        number_format: format.is_some_and(|f| f != "decimal"),
        // The numbers of the template start at 1 on the first page.
        number_start: start.is_some_and(|start| !first || start != 1.0),
    }
}

fn read_page(node: Node) -> Page {
    let size = child(node, "pgSz");
    let margin = child(node, "pgMar");
    let get = |n: Option<Node>, key: &str, default: f64| {
        twips(n.and_then(|n| attr(n, key))).unwrap_or(default)
    };
    // A negative margin is a fixed one.
    let side = |key: &str| get(margin, key, 72.0).abs();
    let (mut width, mut height) = (get(size, "w", 595.3), get(size, "h", 841.9));
    let mut margins = [side("top"), side("right"), side("bottom"), side("left")];
    if width > height {
        // The template starts from portrait pages.
        (width, height) = (height, width);
        margins.rotate_right(1);
    }
    margins[3] += get(margin, "gutter", 0.0);
    Page {
        width,
        height,
        margins,
        header: get(margin, "header", 35.4),
        footer: get(margin, "footer", 35.4),
    }
}

/// Position on the page, and whether it is fixed (or follows the text).
fn position(node: Option<Node>, page: &Page, size: f64, horizontal: bool) -> (f64, bool) {
    let Some(node) = node else {
        return (0.0, false);
    };
    let relative = attr(node, "relativeFrom").unwrap_or("");
    let [top, right, bottom, left] = page.margins;
    let (total, before, after) = if horizontal {
        (page.width, left, right)
    } else {
        (page.height, top, bottom)
    };
    let (start, length) = match relative {
        "page" => (0.0, total),
        "leftMargin" | "topMargin" | "insideMargin" => (0.0, before),
        "rightMargin" | "bottomMargin" | "outsideMargin" => (total - after, after),
        _ => (before, total - before - after),
    };
    let fixed = horizontal || !matches!(relative, "paragraph" | "line" | "");
    let offset = |name: &str| child(node, name).and_then(|n| number(n.text()));
    let place = if let Some(name) = child(node, "align").and_then(|n| n.text()) {
        start
            + match name.trim() {
                "center" => (length - size) / 2.0,
                "right" | "bottom" | "outside" => length - size,
                _ => 0.0,
            }
    } else if let Some(percent) = offset("pctPosHOffset").or_else(|| offset("pctPosVOffset")) {
        start + length * percent / 100_000.0
    } else {
        // Relative to the text, the start is the paragraph itself.
        (if fixed { start } else { 0.0 }) + offset("posOffset").unwrap_or(0.0) / EMU
    };
    (place, fixed)
}

fn rotation(transform: Option<Node>) -> f64 {
    number(transform.and_then(|n| attr(n, "rot"))).unwrap_or(0.0) / 60_000.0
}

fn geometry(properties: Option<Node>, width: f64, height: f64) -> Shape {
    if let Some(custom) = properties.and_then(|p| path(p, &["custGeom", "pathLst", "path"])) {
        let get = |key| number(attr(custom, key)).filter(|v| *v > 0.0);
        let (Some(w), Some(h)) = (get("w"), get("h")) else {
            return Shape::Rect;
        };
        let mut segments = Vec::new();
        for command in custom.children().filter(Node::is_element) {
            let points: Vec<Point> = command
                .children()
                .filter_map(|p| Some((number(attr(p, "x"))? / w, number(attr(p, "y"))? / h)))
                .collect();
            match (command.tag_name().name(), points.as_slice()) {
                ("moveTo", [p]) => segments.push(Segment::Move(*p)),
                ("lnTo", [p]) => segments.push(Segment::Line(*p)),
                ("cubicBezTo", [a, b, c]) => segments.push(Segment::Cubic(*a, *b, *c)),
                ("quadBezTo", [a, b]) => segments.push(Segment::Cubic(*a, *a, *b)),
                ("close", _) => segments.push(Segment::Close),
                // Points computed by formulas are not evaluated.
                _ => return Shape::Rect,
            }
        }
        return Shape::Path(segments);
    }
    let preset = properties
        .and_then(|p| child(p, "prstGeom"))
        .and_then(|n| attr(n, "prst"))
        .unwrap_or("rect");
    let handles = properties.and_then(|p| path(p, &["prstGeom", "avLst"]));
    let handle = |name: &str| {
        let mut handles = handles?.children();
        let handle = handles.find(|n| attr(*n, "name") == Some(name))?;
        number(attr(handle, "fmla")?.strip_prefix("val ")).map(|v| v / 100_000.0)
    };
    let shape = preset::outline(preset, handle, width, height);
    shape
        .or_else(|| known_shape(preset, width.min(height)))
        .unwrap_or(Shape::Rect)
}

/// Top, right, bottom, left, inner horizontal, inner vertical.
fn table_borders(node: Option<Node>) -> [Stroke; 6] {
    let get = |a: &str, b: &str| border(node.and_then(|n| child(n, a).or_else(|| child(n, b))));
    [
        get("top", "top"),
        get("right", "end"),
        get("bottom", "bottom"),
        get("left", "start"),
        get("insideH", "insideH"),
        get("insideV", "insideV"),
    ]
}

/// Fonts embedded in the document. Their first 32 bytes are masked with a key.
fn embedded_fonts(package: &mut Package, xml: &str, rels: &Rels) -> Option<Vec<(String, Vec<u8>)>> {
    let doc = package.parse(xml).ok()?;
    let mut fonts = Vec::new();
    let mut files = HashSet::new();
    for font in doc.descendants().filter(|n| n.has_tag_name_local("font")) {
        let name = attr(font, "name").and_then(slug).unwrap_or_default();
        for kind in ["Regular", "Bold", "Italic", "BoldItalic"] {
            let Some(node) = child(font, &format!("embed{kind}")) else {
                continue;
            };
            let key: Vec<u8> = attr(node, "fontKey")
                .unwrap_or("")
                .chars()
                .filter(char::is_ascii_hexdigit)
                .filter_map(|c| c.to_digit(16).map(|d| d as u8))
                .collect::<Vec<_>>()
                .chunks(2)
                .map(|pair| pair[0] * 16 + pair.get(1).copied().unwrap_or(0))
                .rev()
                .collect();
            let data = attr(node, "id")
                .and_then(|id| rels.get(id))
                .and_then(|target| package.bytes(target));
            let (Some(mut data), 16) = (data, key.len()) else {
                continue;
            };
            for (i, byte) in data.iter_mut().take(32).enumerate() {
                *byte ^= key[i % 16];
            }
            let kind = kind.to_lowercase();
            let mut file = format!("fonts/{name}-{kind}.ttf");
            if !files.insert(file.clone()) {
                file = format!("fonts/{name}-{kind}-{}.ttf", fonts.len() + 1);
                files.insert(file.clone());
            }
            fonts.push((file, data));
        }
    }
    Some(fonts)
}

trait LocalName {
    fn has_tag_name_local(&self, name: &str) -> bool;
}

impl LocalName for Node<'_, '_> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }
}
