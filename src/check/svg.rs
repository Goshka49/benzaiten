//! Size of an SVG image once its references are followed.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::Instant;

use roxmltree::{Document, Node, NodeId, ParsingOptions};
use simplecss::{AttributeOperator, DeclarationTokenizer, PseudoClass, StyleSheet};
use typst::foundations::Bytes;
use typst::visualize::ExchangeFormat;

use super::address::{cleaned, data_bytes, strip_scheme};
use super::{filters, inflate, is_huge, pixels, Problem};
use crate::compile;
use crate::office::is_reasonable;

/// Size of the drawing, about in bytes, each element with all that it leads to. The
/// memory that it takes to write the PDF is a few times larger.
const MAX_COST: u64 = 400_000_000;

/// What an element takes, whatever it holds.
const ELEMENT: u64 = 500;

/// What a letter of a text takes: it is a shape with its lines.
const LETTER: u64 = 250;

/// Elements inside each other, once the references are followed.
const MAX_HEIGHT: u32 = 150;

/// SVG images inside each other.
const MAX_LEVEL: u32 = 4;

/// Elements and texts of a file. The library stops at one million elements.
const MAX_NODES: u32 = 4_000_000;

/// Steps to compare the elements with the rules of the styles.
const MAX_STEPS: u64 = 100_000_000;

/// Pixels of all the images that it holds.
const MAX_PIXELS: u64 = 500_000_000;

pub(super) fn check(data: &Bytes, end: Instant) -> Result<(), Problem> {
    let content = inflate(data)?;
    let text = std::str::from_utf8(&content).map_err(|_| Problem::Broken)?;
    let shared = Shared {
        end,
        steps: Cell::new(0),
        pixels: Cell::new(0),
    };
    if weight(text, 0, &shared)?.cost > MAX_COST {
        return Err(Problem::TooLarge);
    }
    drop(content);
    let image = compile::whole_svg(data.clone()).ok_or(Problem::Broken)?;
    filters::check(image.tree())
}

/// Whether the entities of an XML file would make it much larger, or call each
/// other. Drawing programs write a few short ones.
fn has_large_entities(text: &str) -> bool {
    const START: &str = "<!ENTITY";
    /// Size of all that they add, in bytes.
    const MAX: usize = 1_000_000;

    let mut sizes: HashMap<&str, usize> = HashMap::new();
    for (at, _) in text.match_indices(START) {
        let rest = text[at + START.len()..].trim_start();
        let Some((name, rest)) = rest.split_once(char::is_whitespace) else {
            return true;
        };
        let rest = rest.trim_start();
        // The others are in another file, which is never read.
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let Some((value, _)) = rest[1..].split_once(quote) else {
            return true;
        };
        let usual = ["#", "lt;", "gt;", "amp;", "quot;", "apos;"];
        let mut calls = value.split('&').skip(1);
        if calls.any(|call| !usual.iter().any(|name| call.starts_with(name))) {
            return true;
        }
        let size = sizes.entry(name).or_default();
        *size = value.len().max(*size);
    }
    if sizes.is_empty() {
        return false;
    }
    let mut added = 0usize;
    for (at, _) in text.match_indices('&') {
        let rest = &text[at + 1..];
        let end = rest.find([';', '&', '<']).unwrap_or(rest.len());
        added = added.saturating_add(sizes.get(&rest[..end]).copied().unwrap_or(0));
    }
    added > MAX
}

/// Elements that show an image.
pub(crate) const IMAGES: &[&str] = &["image", "feImage"];

/// Those that can show something of another file. A link that a reader can click
/// does not.
pub(crate) const LINKS: &[&str] = &["image", "feImage", "use"];

/// Whether an address is one of another file.
pub(crate) fn is_file(address: &str) -> bool {
    !address.starts_with('#') && strip_scheme(address, "data:").is_none()
}

/// Addresses in these elements of an SVG, which is already checked.
pub(crate) fn addresses(content: &[u8], elements: &[&str]) -> Vec<String> {
    let text = std::str::from_utf8(content).unwrap_or_default();
    let options = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let Ok(document) = Document::parse_with_options(text, options) else {
        return Vec::new();
    };
    let nodes = document.descendants();
    let nodes = nodes.filter(|node| elements.contains(&node.tag_name().name()));
    let links = nodes.flat_map(|node| node.attributes().filter(|link| link.name() == "href"));
    links.map(|link| cleaned(link.value())).collect()
}

/// What an image and those inside it use together.
struct Shared {
    end: Instant,
    steps: Cell<u64>,
    pixels: Cell<u64>,
}

