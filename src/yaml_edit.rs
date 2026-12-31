//! One change in the text of a `template.yaml`: the comments, the order and the
//! layout of the user stay.
//!
//! The text is changed in place, then read again and compared with the expected
//! settings. When the small change does not give them, the group around it is
//! written again, then the next one, and at the end the whole file.

use std::collections::BTreeMap;
use std::ops::Range;

use anyhow::{bail, ensure, Result};
use yaml_rust2::parser::{Event, Parser};
use yaml_rust2::scanner::{Marker, Scanner, TScalarStyle, Token, TokenType};

use crate::meta::{self, Metadata, Value};

type Map = Vec<(String, Value)>;

/// Same limit as when the settings are read.
const MAX_DEPTH: usize = 50;

/// Changes the setting at `path`, a list of keys such as `headings`, `level-1`,
/// `size`. The groups that are missing are created.
///
/// `None` removes the key, and the groups left empty.
pub fn set(text: &str, path: &[&str], value: Option<&Value>) -> Result<String> {
    ensure!(!path.is_empty(), "no setting to change");
    ensure!(path.len() <= MAX_DEPTH, "too many groups inside each other");
    if let Some(value) = value {
        check_value(value, path.len())?;
    }
    let current = meta::parse_file(text)?;
    let mut expected = current.clone();
    match value {
        Some(value) => insert(&mut expected.0, path, value),
        None => while remove_one(&mut expected.0, path) {},
    }
    if same_map(&current.0, &expected.0) {
        return Ok(text.to_string());
    }

    let is_expected =
        |new: &String| meta::parse_file(new).is_ok_and(|m| same_map(&m.0, &expected.0));
    if let (Some(Value::Map(old)), Some(Value::Map(new))) = (find(&current.0, path), value) {
        if let Some(new) = merge(text, path, old, new).filter(is_expected) {
            return Ok(new);
        }
    }
    if let Some(new) = STYLES
        .iter()
        .find_map(|style| edit(text, path, value, *style).filter(is_expected))
    {
        return Ok(new);
    }
    for len in (1..path.len()).rev() {
        let Some(group) = find(&expected.0, &path[..len]) else {
            continue;
        };
        for style in STYLES {
            if let Some(new) = edit(text, &path[..len], Some(group), style).filter(is_expected) {
                return Ok(new);
            }
        }
    }
    match whole_file(text, &expected)
        .into_iter()
        .find(|new| is_expected(new))
    {
        Some(new) => Ok(new),
        None => bail!("`{}` cannot be written in this file", path.join(".")),
    }
}

/// Refuses what a YAML file cannot hold.
fn check_value(value: &Value, depth: usize) -> Result<()> {
    ensure!(depth <= MAX_DEPTH, "too many groups inside each other");
    match value {
        Value::Typst(_) => bail!("Typst code cannot be written in a settings file"),
        Value::List(items) => items.iter().try_for_each(|v| check_value(v, depth + 1)),
        Value::Map(map) => map.iter().try_for_each(|(_, v)| check_value(v, depth + 1)),
        _ => Ok(()),
    }
}

// The expected settings.

fn find<'a>(map: &'a Map, path: &[&str]) -> Option<&'a Value> {
    let (key, rest) = path.split_first()?;
    let value = &map.iter().find(|(k, _)| k == key)?.1;
    match value {
        _ if rest.is_empty() => Some(value),
        Value::Map(inner) => find(inner, rest),
        _ => None,
    }
}

fn insert(map: &mut Map, path: &[&str], value: &Value) {
    let Some((key, rest)) = path.split_first() else {
        return;
    };
    match map.iter_mut().find(|(k, _)| k == key) {
        Some((_, Value::Map(inner))) if !rest.is_empty() => insert(inner, rest, value),
        Some((_, old)) => *old = nested(rest, value),
        None => map.push((key.to_string(), nested(rest, value))),
    }
}

/// `value` inside new groups, one for each key of `path`.
fn nested(path: &[&str], value: &Value) -> Value {
    path.iter().rev().fold(value.clone(), |value, key| {
        Value::Map(vec![(key.to_string(), value)])
    })
}

/// Removes the first setting at `path`, with the groups that it leaves empty.
fn remove_one(map: &mut Map, path: &[&str]) -> bool {
    let Some((key, rest)) = path.split_first() else {
        return false;
    };
    let Some(index) = map.iter().position(|(k, _)| k == key) else {
        return false;
    };
    let is_left = match &mut map[index].1 {
        _ if rest.is_empty() => false,
        Value::Map(inner) => {
            if !remove_one(inner, rest) {
                return false;
            }
            !inner.is_empty()
        }
        _ => return false,
    };
    if !is_left {
        map.remove(index);
    }
    true
}

/// Same settings, in any order.
fn same_map(a: &Map, b: &Map) -> bool {
    fn sorted(map: &Map) -> Vec<&(String, Value)> {
        let mut entries: Vec<_> = map.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }
    a.len() == b.len()
        && sorted(a)
            .iter()
            .zip(sorted(b))
            .all(|(a, b)| a.0 == b.0 && same(&a.1, &b.1))
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(a), Value::Map(b)) => same_map(a, b),
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

/// Changes a group key by key, which keeps the comments inside.
fn merge(text: &str, path: &[&str], old: &Map, new: &Map) -> Option<String> {
    if old.is_empty() || new.is_empty() {
        return None;
    }
    let mut text = text.to_string();
    // The new keys come first: the group is never empty.
    let changed = new.iter().map(|(k, v)| (k, Some(v)));
    let removed = old
        .iter()
        .filter(|(k, _)| new.iter().all(|(n, _)| n != k))
        .map(|(k, _)| (k, None));
    for (key, value) in changed.chain(removed) {
        let path: Vec<&str> = path.iter().copied().chain([key.as_str()]).collect();
        text = set(&text, &path, value).ok()?;
    }
    Some(text)
}

// Writing of the values.

/// How the texts of several lines are written.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    /// `|`, then the lines.
    Lines,
    /// `"one\ntwo"`, which does not depend on what is around.
    Quoted,
}

const STYLES: [Style; 2] = [Style::Lines, Style::Quoted];

/// A value of a block map: what is written after `key:`, and the lines below.
struct Written {
    head: String,
    body: Vec<String>,
}

fn write(value: &Value, indent: usize, style: Style) -> Written {
    let mut body = Vec::new();
    let head = match value {
        Value::Map(map) if !map.is_empty() => {
            for (key, value) in map {
                body.extend(write_entry(key, value, indent + 2, style));
            }
            String::new()
        }
        Value::List(items) if items.iter().any(is_group) => {
            for item in items {
                body.extend(write_item(item, indent + 2, style));
            }
            String::new()
        }
        Value::Text(text) if style == Style::Lines && fits_lines(text) => {
            let pad = " ".repeat(indent + 2);
            body.extend(text.lines().map(|line| match line {
                "" => String::new(),
                _ => format!("{pad}{line}"),
            }));
            if text.ends_with('\n') { "|" } else { "|-" }.to_string()
        }
        Value::Text(text) => write_text(text, false),
        _ => write_flow(value),
    };
    Written { head, body }
}

