//! Formulas.

use std::rc::Rc;

use super::*;
use crate::math::{self, Formula, Macros};

/// Reads the formulas in the order of the document, so that each one knows the macros
/// defined before it. A formula that shows nothing is taken out, and a `\label` becomes
/// an anchor. `written`: see `Macros::expand`.
pub(super) fn read_formulas(
    items: &mut Vec<Item>,
    macros: &Macros,
    written: &mut usize,
    warnings: &mut Vec<(usize, String)>,
) {
    if !items.iter().any(|(e, _)| matches!(e, Event::Math { .. })) {
        return;
    }
    let mut macros = macros.clone();
    let mut labels: HashSet<String> = HashSet::new();
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    // Start of each open element.
    let mut open: Vec<usize> = Vec::new();
    // Whether the current paragraph lost a formula.
    let mut lost = false;
    let mut rest = std::mem::take(items).into_iter().peekable();
    while let Some((event, line)) = rest.next() {
        let (latex, display) = match event {
            Event::Math { latex, display, .. } if !latex.trim().is_empty() => (latex, display),
            event => {
                match event {
                    Event::Start(_) => open.push(out.len()),
                    Event::End => {
                        let start = open.pop().unwrap_or(0);
                        let is_paragraph =
                            matches!(out.get(start), Some((Event::Start(Tag::Paragraph), _)));
                        if is_paragraph && std::mem::take(&mut lost) && is_blank(&out[start + 1..])
                        {
                            let content = out.split_off(start);
                            let anchor = |(e, _): &Item| matches!(e, Event::Anchor(_));
                            out.extend(content.into_iter().filter(anchor));
                            continue;
                        }
                    }
                    _ => {}
                }
                out.push((event, line));
                continue;
            }
        };
        let expanded = macros.expand(&latex, written).map(Cow::into_owned);
        if let Ok(expanded) = &expanded {
            if math::is_blank(expanded) {
                lost = true;
                // Its line break goes with it.
                let is_break = |(e, _): &Item| matches!(e, Event::SoftBreak | Event::HardBreak);
                let at_start = |item: &Item| is_break(item) || matches!(item.0, Event::Start(_));
                if out.last().is_none_or(at_start) {
                    rest.next_if(is_break);
                }
                continue;
            }
        }
        let read = expanded.and_then(|latex| Ok((math::convert(&latex)?, latex)));
        let (formula, latex) = match read {
            Ok((formula, expanded)) => (Ok(Rc::new(formula)), expanded.into()),
            // Shown as it is written.
            Err(problem) => (Err(problem), latex),
        };
        if let Ok(formula) = &formula {
            // Before the paragraph of a formula that is alone in it, as the anchors that
            // a document writes.
            let is_alone = matches!(out.last(), Some((Event::Start(Tag::Paragraph), _)))
                && matches!(rest.peek(), Some((Event::End, _)));
            let paragraph = if is_alone { out.pop() } else { None };
            for name in &formula.labels {
                if labels.insert(name.clone()) {
                    out.push((Event::Anchor(name.clone()), line));
                } else {
                    let message = format!(r"\label written twice, the first one counts: {name}");
                    warnings.push((line, message));
                }
            }
            if let Some(paragraph) = paragraph {
                if let Some(start) = open.last_mut() {
                    *start = out.len();
                }
                out.push(paragraph);
            }
        }
        let event = Event::Math {
            latex,
            display,
            formula,
        };
        out.push((event, line));
    }
    *items = out;
}

impl TypstWriter<'_, '_> {
    /// Formula, in the text or on its own line. One that cannot be read is shown
    /// as it is written.
    pub(super) fn math(
        &mut self,
        latex: &str,
        display: bool,
        formula: Result<Rc<Formula>, String>,
    ) {
        // A heading and a link stay on their line.
        let block = display && !self.in_heading && !self.in_link;
        // Read again by the bookmarks and by screen readers.
        let source = latex.split_whitespace().collect::<Vec<_>>().join(" ");
        if source.is_empty() {
            let mark = if display { "$$" } else { "$" };
            self.push_text(&format!("{mark}{latex}{mark}"));
            return;
        }
        match formula {
            Ok(formula) => self.formula(&formula, &source, block),
            Err(problem) => {
                self.warn(format!("formula shown as written: {problem}"));
                let code = latex.trim().replace("\r\n", "\n").replace(is_newline, "\n");
                if block && code.contains('\n') {
                    // Written on one line: a list indents those of its items.
                    let code = escape_string(&code).replace('\n', "\\n");
                    self.out
                        .push_str(&format!("#raw(block: true, lang: \"latex\", \"{code}\");"));
                } else {
                    self.raw_inline(&code);
                }
            }
        }
    }

    fn formula(&mut self, formula: &Formula, source: &str, block: bool) {
        let refs: Vec<Option<String>> = formula.refs.iter().map(|n| self.label(n)).collect();
        // A reference alone in the text looks like the text.
        if let (false, Some(bare), [target]) = (block, formula.is_reference(), refs.as_slice()) {
            let Some(label) = target else {
                self.push_text("??");
                return;
            };
            let number = format!("#benzaiten-number(\"{label}\", bare: {bare})");
            if self.in_link {
                self.out.push_str(&format!("{number};"));
            } else {
                self.out.push_str(&format!("#link(<{label}>)[{number}]"));
            }
            return;
        }
        let mut args = format!("block: {block}, ");
        if block {
            if let Some(tag) = &formula.tag {
                args.push_str(&format!("tag: \"{}\", ", escape_string(tag)));
            }
            if !formula.labels.is_empty() {
                args.push_str("labeled: true, ");
            }
        }
        if !refs.is_empty() {
            let refs = refs.into_iter().map(|label| match label {
                Some(label) => format!("\"{label}\", "),
                None => "none, ".to_string(),
            });
            let refs: String = refs.collect();
            // A link cannot hold another one.
            args.push_str(&format!("refs: ({refs}), links: {}, ", !self.in_link));
        }
        self.out.push_str(&format!(
            "#benzaiten-math({args}\"{}\", \"{}\");",
            escape_string(&formula.code),
            escape_string(source)
        ));
    }

    /// Typst label of the target of a `\ref`.
    fn label(&mut self, name: &str) -> Option<String> {
        let url = label_url(name);
        let target = self.targets.get(&url).cloned().flatten();
        match &target {
            Some(target) => self.check_number(&url, target),
            None => self.warn(format!(r"reference to an unknown \label: {name}")),
        }
        target.map(|target| target.label)
    }
}