/// Size and height of the drawing of an SVG file.
fn weight(text: &str, level: u32, shared: &Shared) -> Result<Weight, Problem> {
    if has_large_entities(text) || !is_reasonable(text) {
        return Err(Problem::TooLarge);
    }
    let options = ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_NODES,
        ..Default::default()
    };
    let document = Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => Problem::TooLarge,
        _ => Problem::Broken,
    })?;
    Drawing::new(&document, level, shared)?.weight()
}

/// Links that the elements inside follow too: colors, then the marks of the lines.
const INHERITED: [&str; 5] = ["fill", "stroke", "marker-start", "marker-end", "marker-mid"];
/// Place of the marks in this list, then of the one of each point.
const MARKS: usize = 2;
const MIDDLE: usize = 4;

struct Element<'a> {
    tag: &'a str,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Links by name, except those of `INHERITED`.
    links: Vec<(&'a str, &'a str)>,
    /// Those of `INHERITED`, as places in `Drawing::lists`.
    inherited: [usize; 5],
    size: u64,
    /// Elements inside each other in the images that it holds.
    height: u32,
    points: u64,
    /// Letters of its own text: each one is drawn alone, with the pattern of its color.
    letters: u64,
}

/// What an element takes, with all that it leads to.
#[derive(Clone, Copy, Default)]
struct Weight {
    cost: u64,
    /// Elements that are drawn, points of their lines, and elements that repeat
    /// others.
    shapes: u64,
    points: u64,
    copies: u64,
    height: u32,
}

impl Weight {
    fn add(&mut self, cost: u64) {
        self.cost = self.cost.saturating_add(cost);
    }

    fn include(&mut self, other: Self) {
        self.add(other.cost);
        self.shapes = self.shapes.saturating_add(other.shapes);
        self.points = self.points.saturating_add(other.points);
        self.copies = self.copies.saturating_add(other.copies);
        self.height = self.height.max(other.height);
    }
}

#[derive(Clone, Copy)]
enum State {
    New,
    /// Its content is being weighed.
    Open,
    Done(Weight),
}

struct Drawing<'a> {
    elements: Vec<Element<'a>>,
    states: Vec<State>,
    names: HashMap<&'a str, Vec<usize>>,
    /// Lists of links. The first one is empty.
    lists: Vec<Vec<&'a str>>,
    /// Lines inside the mark that they have, with it.
    own_marks: Vec<(usize, usize)>,
}

impl<'a> Drawing<'a> {
    fn new(document: &'a Document<'a>, level: u32, shared: &Shared) -> Result<Self, Problem> {
        let mut sheet = StyleSheet::new();
        for style in document.descendants().filter(|n| is(*n, "style")) {
            let text = style.text().unwrap_or_default();
            sheet.parse_more(text);
            // The rules are sorted each time.
            take_steps(shared, sheet.rules.len() as u64)?;
        }
        let mut drawing = Self {
            elements: Vec::new(),
            states: Vec::new(),
            names: HashMap::new(),
            lists: vec![Vec::new()],
            own_marks: Vec::new(),
        };
        let mut places: HashMap<NodeId, usize> = HashMap::new();
        for node in document.descendants().filter(Node::is_element) {
            let place = drawing.elements.len();
            places.insert(node.id(), place);
            let parent = node.parent().and_then(|n| places.get(&n.id()).copied());
            if let Some(parent) = parent {
                drawing.elements[parent].children.push(place);
            }
            drawing.read(node, parent, &sheet, level, shared)?;
        }
        drawing.states = vec![State::New; drawing.elements.len()];
        Ok(drawing)
    }