fn is_group(value: &Value) -> bool {
    matches!(value, Value::Map(map) if !map.is_empty())
}

/// The lines of `key: value`.
fn write_entry(key: &str, value: &Value, indent: usize, style: Style) -> Vec<String> {
    let Written { head, body } = write(value, indent, style);
    let space = if head.is_empty() { "" } else { " " };
    let first = format!(
        "{}{}:{space}{head}",
        " ".repeat(indent),
        write_text(key, true)
    );
    std::iter::once(first).chain(body).collect()
}

/// The lines of one item of a list.
fn write_item(item: &Value, indent: usize, style: Style) -> Vec<String> {
    let dash = format!("{}- ", " ".repeat(indent));
    match item {
        Value::Map(map) if !map.is_empty() => {
            let mut lines: Vec<String> = map
                .iter()
                .flat_map(|(key, value)| write_entry(key, value, indent + 2, style))
                .collect();
            if let Some(first) = lines.first_mut() {
                *first = format!("{dash}{}", first.trim_start());
            }
            lines
        }
        _ => vec![format!("{dash}{}", write_flow(item))],
    }
}

/// The value on one line, as inside `{ }` and `[ ]`.
fn write_flow(value: &Value) -> String {
    match value {
        Value::Null | Value::Typst(_) => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Text(text) => write_text(text, true),
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(write_flow).collect();
            format!("[{}]", items.join(", "))
        }
        Value::Map(map) if map.is_empty() => "{}".to_string(),
        Value::Map(map) => {
            let entries: Vec<String> = map.iter().map(|(k, v)| flow_entry(k, v)).collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

fn flow_entry(key: &str, value: &Value) -> String {
    format!("{}: {}", write_text(key, true), write_flow(value))
}

fn write_text(text: &str, in_flow: bool) -> String {
    if is_plain(text, in_flow) {
        text.to_string()
    } else {
        quote(text)
    }
}

/// Whether a text needs no quotes, here and for the other readers of YAML.
fn is_plain(text: &str, in_flow: bool) -> bool {
    const WORDS: [&str; 7] = ["true", "false", "null", "yes", "no", "on", "off"];
    let mut chars = text.chars();
    let starts_well = match chars.next() {
        Some('-') => chars.next().is_some_and(|c| c.is_alphanumeric()),
        Some(c) => !"?:,[]{}#&*!|>'\"%@`~=".contains(c),
        None => false,
    };
    starts_well
        && text.trim() == text
        && !text.starts_with("...")
        && !WORDS.iter().any(|w| text.eq_ignore_ascii_case(w))
        && !text.contains(": ")
        && !text.ends_with(':')
        && !text.contains(" #")
        && !text.chars().any(is_special)
        && !(in_flow && (text.contains([',', '[', ']', '{', '}']) || text.ends_with(" -")))
}

/// Characters written as escapes: controls, line breaks and marks not seen.
fn is_special(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if is_special(c) => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether a text can be written as the lines under a `|`.
fn fits_lines(text: &str) -> bool {
    text.contains('\n')
        && !text.ends_with("\n\n")
        && !text.starts_with([' ', '\t', '\n'])
        && !text.chars().any(|c| c != '\n' && is_special(c))
        && text.split('\n').all(|line| clean_line(line) == line)
}

/// The part of a line that is read: see `meta::parse`.
fn clean_line(line: &str) -> &str {
    let text = line.trim_end();
    let is_break = !text.is_empty() && line[text.len()..].chars().all(|c| c == ' ');
    if is_break {
        line
    } else {
        text
    }
}

// Places of the settings in the text.

/// A value, and where it is in the text (in bytes).
struct Node {
    range: Range<usize>,
    shape: Shape,
}

enum Shape {
    /// Nothing is written.
    Empty,
    /// Text on the line, with or without quotes, or `[ ]`.
    Inline,
    /// Lines after `|` or `>`, which ends at `header_end`.
    Lines { header_end: usize },
    /// Items after `-`.
    Items,
    /// `{ a: 1 }`
    FlowMap(Vec<Entry>),
    /// One key per line.
    BlockMap(Vec<Entry>),
}

struct Entry {
    key: Key,
    value: Node,
}

struct Key {
    name: String,
    range: Range<usize>,
    /// Just after the `:`.
    colon: Option<usize>,
}

impl Key {
    fn end(&self) -> usize {
        self.colon.unwrap_or(self.range.end)
    }
}

impl Entry {
    fn start(&self) -> usize {
        self.key.range.start
    }

    fn end(&self) -> usize {
        self.value.range.end.max(self.key.end())
    }
}

/// The settings of a text with their places.
struct Tree {
    root: Option<Node>,
    /// End of the first YAML document, the only one that is read.
    end: usize,
}

/// A group that is being read, with the key of its next value.
struct Open {
    node: Node,
    key: Option<Key>,
}

struct TreeReader<'a> {
    text: &'a str,
    /// Place in the text of each character given to the parser.
    places: Vec<usize>,
    tokens: Vec<(usize, TokenType)>,
    /// Place of each `-`, by the one that the parser gives: after the spaces and the
    /// comment that follow.
    dashes: BTreeMap<usize, usize>,
    stack: Vec<Open>,
    root: Option<Node>,
}

fn read_tree(text: &str) -> Option<Tree> {
    let (clean, places) = clean(text);
    let mut reader = TreeReader {
        text,
        places,
        tokens: Vec::new(),
        dashes: BTreeMap::new(),
        stack: Vec::new(),
        root: None,
    };
    let mut last = 0;
    for Token(mark, kind) in Scanner::new(clean.chars()) {
        let mut place = reader.place(mark);
        match kind {
            // The start of a group is not where its first key is: the order of the
            // places would be lost.
            TokenType::BlockMappingStart => continue,
            TokenType::BlockEntry => {
                let start = line_start(text, place).max(last);
                let dash = start + text.get(start..place)?.find('-')?;
                reader.dashes.insert(place, dash);
                place = dash;
            }
            _ => {}
        }
        last = place;
        reader.tokens.push((place, kind));
    }
    let mut parser = Parser::new_from_str(&clean);
    loop {
        let (event, mark) = parser.next_token().ok()?;
        if matches!(event, Event::DocumentEnd | Event::StreamEnd) {
            let end = reader.place(mark);
            return Some(Tree {
                root: reader.root,
                end,
            });
        }
        reader.on_event(event, mark)?;
    }
}

/// The text given to the parser, as `meta::parse` does, and the place of each of
/// its characters in `text`.
fn clean(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len() + 1);
    let mut places = Vec::with_capacity(text.len() + 2);
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut start = text.len() - body.len();
    for full in body.split_inclusive('\n') {
        let line = full.strip_suffix('\n').unwrap_or(full);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let kept = clean_line(line);
        out.push_str(kept);
        out.push('\n');
        places.extend(kept.char_indices().map(|(i, _)| start + i));
        places.push(start + line.len());
        start += full.len();
    }
    (out, places)
}

impl TreeReader<'_> {
    fn place(&self, mark: Marker) -> usize {
        // The parser counts characters.
        let place = self.places.get(mark.index());
        place.copied().unwrap_or(self.text.len())
    }

    /// First token after this place.
    fn token_after(&self, place: usize) -> Option<&(usize, TokenType)> {
        let index = self.tokens.partition_point(|(p, _)| *p <= place);
        self.tokens.get(index)
    }

    fn on_event(&mut self, event: Event, mark: Marker) -> Option<()> {
        let place = self.place(mark);
        let is_flow = self.text.get(place..)?.starts_with(['{', '[']);
        match event {
            Event::MappingStart(..) if is_flow => self.open(place, Shape::FlowMap(Vec::new())),
            Event::MappingStart(..) => self.open(place, Shape::BlockMap(Vec::new())),
            // Items that are not further to the right than their key: the place is
            // the one of the first item.
            Event::SequenceStart(..) if self.dashes.contains_key(&place) && !self.in_items() => {
                self.open(self.dashes[&place], Shape::Items)
            }
            Event::SequenceStart(..) if is_flow => self.open(place, Shape::Inline),
            Event::SequenceStart(..) => self.open(place, Shape::Items),
            Event::MappingEnd | Event::SequenceEnd => {
                let mut node = self.stack.pop()?.node;
                if matches!(node.shape, Shape::FlowMap(_) | Shape::Inline) {
                    // After a last `,`, the parser gives the place of this one.
                    let comma = self.text[place..].strip_prefix(',').map(|_| place + 1);
                    let end = comma.map_or(place, |p| skip_blank(self.text, p));
                    // The first key of a group without braces can have some.
                    if !self.text[end..].starts_with(['}', ']']) {
                        return None;
                    }
                    node.range.end = end + 1;
                }
                self.add(String::new(), node);
            }
            Event::Scalar(text, style, ..) => {
                let node = self.scalar(&text, style, place, mark.col())?;
                let is_null = style == TScalarStyle::Plain && matches!(&*text, "~" | "null");
                self.add(if is_null { String::new() } else { text }, node);
            }
            Event::Alias(_) => return None,
            _ => {}
        }
        Some(())
    }

    fn in_items(&self) -> bool {
        let open = self.stack.last();
        open.is_some_and(|open| matches!(open.node.shape, Shape::Items))
    }

    fn open(&mut self, place: usize, shape: Shape) {
        let range = place..place;
        let node = Node { range, shape };
        self.stack.push(Open { node, key: None });
    }

    /// Adds a key or a value to the group that is being read. `name` is the text
    /// of a key.
    fn add(&mut self, name: String, value: Node) {
        let colon = match self.token_after(value.range.start.max(value.range.end.saturating_sub(1)))
        {
            // The parser can lose count after an unusual line break.
            Some((place, TokenType::Value)) if self.text[*place..].starts_with(':') => {
                Some(place + 1)
            }
            _ => None,
        };
        let Some(Open { node, key }) = self.stack.last_mut() else {
            self.root = Some(value);
            return;
        };
        node.range.end = node.range.end.max(value.range.end);
        if let Shape::FlowMap(entries) | Shape::BlockMap(entries) = &mut node.shape {
            match key.take() {
                Some(key) => entries.push(Entry { key, value }),
                None => {
                    let range = value.range;
                    *key = Some(Key { name, range, colon });
                }
            }
        }
    }

    fn scalar(&self, text: &str, style: TScalarStyle, place: usize, col: usize) -> Option<Node> {
        let (range, shape) = match style {
            TScalarStyle::Plain if text.is_empty() => {
                let place = self.before_value(place);
                (place..place, Shape::Empty)
            }
            TScalarStyle::Plain => {
                let next = self.token_after(place).map_or(self.text.len(), |t| t.0);
                let end = place + plain_len(self.text.get(place..next)?);
                (place..end, Shape::Inline)
            }
            TScalarStyle::SingleQuoted | TScalarStyle::DoubleQuoted => {
                let end = place + quoted_len(self.text.get(place..)?)?;
                (place..end, Shape::Inline)
            }
            TScalarStyle::Literal | TScalarStyle::Folded => {
                let start = skip_to_value(self.text, self.before_value(place));
                let header = self.text.get(start..)?;
                if !header.starts_with(['|', '>']) {
                    return None;
                }
                let header_end = start + header.find(char::is_whitespace).unwrap_or(header.len());
                // With `+`, the empty lines at the end count.
                let keeps = self.text[start..header_end].contains('+');
                // Without lines, the place is not the one of a line of this text.
                let end = if place == start || text.trim().is_empty() {
                    header_end
                } else {
                    lines_end(self.text, header_end, col, keeps)
                };
                (start..end, Shape::Lines { header_end })
            }
        };
        Some(Node { range, shape })
    }

    /// Just after the `:` or the `-` of the value that is being read.
    fn before_value(&self, place: usize) -> usize {
        let Some(open) = self.stack.last() else {
            return place;
        };
        if let Some(key) = &open.key {
            return key.end();
        }
        let before = self.tokens.partition_point(|(p, _)| *p < place);
        let dash = self.tokens[..before]
            .iter()
            .rev()
            .take_while(|(p, _)| *p >= open.node.range.start)
            .find(|(_, kind)| *kind == TokenType::BlockEntry);
        dash.map_or(place, |(p, _)| p + 1)
    }
}