    /// Reads an element, whose parent is known.
    fn read(
        &mut self,
        node: Node<'a, 'a>,
        parent: Option<usize>,
        sheet: &StyleSheet<'a>,
        level: u32,
        shared: &Shared,
    ) -> Result<(), Problem> {
        let place = self.elements.len();
        let before = shared.steps.get();
        let mut size = ELEMENT;
        let mut values: Vec<(&'a str, &'a str)> = Vec::new();
        for attribute in node.attributes() {
            let (name, value) = (attribute.name(), attribute.value());
            size += (name.len() + value.len()) as u64;
            match name {
                "id" => self.names.entry(value).or_default().push(place),
                "style" => values.extend(
                    DeclarationTokenizer::from(value)
                        .map(|declared| (declared.name, declared.value)),
                ),
                // The numbers take more than their digits.
                "d" | "points" => size += 2 * value.len() as u64,
                _ => values.push((name, value)),
            }
        }
        for rule in &sheet.rules {
            if rule.selector.matches(&Styled { node, shared }) {
                for declared in &rule.declarations {
                    size += (ELEMENT / 10) + declared.value.len() as u64;
                    values.push((declared.name, declared.value));
                }
            }
            take_steps(shared, 1)?;
        }
        size += shared.steps.get() - before;

        let tag = node.tag_name().name();
        let mut links: Vec<(&'a str, &'a str)> = Vec::new();
        let mut inherited = parent.map_or([0; 5], |parent| self.elements[parent].inherited);
        let mut declared: [Option<Vec<&'a str>>; 5] = Default::default();
        for (name, value) in values {
            if name == "href" {
                if let Some(to) = value.trim().strip_prefix('#') {
                    links.push((name, to));
                }
                continue;
            }
            if name == "marker" {
                for list in &mut declared[MARKS..] {
                    list.get_or_insert_default().extend(targets(value));
                }
            } else if let Some(i) = INHERITED.iter().position(|known| *known == name) {
                if value.trim() != "inherit" {
                    declared[i].get_or_insert_default().extend(targets(value));
                }
            } else if value.trim() == "inherit" {
                let above = parent.map_or(&[][..], |parent| &self.elements[parent].links);
                links.extend(above.iter().filter(|(known, _)| *known == name));
            } else {
                links.extend(targets(value).map(|to| (name, to)));
            }
        }
        for (list, own) in inherited.iter_mut().zip(declared) {
            if let Some(own) = own {
                *list = if own.is_empty() { 0 } else { self.lists.len() };
                if !own.is_empty() {
                    self.lists.push(own);
                }
            }
        }

        let mut letters = 0;
        if matches!(tag, "text" | "tspan" | "textPath" | "tref") {
            // Each letter is a shape.
            let texts = node.children().filter(Node::is_text);
            let length: usize = texts.filter_map(|n| n.text()).map(str::len).sum();
            letters = length as u64;
            size += LETTER * letters;
        }
        let mut height = 0;
        if matches!(tag, "image" | "feImage") {
            let shown = shown(node, level, shared)?;
            size = size.saturating_add(shown.cost);
            height = shown.height;
        }
        let points = ["d", "points"].map(|name| node.attribute(name).map_or(0, count_numbers));
        self.elements.push(Element {
            tag,
            parent,
            children: Vec::new(),
            links,
            inherited,
            size,
            height,
            // The other shapes have a few ones.
            points: 16 + points.iter().sum::<u64>(),
            letters,
        });
        Ok(())
    }

    fn weight(&mut self) -> Result<Weight, Problem> {
        if self.elements.is_empty() {
            return Err(Problem::Broken);
        }
        let mut whole = self.weigh(0, 0)?;
        for (line, mark) in std::mem::take(&mut self.own_marks) {
            // The line is without its mark there, but not where it is repeated.
            let more = self.weigh(mark, 0)?.cost;
            let points = self.elements[line].points;
            let times = points.saturating_mul(whole.copies);
            whole.add(more.saturating_mul(times));
        }
        Ok(whole)
    }

    /// The elements that have this name, except the gradients: they are shared.
    fn named(&self, name: &str) -> impl Iterator<Item = usize> + use<'_, 'a> {
        let found = self.names.get(name).into_iter().flatten().copied();
        found.filter(|to| !self.elements[*to].tag.ends_with("Gradient"))
    }

    /// Weight of the heaviest element with one of these names.
    fn heaviest(&mut self, list: usize, depth: u32) -> Result<Weight, Problem> {
        let mut heaviest = Weight::default();
        for at in 0..self.lists[list].len() {
            let name = self.lists[list][at];
            for to in self.named(name).collect::<Vec<_>>() {
                let weight = self.weigh(to, depth)?;
                heaviest.height = heaviest.height.max(weight.height);
                if weight.cost > heaviest.cost {
                    heaviest = Weight {
                        height: heaviest.height,
                        ..weight
                    };
                }
            }
        }
        Ok(heaviest)
    }

    fn weigh(&mut self, place: usize, depth: u32) -> Result<Weight, Problem> {
        match self.states[place] {
            State::Done(weight) => return Ok(weight),
            State::Open => return Err(Problem::Circle),
            State::New if depth > MAX_HEIGHT => return Err(Problem::TooLarge),
            State::New => self.states[place] = State::Open,
        }
        let depth = depth + 1;
        let mut weight = Weight {
            cost: self.elements[place].size,
            height: self.elements[place].height,
            ..Weight::default()
        };
        for at in 0..self.elements[place].children.len() {
            let child = self.elements[place].children[at];
            weight.include(self.weigh(child, depth)?);
        }
        let tag = self.elements[place].tag;
        let is_copy = tag == "use";
        for at in 0..self.elements[place].links.len() {
            let (name, to) = self.elements[place].links[at];
            let is_address = name == "href";
            // One that a reader clicks shows nothing.
            if is_address && matches!(tag, "a" | "image") {
                continue;
            }
            let found: Vec<usize> = if is_address {
                // A gradient can start from another one.
                self.names.get(to).cloned().unwrap_or_default()
            } else {
                self.named(to).collect()
            };
            for to in found {
                let other = self.weigh(to, depth)?;
                if is_address && is_copy {
                    weight.include(other);
                } else {
                    weight.add(other.cost);
                    weight.copies = weight.copies.saturating_add(other.copies);
                    weight.height = weight.height.max(other.height);
                }
            }
        }
        if is_copy || tag == "feImage" {
            weight.copies = weight.copies.saturating_add(1);
        }
        let is_shape = matches!(
            tag,
            "path"
                | "rect"
                | "circle"
                | "ellipse"
                | "line"
                | "polyline"
                | "polygon"
                | "text"
                | "tspan"
                | "textPath"
                | "tref"
        );
        if is_shape {
            let shapes = 1 + self.elements[place].letters;
            weight.shapes = weight.shapes.saturating_add(shapes);
            weight.points = weight.points.saturating_add(self.elements[place].points);
        }
        if is_shape || is_copy {
            self.weigh_inherited(place, depth, &mut weight)?;
        }
        weight.height += 1;
        if weight.height > MAX_HEIGHT {
            return Err(Problem::TooLarge);
        }
        self.states[place] = State::Done(weight);
        Ok(weight)
    }

    /// Adds the patterns of the colors and the marks of the lines, for each shape.
    fn weigh_inherited(
        &mut self,
        place: usize,
        depth: u32,
        weight: &mut Weight,
    ) -> Result<(), Problem> {
        let (shapes, points) = (weight.shapes, weight.points);
        let lists = self.elements[place].inherited;
        let mut colors = 0u64;
        for list in &lists[..MARKS] {
            let color = self.heaviest(*list, depth)?;
            colors = colors.saturating_add(color.cost);
            weight.height = weight.height.max(color.height);
        }
        weight.add(colors.saturating_mul(shapes));
        for (i, list) in lists.iter().enumerate().skip(MARKS) {
            if self.is_own_mark(place, *list) {
                continue;
            }
            let mark = self.heaviest(*list, depth)?;
            // It can take the colors of the line.
            let one = mark.cost.saturating_add(colors.saturating_mul(mark.shapes));
            let count = if i == MIDDLE { points } else { shapes };
            weight.add(one.saturating_mul(count));
            weight.height = weight.height.max(mark.height);
        }
        Ok(())
    }

    /// Whether an element is inside the mark that it has: it is drawn without it.
    fn is_own_mark(&mut self, place: usize, list: usize) -> bool {
        let [name] = self.lists[list][..] else {
            return false;
        };
        let Some([mark]) = self.names.get(name).map(|found| &found[..]) else {
            return false;
        };
        let mark = *mark;
        let above = |place: &usize| self.elements[*place].parent;
        let inside = std::iter::successors(Some(place), above).any(|place| place == mark);
        if inside {
            self.own_marks.push((place, mark));
        }
        inside
    }
}

fn is(node: Node, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

/// Names of the elements in the `url(#name)` of a value.
fn targets(value: &str) -> impl Iterator<Item = &str> {
    let quotes = |c: char| c.is_whitespace() || matches!(c, '(' | '"' | '\'');
    value.split("url").skip(1).filter_map(move |rest| {
        let rest = rest.trim_start_matches(quotes).strip_prefix('#')?;
        // A name between quotes can have spaces.
        let end = rest.find(['"', '\'', ')']).unwrap_or(rest.len());
        Some(rest[..end].trim_end())
    })
}

/// Numbers in a list of points, at least as many as there are points.
fn count_numbers(list: &str) -> u64 {
    let mut count = 0;
    let mut inside = false;
    let mut has_dot = false;
    for byte in list.bytes() {
        let starts = match byte {
            b'0'..=b'9' => !inside,
            b'.' => !inside || has_dot,
            _ => false,
        };
        if starts {
            count += 1;
            has_dot = false;
        }
        inside = matches!(byte, b'0'..=b'9' | b'.');
        has_dot = inside && (has_dot || byte == b'.');
    }
    count
}

/// What the image of an element takes.
fn shown(node: Node, level: u32, shared: &Shared) -> Result<Weight, Problem> {
    let mut all = Weight::default();
    for attribute in node.attributes().filter(|a| a.name() == "href") {
        let address = cleaned(attribute.value());
        let Some(url) = strip_scheme(&address, "data:") else {
            continue;
        };
        let data = data_bytes(url).map_err(|_| Problem::TooLarge)?;
        all.add(data.len() as u64);
        if ExchangeFormat::detect(&data).is_some() {
            shared
                .pixels
                .set(shared.pixels.get().saturating_add(pixels(&data)));
            if is_huge(&data) || shared.pixels.get() > MAX_PIXELS {
                return Err(Problem::TooLarge);
            }
            continue;
        }
        // What is not a drawing is not shown.
        let content = match inflate(&data) {
            Err(Problem::Broken) => continue,
            content => content?,
        };
        all.add(content.len() as u64);
        let Ok(text) = std::str::from_utf8(&content) else {
            continue;
        };
        if level == MAX_LEVEL {
            return Err(Problem::TooLarge);
        }
        match weight(text, level + 1, shared) {
            Err(Problem::Broken) => {}
            other => all.include(other?),
        }
    }
    Ok(all)
}

/// Counts steps. Too many end the check.
fn take_steps(shared: &Shared, count: u64) -> Result<(), Problem> {
    shared.steps.set(shared.steps.get().saturating_add(count));
    if shared.steps.get() > MAX_STEPS || Instant::now() > shared.end {
        return Err(Problem::TooLarge);
    }
    Ok(())
}

/// Element that is compared with the rules of the styles.
struct Styled<'a, 's> {
    node: Node<'a, 'a>,
    shared: &'s Shared,
}

impl Styled<'_, '_> {
    /// False when there were too many steps: nothing else is compared.
    fn step(&self) -> bool {
        let steps = &self.shared.steps;
        steps.set(steps.get().saturating_add(1));
        steps.get() <= MAX_STEPS
    }
}

impl simplecss::Element for Styled<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        let node = self.node.parent_element().filter(|_| self.step())?;
        Some(Self { node, ..*self })
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let node = self.node.prev_sibling_element().filter(|_| self.step())?;
        Some(Self { node, ..*self })
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.step() && self.node.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator) -> bool {
        let value = self.node.attribute(name).filter(|_| self.step());
        value.is_some_and(|value| {
            // A long list of classes takes more.
            let steps = &self.shared.steps;
            steps.set(steps.get().saturating_add(value.len() as u64 / 16));
            operator.matches(value)
        })
    }

    fn pseudo_class_matches(&self, class: PseudoClass) -> bool {
        self.step()
            && class == PseudoClass::FirstChild
            && self.node.prev_sibling_element().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_found_in_a_value() {
        let found = |value| targets(value).collect::<Vec<_>>();
        assert_eq!(found("url(#a)"), ["a"]);
        assert_eq!(found(" url( '#a b' ) url(#c) #fff"), ["a b", "c"]);
        assert_eq!(found("blur(2) url(b.svg#a)"), [""; 0]);
        assert_eq!(found("#fff"), [""; 0]);
    }

    #[test]
    fn numbers_are_counted() {
        for (list, count) in [("M0 0h1.5-2v.5.5z", 6), ("", 0), ("1,2 3e4", 4)] {
            assert_eq!(count_numbers(list), count, "{list}");
        }
    }

    #[test]
    fn only_long_entities_are_refused() {
        let doc = |entity: &str, calls: usize| {
            format!(
                "<!DOCTYPE svg [<!ENTITY a {entity}>]><svg>{}</svg>",
                "&a;".repeat(calls)
            )
        };
        assert!(!has_large_entities("<!DOCTYPE svg><svg>&amp;</svg>"));
        assert!(!has_large_entities(&doc("\"http://ns.adobe.com/\"", 900)));
        assert!(!has_large_entities(&doc("SYSTEM \"a.txt\"", 9)));
        assert!(has_large_entities(&doc(
            &format!("'{}'", "x".repeat(1000)),
            2000
        )));
        assert!(has_large_entities(&doc("'&b;&b;'", 1)));
        assert!(has_large_entities(&doc("'x", 1)));
    }
}