/// Length of a text without quotes, at the start of `text`: a comment or spaces
/// can follow.
fn plain_len(text: &str) -> usize {
    let mut after_space = false;
    let comment = text.char_indices().find(|(_, c)| {
        let is_comment = *c == '#' && after_space;
        after_space = c.is_whitespace();
        is_comment
    });
    let end = comment.map_or(text.len(), |(i, _)| i);
    text[..end].trim_end().len()
}

/// Length of a text with its quotes, at the start of `text`.
fn quoted_len(text: &str) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    let (_, quote) = chars.next().filter(|(_, c)| matches!(c, '"' | '\''))?;
    while let Some((i, c)) = chars.next() {
        if c == '\\' && quote == '"' {
            chars.next();
        } else if c == quote {
            // `''` is a quote inside single quotes.
            if quote == '\'' && chars.next_if(|(_, c)| *c == '\'').is_some() {
                continue;
            }
            return Some(i + 1);
        }
    }
    None
}

/// End of the lines at least at this column, after the line of `place`. `keeps` is
/// for the empty lines at their end.
fn lines_end(text: &str, place: usize, col: usize, keeps: bool) -> usize {
    let mut end = place;
    let mut start = next_line(text, place);
    while start < text.len() {
        let line = &text[start..line_end(text, start)];
        let is_blank = line.trim().is_empty();
        if !is_blank && indent_of(line) < col {
            break;
        }
        if !is_blank || keeps {
            end = start + line.len();
        }
        start = next_line(text, start);
    }
    end
}

/// Skips spaces, line breaks, comments, anchors (`&a`) and tags (`!a`).
fn skip_to_value(text: &str, mut place: usize) -> usize {
    loop {
        place = skip_blank(text, place);
        let rest = &text[place..];
        if !rest.starts_with(['&', '!']) {
            return place;
        }
        place += rest.find(char::is_whitespace).unwrap_or(rest.len());
    }
}

/// Skips spaces, line breaks and comments.
fn skip_blank(text: &str, mut place: usize) -> usize {
    loop {
        place = text.len() - text[place..].trim_start().len();
        if !text[place..].starts_with('#') {
            return place;
        }
        place = line_end(text, place);
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn line_start(text: &str, place: usize) -> usize {
    text[..place].rfind('\n').map_or(0, |i| i + 1)
}

/// End of the line, before its line break.
fn line_end(text: &str, place: usize) -> usize {
    let line = text[place..].split('\n').next().unwrap_or_default();
    let is_crlf = line.ends_with('\r') && text[place + line.len()..].starts_with('\n');
    place + line.len() - usize::from(is_crlf)
}

fn next_line(text: &str, place: usize) -> usize {
    text[place..]
        .find('\n')
        .map_or(text.len(), |i| place + i + 1)
}

fn is_blank_or_comment(text: &str) -> bool {
    let text = text.trim_start();
    text.is_empty() || text.starts_with('#')
}

/// Whether only spaces come before this place on its line.
fn starts_line(text: &str, place: usize) -> bool {
    text[line_start(text, place)..place].trim().is_empty()
}

fn new_line(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

// Changes of the text.

/// Parts of a text to replace.
#[derive(Default)]
struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    fn replace(&mut self, range: Range<usize>, new: impl Into<String>) {
        self.0.push((range, new.into()));
    }

    fn insert(&mut self, place: usize, new: impl Into<String>) {
        self.replace(place..place, new);
    }

    /// Adds lines after the one that ends at `place`.
    fn insert_lines(&mut self, text: &str, place: usize, lines: &[String]) {
        let new_line = new_line(text);
        self.insert(
            place,
            lines
                .iter()
                .map(|line| format!("{new_line}{line}"))
                .collect::<String>(),
        );
    }

    /// Removes the lines that hold this part. `None` when something else starts
    /// the first one.
    fn remove_lines(&mut self, text: &str, range: Range<usize>) -> Option<()> {
        if !starts_line(text, range.start) {
            return None;
        }
        self.replace(
            line_start(text, range.start)..next_line(text, range.end),
            "",
        );
        Some(())
    }

    /// `None` when two changes are at the same place.
    fn apply(mut self, text: &str) -> Option<String> {
        self.0.sort_by_key(|(range, _)| range.start);
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        for (range, new) in self.0 {
            out.push_str(text.get(done..range.start)?);
            out.push_str(&new);
            text.get(range.clone())?;
            done = range.end;
        }
        out.push_str(text.get(done..)?);
        Some(out)
    }
}

/// The smallest change of the text. The result is not sure: it must be checked.
fn edit(text: &str, path: &[&str], value: Option<&Value>, style: Style) -> Option<String> {
    match value {
        Some(value) => edit_value(text, path, value, style),
        None => {
            // A key can be written twice.
            let mut new = edit_removal(text, path, style)?;
            while let Some(next) = edit_removal(&new, path, style) {
                new = next;
            }
            Some(new)
        }
    }
}

fn edit_value(text: &str, path: &[&str], value: &Value, style: Style) -> Option<String> {
    let tree = read_tree(text)?;
    let mut edits = Edits::default();
    let Some(mut node) = tree.root.as_ref().filter(|n| !n.is_empty()) else {
        let (key, rest) = path.split_first()?;
        let lines = write_entry(key, &nested(rest, value), 0, style);
        append(&mut edits, text, tree.end, &lines);
        return edits.apply(text);
    };
    let mut path = path;
    while let Some((key, rest)) = path.split_first() {
        let (Shape::FlowMap(entries) | Shape::BlockMap(entries)) = &node.shape else {
            return None;
        };
        let entry = entries.iter().find(|e| e.key.name == *key);
        if let Some(entry) = entry.filter(|e| !rest.is_empty() && e.value.is_map()) {
            node = &entry.value;
            path = rest;
            continue;
        }
        let value = nested(rest, value);
        match (&node.shape, entry) {
            (Shape::BlockMap(_), Some(entry)) => {
                let col = column(text, entries)?;
                replace_in_block(&mut edits, text, entry, write(&value, col, style))?;
            }
            (Shape::BlockMap(_), None) => {
                let col = column(text, entries)?;
                let place = end_of_block(text, col, entries.last()?.end());
                edits.insert_lines(text, place, &write_entry(key, &value, col, style));
            }
            (_, Some(entry)) => replace_in_flow(&mut edits, entry, &write_flow(&value)),
            (_, None) => {
                insert_in_flow(&mut edits, text, node, entries, &flow_entry(key, &value));
            }
        }
        break;
    }
    edits.apply(text)
}

/// Column of the keys of a block map.
fn column(text: &str, entries: &[Entry]) -> Option<usize> {
    // The place that the parser gives to such a map is the one of its first `:`.
    let line = line_start(text, entries.first()?.start());
    Some(indent_of(&text[line..]))
}

/// Adds lines at the end of a file without settings.
fn append(edits: &mut Edits, text: &str, end: usize, lines: &[String]) {
    let new_line = new_line(text);
    let before = text[..end].trim_start_matches('\u{feff}');
    if !before.is_empty() && !before.ends_with('\n') {
        edits.insert(end, new_line);
    }
    edits.insert(end, lines.join(new_line) + new_line);
}

/// End of the last line of a group whose last entry ends at `place`. The comments
/// below that are further to the right belong to this entry.
fn end_of_block(text: &str, col: usize, place: usize) -> usize {
    let mut end = line_end(text, place);
    let mut start = next_line(text, place);
    while start < text.len() {
        let line = &text[start..line_end(text, start)];
        if !is_blank_or_comment(line) {
            break;
        }
        if !line.trim().is_empty() {
            if indent_of(line) <= col {
                break;
            }
            end = start + line.len();
        }
        start = next_line(text, start);
    }
    end
}

fn replace_in_block(edits: &mut Edits, text: &str, entry: &Entry, new: Written) -> Option<()> {
    let colon = entry.key.colon?;
    let Range { start, end } = entry.value.range;
    let head = match new.head.as_str() {
        "" => String::new(),
        head => format!(" {head}"),
    };
    let on_key_line = !text.get(colon..start)?.contains('\n');
    // The rest of the line stays: it can be a comment.
    let last_line = match entry.value.shape {
        Shape::Inline | Shape::FlowMap(_) if new.body.is_empty() => {
            edits.replace(start..end, new.head);
            return Some(());
        }
        Shape::Inline | Shape::FlowMap(_) if on_key_line => {
            edits.replace(colon..end, head);
            end
        }
        Shape::Lines { header_end } if on_key_line => {
            edits.replace(colon..header_end, head);
            if end > header_end {
                edits.replace(next_line(text, header_end)..next_line(text, end), "");
            }
            header_end
        }
        _ => {
            edits.insert(colon, head);
            remove_value(edits, text, &entry.value)?;
            colon
        }
    };
    edits.insert_lines(text, line_end(text, last_line), &new.body);
    Some(())
}

/// Removes the lines of a value written below its key.
fn remove_value(edits: &mut Edits, text: &str, value: &Node) -> Option<()> {
    match &value.shape {
        Shape::Empty => Some(()),
        Shape::BlockMap(entries) => entries
            .iter()
            .try_for_each(|entry| remove_entry(edits, text, entry)),
        _ => edits.remove_lines(text, value.range.clone()),
    }
}

/// Removes the lines of an entry of a block map. The lines of comments stay.
fn remove_entry(edits: &mut Edits, text: &str, entry: &Entry) -> Option<()> {
    if matches!(entry.value.shape, Shape::BlockMap(_)) {
        edits.remove_lines(text, entry.start()..entry.key.end())?;
        remove_value(edits, text, &entry.value)
    } else {
        edits.remove_lines(text, entry.start()..entry.end())
    }
}

fn replace_in_flow(edits: &mut Edits, entry: &Entry, new: &str) {
    match (&entry.value.shape, entry.key.colon) {
        (Shape::Empty, Some(colon)) => edits.insert(colon, format!(" {new}")),
        (Shape::Empty, None) => edits.insert(entry.key.range.end, format!(": {new}")),
        _ => edits.replace(entry.value.range.clone(), new),
    }
}

fn insert_in_flow(edits: &mut Edits, text: &str, map: &Node, entries: &[Entry], new: &str) {
    let inside = map.range.start + 1..map.range.end - 1;
    let Some(last) = entries.last() else {
        if text[inside.clone()].trim().is_empty() {
            edits.replace(inside, format!(" {new} "));
        } else {
            edits.insert(inside.start, format!(" {new}"));
        }
        return;
    };
    let (start, end) = (last.start(), last.end());
    let has_own_line = starts_line(text, start) && next_line(text, end) <= inside.end;
    if !has_own_line {
        edits.insert(end, format!(", {new}"));
        return;
    }
    let pad = &text[line_start(text, start)..start];
    let comma = if comma_after(text, end).is_some() {
        ","
    } else {
        edits.insert(end, ",");
        ""
    };
    edits.insert_lines(text, line_end(text, end), &[format!("{pad}{new}{comma}")]);
}

/// Place of the `,` that follows an entry.
fn comma_after(text: &str, end: usize) -> Option<usize> {
    let place = skip_blank(text, end);
    text[place..].starts_with(',').then_some(place)
}

/// Removes the first setting at `path`. `None` when there is none.
fn edit_removal(text: &str, path: &[&str], style: Style) -> Option<String> {
    let tree = read_tree(text)?;
    let mut node = tree.root.as_ref()?;
    // The highest group that only holds this setting goes with it.
    let mut target = None;
    for key in path {
        let (Shape::FlowMap(entries) | Shape::BlockMap(entries)) = &node.shape else {
            return None;
        };
        let index = entries.iter().position(|e| e.key.name == *key)?;
        if target.is_none() || entries.len() > 1 {
            target = Some((node, entries, index));
        }
        node = &entries[index].value;
    }
    let (map, entries, index) = target?;
    let mut edits = Edits::default();
    match map.shape {
        Shape::FlowMap(_) => remove_in_flow(&mut edits, text, map, entries, index),
        // The comments inside can end up in the lines of a text just above.
        _ if style == Style::Quoted => {
            let entry = &entries[index];
            edits.remove_lines(text, entry.start()..entry.end())?;
        }
        _ => remove_entry(&mut edits, text, &entries[index])?,
    }
    edits.apply(text)
}

fn remove_in_flow(edits: &mut Edits, text: &str, map: &Node, entries: &[Entry], index: usize) {
    let (start, end) = (entries[index].start(), entries[index].end());
    let previous = index.checked_sub(1).map(|i| entries[i].end());
    let comma = comma_after(text, end);
    let last_place = comma.map_or(end, |c| c + 1);
    let has_own_line = starts_line(text, start)
        && line_start(text, start) > map.range.start
        && is_blank_or_comment(&text[last_place..line_end(text, last_place)]);
    if entries.len() == 1 {
        edits.replace(map.range.clone(), "{}");
    } else if has_own_line {
        edits.replace(line_start(text, start)..next_line(text, last_place), "");
        if let (None, Some(before)) = (comma, previous.and_then(|p| comma_after(text, p))) {
            edits.replace(before..before + 1, "");
        }
    } else if let Some(next) = entries.get(index + 1) {
        edits.replace(start..next.start(), "");
    } else if let Some(previous) = previous {
        edits.replace(previous..end, "");
    }
}

impl Node {
    fn is_empty(&self) -> bool {
        matches!(self.shape, Shape::Empty)
    }

    fn is_map(&self) -> bool {
        matches!(self.shape, Shape::FlowMap(_) | Shape::BlockMap(_))
    }
}

/// The file written again: with the comments at its top, then without.
fn whole_file(text: &str, settings: &Metadata) -> Vec<String> {
    let new_line = new_line(text);
    let body: String = settings
        .0
        .iter()
        .flat_map(|(key, value)| write_entry(key, value, 0, Style::Quoted))
        .map(|line| line + new_line)
        .collect();
    let top = read_tree(text).map_or(0, |tree| match tree.root {
        Some(root) => line_start(text, root.range.start),
        None => tree.end,
    });
    let mark = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    vec![format!("{}{body}", &text[..top]), format!("{mark}{body}")]
}

#[cfg(test)]
mod tests {
    use super::*;

    const STARTER: &str = include_str!("../templates/starter/template.yaml");

    fn text(text: &str) -> Value {
        Value::Text(text.to_string())
    }

    fn map(entries: &[(&str, Value)]) -> Value {
        Value::Map(
            entries
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect(),
        )
    }

    fn put(yaml: &str, path: &str, value: &str) -> String {
        put_value(yaml, path, &text(value))
    }

    fn put_value(yaml: &str, path: &str, value: &Value) -> String {
        let path: Vec<&str> = path.split('.').collect();
        set(yaml, &path, Some(value)).unwrap()
    }

    fn remove(yaml: &str, path: &str) -> String {
        let path: Vec<&str> = path.split('.').collect();
        set(yaml, &path, None).unwrap()
    }

    /// The lines that only hold a comment.
    fn comments(yaml: &str) -> Vec<&str> {
        yaml.lines()
            .filter(|l| l.trim_start().starts_with('#'))
            .collect()
    }

    #[test]
    fn a_value_is_replaced_in_place() {
        for (before, value, after) in [
            ("a: x # c\nb: y\n", "z", "a: z # c\nb: y\n"),
            ("a:   x\nb: y", "z", "a:   z\nb: y"),
            ("a: \"x # \\\" y\"  # c\n", "z", "a: z  # c\n"),
            ("a: 'it''s # x' # c\n", "z", "a: z # c\n"),
            ("'a': x\n", "z", "'a': z\n"),
            ("\"a\" : x\n", "z", "\"a\" : z\n"),
            ("a: one\n  two # c\nb: y\n", "z", "a: z # c\nb: y\n"),
            ("a: \"one\n  two\" # c\nb: y\n", "z", "a: z # c\nb: y\n"),
            ("a:\n  x # c\nb: y\n", "z", "a:\n  z # c\nb: y\n"),
            ("a: [x, # c\n  y]\nb: y\n", "z", "a: z\nb: y\n"),
            ("a: {x: 1}\nb: y\n", "z", "a: z\nb: y\n"),
            ("a:\nb: y\n", "z", "a: z\nb: y\n"),
            ("a: # c\nb: y\n", "z", "a: z # c\nb: y\n"),
            ("a:", "z", "a: z"),
            (
                "a: |\n  x\n\n  y\n\n# c\nb: y\n",
                "z",
                "a: z\n\n# c\nb: y\n",
            ),
            ("a: >- # c\n  x\n  # y\nb: y\n", "z", "a: z # c\nb: y\n"),
            (
                "a: # c\n  - x\n  - y\n# d\nb: y\n",
                "z",
                "a: z # c\n# d\nb: y\n",
            ),
            ("a:\n- x\n- y\nb: y\n", "z", "a: z\nb: y\n"),
            (
                "a: # c\n  # d\n  x: 1\n\nb: y\n",
                "z",
                "a: z # c\n  # d\n\nb: y\n",
            ),
            ("é: ü\na: \"éà\" # ç\n", "œ", "é: ü\na: œ # ç\n"),
        ] {
            assert_eq!(put(before, "a", value), after, "{before}");
        }
    }

    #[test]
    fn a_new_key_goes_after_the_last_one_of_its_group() {
        for (before, path, after) in [
            ("a: 1\n", "b", "a: 1\nb: z\n"),
            ("a: 1", "b", "a: 1\nb: z"),
            ("a: 1 # c\n\n# end\n", "b", "a: 1 # c\nb: z\n\n# end\n"),
            (
                "p:\n    x: 1 # c\n\n# next\nq: 2\n",
                "p.y",
                "p:\n    x: 1 # c\n    y: z\n\n# next\nq: 2\n",
            ),
            (
                "p:\n  # x: 1\nq: 2\n",
                "p.y",
                "p:\n  y: z\n  # x: 1\nq: 2\n",
            ),
            ("q: 2\np:\n  # x: 1\n", "y", "q: 2\np:\n  # x: 1\ny: z\n"),
            ("p: true # c\nq: 2\n", "p.y", "p: # c\n  y: z\nq: 2\n"),
            ("q: 2\n", "p.r.y", "q: 2\np:\n  r:\n    y: z\n"),
            ("a: |\n  x\n\n# c\n", "b", "a: |\n  x\nb: z\n\n# c\n"),
            ("a:\n- x\n", "b", "a:\n- x\nb: z\n"),
        ] {
            assert_eq!(put(before, path, "z"), after, "{before}");
        }
    }

    #[test]
    fn the_items_of_a_list_can_start_below_their_key() {
        for (before, path, after) in [
            ("p:\n- { x: 1 } \n", "a", "p:\n- { x: 1 } \na: z\n"),
            (
                "# c\np: # d\n- { x: 1 }\n- [y]\n# e\nq: 2 # f\n",
                "p",
                "# c\np: z # d\n# e\nq: 2 # f\n",
            ),
            ("p:\n- [y]\nq: 2 # f\n", "p.x", "p:\n  x: z\nq: 2 # f\n"),
            ("p:\r\n- x\r\n- \r\n", "a", "p:\r\n- x\r\n- \r\na: z\r\n"),
            (
                "p:\n  - x\n  - # c\nq: 2 # d\n",
                "q",
                "p:\n  - x\n  - # c\nq: z # d\n",
            ),
        ] {
            assert_eq!(put(before, path, "z"), after, "{before}");
        }
        assert_eq!(remove("p:\n- { x: 1 }\nq: 2 # f\n", "p"), "q: 2 # f\n");
    }

    #[test]
    fn a_text_without_lines_or_with_empty_ones_keeps_the_comments() {
        for (before, path, after) in [
            ("p: |\nq: 2 # c\n", "p", "p: z\nq: 2 # c\n"),
            (
                "a: 1 # c\np: |+\n  x\n\n",
                "b",
                "a: 1 # c\np: |+\n  x\n\nb: z\n",
            ),
            (
                "a: 1 # c\np: |+\n  x\n\nq: 2\n",
                "p",
                "a: 1 # c\np: z\nq: 2\n",
            ),
        ] {
            assert_eq!(put(before, path, "z"), after, "{before}");
        }
    }

    #[test]
    fn an_unusual_line_break_in_a_text_does_not_stop_the_program() {
        for (yaml, path, value) in [
            ("e: |\n x\u{85}\rb:", "a.b", text("z")),
            ("g: >\n >é\n'é': #é", "b", Value::Null),
        ] {
            put_value(yaml, path, &value);
        }
    }

    #[test]
    fn a_group_between_braces_stays_between_braces() {
        for (before, path, after) in [
            ("p: { x: 1, y: 2 } # c\n", "p.x", "p: { x: z, y: 2 } # c\n"),
            ("p: { x: 1 } # c\n", "p.y", "p: { x: 1, y: z } # c\n"),
            ("p: {x: 1,}\n", "p.y", "p: {x: 1, y: z,}\n"),
            ("p: {}\n", "p.y.t", "p: { y: { t: z } }\n"),
            ("p: {x: }\n", "p.x", "p: {x: z }\n"),
            ("p: {x}\n", "p.x", "p: {x: z}\n"),
            ("p: {\"x\":1}\n", "p.x", "p: {\"x\":z}\n"),
            ("{ x: 1 }\n", "y", "{ x: 1, y: z }\n"),
            (
                "p: {\n  x: 1 # c\n}\n",
                "p.y",
                "p: {\n  x: 1, # c\n  y: z\n}\n",
            ),
            (
                "p: {\n  x: 1, # c\n}\n",
                "p.y",
                "p: {\n  x: 1, # c\n  y: z,\n}\n",
            ),
        ] {
            assert_eq!(put(before, path, "z"), after, "{before}");
        }
        assert_eq!(put("p: { x: 1 }", "p.x", "a, b"), "p: { x: \"a, b\" }");
    }

    #[test]
    fn a_removed_key_leaves_the_rest() {
        for (before, path, after) in [
            ("a: 1 # c\n# d\nb: 2\n", "a", "# d\nb: 2\n"),
            ("a: 1\nb: 2", "b", "a: 1\n"),
            ("a: 1\n", "a", ""),
            ("a: |\n  x\n\n  y\nb: 2\n", "a", "b: 2\n"),
            ("p:\n  q:\n    x: 1\nb: 2\n", "p.q.x", "b: 2\n"),
            (
                "p:\n  # c\n  x: 1\n  # d\nb: 2\n",
                "p.x",
                "  # c\n  # d\nb: 2\n",
            ),
            ("p:\n  x: 1\n  y: 2\nb: 2\n", "p.x", "p:\n  y: 2\nb: 2\n"),
            ("p:\n  q: {}\n  y: 2\n", "p.y", "p:\n  q: {}\n"),
            ("p: { x: 1, y: 2 }\n", "p.x", "p: { y: 2 }\n"),
            ("p: { x: 1, y: 2 }\n", "p.y", "p: { x: 1 }\n"),
            ("p: { x: 1, q: { y: 2 } }\n", "p.q.y", "p: { x: 1 }\n"),
            ("{ x: 1 }\n", "x", "{}\n"),
            (
                "p: {\n  x: 1, # c\n  # d\n  y: 2 # e\n}\n",
                "p.x",
                "p: {\n  # d\n  y: 2 # e\n}\n",
            ),
            (
                "p: {\n  x: 1, # c\n  # d\n  y: 2 # e\n}\n",
                "p.y",
                "p: {\n  x: 1 # c\n  # d\n}\n",
            ),
            ("a: 1\na: 2\nb: 3\n", "a", "b: 3\n"),
        ] {
            assert_eq!(remove(before, path), after, "{before}");
        }
    }

    #[test]
    fn a_change_without_effect_keeps_the_text() {
        let yaml = "a:   'x'\np: {}\n# c";
        assert_eq!(put(yaml, "a", "x"), yaml);
        for path in ["b", "a.b", "p.x", "p.x.y"] {
            assert_eq!(remove(yaml, path), yaml);
        }
    }

    #[test]
    fn a_file_without_settings_can_get_one() {
        for (before, after) in [
            ("", "a: z\n"),
            ("# c", "# c\na: z\n"),
            ("# c\n\n", "# c\n\na: z\n"),
            ("---\n# c\n", "---\n# c\na: z\n"),
            ("---", "---\na: z\n"),
            ("---\n...\n", "---\na: z\n...\n"),
            ("\u{feff}", "\u{feff}a: z\n"),
            ("# c\r\n", "# c\r\na: z\r\n"),
            ("~\n", "a: z\n"),
        ] {
            assert_eq!(put(before, "a", "z"), after, "{before:?}");
        }
    }

    #[test]
    fn the_start_and_the_line_breaks_of_the_file_stay() {
        let yaml = "\u{feff}---\r\na: é # c\r\np:\r\n  x: 1\r\n";
        assert_eq!(
            put(&put(yaml, "a", "b"), "p.y", "2"),
            "\u{feff}---\r\na: b # c\r\np:\r\n  x: 1\r\n  y: 2\r\n"
        );
        assert_eq!(remove(yaml, "p.x"), "\u{feff}---\r\na: é # c\r\n");
        assert_eq!(
            put(yaml, "a", "1\n2"),
            "\u{feff}---\r\na: |- # c\r\n  1\r\n  2\r\np:\r\n  x: 1\r\n"
        );
    }

    #[test]
    fn values_are_written_in_the_natural_way() {
        let list = Value::List(vec![
            text("a"),
            text("b, c"),
            text("d -"),
            Value::Bool(true),
        ]);
        let groups = Value::List(vec![
            map(&[("x", text("1")), ("y", text("1\n2\n"))]),
            text("z"),
        ]);
        for (value, written) in [
            (Value::Bool(true), "true"),
            (Value::Null, "null"),
            (text("Calibri"), "Calibri"),
            (text("11pt"), "11pt"),
            (text("-1.5"), "-1.5"),
            (text("$title$ | $page$"), "$title$ | $page$"),
            (text("https://a.b/c#d"), "https://a.b/c#d"),
            (text("#1a365d"), "\"#1a365d\""),
            (text(""), "\"\""),
            (text("true"), "\"true\""),
            (text("Null"), "\"Null\""),
            (text("~"), "\"~\""),
            (text(" a"), "\" a\""),
            (text("a: b"), "\"a: b\""),
            (text("a #b"), "\"a #b\""),
            (text("a \"b\" \\"), "a \"b\" \\"),
            (text("- \"b\" \\"), "\"- \\\"b\\\" \\\\\""),
            (text("a\tb\0\u{85}"), "\"a\\tb\\u0000\\u0085\""),
            (text("a\n\n b"), "|-\n  a\n\n   b"),
            (text("a\nb\n"), "|\n  a\n  b"),
            (text("a\t\nb"), "\"a\\t\\nb\""),
            (text("a\n\n"), "\"a\\n\\n\""),
            (list, "[a, \"b, c\", \"d -\", true]"),
            (groups, "\n  - x: 1\n    y: |\n      1\n      2\n  - z"),
            (Value::List(Vec::new()), "[]"),
            (map(&[]), "{}"),
            (map(&[("a b", text("1"))]), "\n  a b: 1"),
        ] {
            let space = if written.starts_with('\n') { "" } else { " " };
            assert_eq!(
                put_value("k: old\n", "k", &value),
                format!("k:{space}{written}\n")
            );
        }
    }

    #[test]
    fn a_group_set_at_once_keeps_its_comments() {
        let yaml = "p: # c\n  # d\n  x: 1 # e\n  y: 2\n";
        let value = map(&[("z", text("3")), ("x", text("4"))]);
        assert_eq!(
            put_value(yaml, "p", &value),
            "p: # c\n  # d\n  x: 4 # e\n  z: 3\n"
        );
    }

    #[test]
    fn what_cannot_be_written_is_an_error() {
        let typst = Value::List(vec![Value::Typst("[a]".to_string())]);
        assert!(set("a: 1\n", &["a"], Some(&typst)).is_err());
        assert!(set("a: b: c\n", &["a"], None).is_err());
        assert!(set("- a\n", &["a"], Some(&Value::Null)).is_err());
        assert!(set("a: 1\n", &[], None).is_err());
        assert!(set("a: 1\n", &["a"; 60], Some(&Value::Null)).is_err());
    }

    #[test]
    fn unusual_files_give_the_expected_settings() {
        for yaml in [
            "a: &x\nb: 1\n",
            "a: &x 1 # c\nb: 1\n",
            "a: !t\n  x: 1\nb: 1\n",
            "? a\n: 1\n? b\n: 2\n",
            "{a: 1}: 2\nb: 1\n",
            "a: 1\n--- \nb: 2\n",
            "a: 1\n...\nb: 2\n",
            "b:\n  c: 1\n\0a",
            "a: 1\rb: 2",
            "--- {a: 1}",
            "? [a]\n: 1",
            "a: |2\n    x\n   y\nb: |+\n  z\n\n",
            "a: |\nb: >\n",
        ] {
            // `set` checks its result.
            for path in [&["a"][..], &["b"], &["b", "c"], &["n"]] {
                for value in [text("1\n2"), text("z"), map(&[("k", text("v"))])] {
                    set(yaml, path, Some(&value)).unwrap_or_else(|e| panic!("{yaml}: {e:#}"));
                }
                set(yaml, path, None).unwrap_or_else(|e| panic!("{yaml}: {e:#}"));
            }
        }
    }

    #[test]
    fn the_comments_of_the_starter_template_stay() {
        let mut yaml = STARTER.to_string();
        for (path, value) in [
            ("organization", Some(text("Société: Été"))),
            ("color", Some(text("#ff0000"))),
            ("font", Some(text("Calibri"))),
            ("sidebar", Some(Value::Bool(false))),
            ("headings.level-1.size", Some(text("18pt"))),
            ("headings.level-1.bold", Some(Value::Bool(true))),
            ("page.margins.top", Some(text("2cm"))),
            ("page.format", None),
            ("header", Some(Value::Bool(false))),
            ("header.right", Some(text("$logo$"))),
            ("footer.center", Some(text("one\ntwo"))),
            ("footer", None),
            ("cover", Some(text("cover.pdf"))),
            ("last-page.align", None),
            ("last-page.content", None),
            ("page", None),
        ] {
            let path: Vec<&str> = path.split('.').collect();
            yaml = set(&yaml, &path, value.as_ref()).unwrap();
            assert_eq!(comments(&yaml), comments(STARTER), "{path:?}\n{yaml}");
        }
        assert!(yaml.contains("sidebar: false              # colored band"));
    }

    /// Numbers that look random, the same at each run.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % limit
        }

        fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
            &items[self.below(items.len())]
        }

        fn value(&mut self, depth: usize) -> Value {
            const TEXTS: [&str; 20] = [
                "a",
                "11pt",
                "#fff",
                "",
                "true",
                "null",
                "it's",
                "a: b",
                "a #b",
                "é, œ",
                "- a",
                "one\ntwo",
                "one\n\n  two\n",
                " a\n",
                "# a\n# b",
                "\\ \"",
                "\t",
                "a\r\nb",
                "{",
                "---",
            ];
            match self.below(if depth == 0 { 7 } else { 10 }) {
                0 => Value::Bool(true),
                1 => Value::Null,
                2..=6 => text(self.pick(&TEXTS)),
                7 => Value::List((0..self.below(3)).map(|_| self.value(depth - 1)).collect()),
                _ => {
                    let mut entries = Map::new();
                    for key in KEYS.iter().take(4) {
                        if self.below(2) == 0 {
                            entries.push((key.to_string(), self.value(depth - 1)));
                        }
                    }
                    Value::Map(entries)
                }
            }
        }
    }

    const KEYS: [&str; 7] = ["a", "b", "page", "level-1", "é b", "true", "x: #"];

    const FILES: [&str; 8] = [
        STARTER,
        "",
        "# only\n  # comments",
        "---\na: 1 # one\nb:\n  # in b\n  a: 'x # y' # c\n\n  page: |\n    # text\n\n    b\n\n# end\n",
        "\u{feff}a: { a: 1, b: { page: 2 } } # c\r\npage: # d\r\n  a: >-\r\n    é\r\n    b\r\n  b: 2\r\n",
        "a: {\n  a: 1, # one\n  # own\n  b: [1,\n    2], # two\n  page: \"x\n    y\"\n}\npage:\n- a: 1\n  b: 2\n-\n- c",
        "{ a: 1, 'b': { }, page: { a, b: , } }",
        "a:\n    b:\n        page:\n        # c\n    page: one\n      two # d\nb: # e\n  - 1\n  - - 2\n  # f\npage: ~\n",
    ];

    #[test]
    fn many_changes_give_the_expected_settings() {
        let mut random = Random(7);
        let (mut total, mut in_place) = (0, 0);
        for round in 0..200 {
            let mut yaml = FILES[round % FILES.len()].to_string();
            for _ in 0..15 {
                let path: Vec<&str> = (0..1 + random.below(3))
                    .map(|_| *random.pick(&KEYS))
                    .collect();
                let value = (random.below(3) > 0).then(|| random.value(2));
                let mut expected = meta::parse_file(&yaml).unwrap();
                match &value {
                    Some(value) => insert(&mut expected.0, &path, value),
                    None => while remove_one(&mut expected.0, &path) {},
                }
                let new = set(&yaml, &path, value.as_ref())
                    .unwrap_or_else(|e| panic!("{path:?} {value:?}: {e:#}\n{yaml}"));
                let result = meta::parse_file(&new).unwrap();
                assert!(
                    same_map(&result.0, &expected.0),
                    "{path:?} {value:?}\n{yaml}"
                );
                if new != yaml {
                    total += 1;
                    let is_small = STYLES.iter().any(|style| {
                        edit(&yaml, &path, value.as_ref(), *style)
                            .and_then(|new| meta::parse_file(&new).ok())
                            .is_some_and(|m| same_map(&m.0, &expected.0))
                    });
                    in_place += usize::from(is_small);
                }
                if FILES[round % FILES.len()] == STARTER {
                    let left = comments(&new);
                    assert!(comments(STARTER).iter().all(|c| left.contains(c)), "{new}");
                }
                yaml = new;
            }
        }
        assert!(total > 1500, "{total}");
        // Writing a group again is the exception.
        assert!(in_place * 100 >= total * 98, "{in_place} of {total}");
    }

    #[test]
    fn damaged_files_never_stop_the_program() {
        const PIECES: [&str; 22] = [
            "\n", "\r", " ", "  ", ":", ": ", "- ", "? ", "#", " #", "{", "}", "[", "]", ",",
            "|\n", ">", "\"", "'", "é", "&a ", "\0",
        ];
        let mut random = Random(11);
        for round in 0..3000 {
            let mut yaml: Vec<char> = FILES[1 + round % (FILES.len() - 1)].chars().collect();
            for _ in 0..1 + random.below(3) {
                let place = random.below(yaml.len() + 1);
                let removed = random.below(3).min(yaml.len() - place);
                yaml.splice(place..place + removed, random.pick(&PIECES).chars());
            }
            let yaml: String = yaml.iter().collect();
            let path = [*random.pick(&KEYS), *random.pick(&KEYS)];
            let value = (random.below(3) > 0).then(|| random.value(1));
            let path = &path[..1 + random.below(2)];
            if let Err(e) = set(&yaml, path, value.as_ref()) {
                // Only what cannot be read is refused.
                assert!(
                    meta::parse_file(&yaml).is_err(),
                    "{path:?} {value:?} {e:#}\n{yaml}"
                );
            }
        }
    }
}
