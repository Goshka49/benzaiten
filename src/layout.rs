//! Measures blocks in the real layout.
//!
//! The width of a table or code block depends on the style (font, margins, page
//! size). The blocks are therefore laid out once, each one in a probe, then the
//! document is converted again using the measurements.
//!
//! Probes also tell which references have no number, and which lists are empty:
//! these ones, and the blocks that show something from elsewhere in the
//! document, need the whole document.

use typst::foundations::{Label, Selector, Value};
use typst::introspection::{Introspector, MetadataElem};
use typst::syntax::{parse, parse_code, SyntaxKind, SyntaxNode};
use typst::utils::PicoStr;
use typst_layout::PagedDocument;

use crate::bibliography::Look;

/// What a probe tells: the room taken by a block, or whether a reference or a
/// list shows something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockLayout {
    /// Too wide for a portrait page.
    pub wide: bool,
    /// Too tall, in portrait, to be kept in one piece.
    pub tall: bool,
    /// Too tall, in landscape, to be kept in one piece.
    pub tall_landscape: bool,
    /// Reference to an element without a number, or empty list.
    pub missing: bool,
    /// Widths of a table, as a Typst array: the one of its longest lines and, if
    /// a page is too narrow for it, what `benzaiten-limits` gives.
    pub sizes: Option<String>,
    /// Length of a word that fits in each column of a long table, if some words have
    /// to be split, in the unit of `lengths`. Zero for a column where all of them fit.
    pub cuts: Vec<usize>,
    /// Table whose columns are too narrow to show any text.
    pub unfit: bool,
}

impl BlockLayout {
    /// Block that could not be measured. In one piece, it could leave the page: the rows
    /// of a table would be written on top of each other.
    pub fn unknown() -> Self {
        Self {
            tall: true,
            tall_landscape: true,
            ..Self::default()
        }
    }
}

/// Measures `probes`, and again in smaller groups when one of them stops the
/// compilation: the others must not lose their layout. `run` gives nothing then.
pub fn measure_each(
    probes: &[usize],
    mut run: impl FnMut(&[usize]) -> Option<Vec<BlockLayout>>,
) -> Vec<(usize, BlockLayout)> {
    /// Compilations after the first one: enough to find a few wrong probes. Each one
    /// takes the time of the document.
    const MAX_RETRIES: usize = 8;
    let mut found = Vec::new();
    let mut groups = std::collections::VecDeque::from([probes]);
    let mut runs = 0;
    while let Some(group) = groups.pop_front() {
        let layouts = if runs <= MAX_RETRIES {
            run(group)
        } else {
            None
        };
        // The document itself can be wrong, which its last compilation tells.
        if runs == 0 && layouts.is_none() && group.len() > 1 && run(&[]).is_none() {
            runs = MAX_RETRIES;
        }
        runs += 1;
        if layouts.is_none() && group.len() > 1 && runs <= MAX_RETRIES {
            let (start, end) = group.split_at(group.len() / 2);
            groups.extend([start, end]);
            continue;
        }
        let layouts = layouts.unwrap_or_default().into_iter();
        let layouts = layouts.chain(std::iter::repeat_with(BlockLayout::unknown));
        found.extend(group.iter().copied().zip(layouts));
    }
    found
}

/// Name of a look for `benzaiten-cited`.
pub fn look_name(look: Look) -> &'static str {
    match look {
        Look::Mark => "mark",
        Look::Text => "text",
        Look::Author => "author",
        Look::Note => "note",
    }
}

const LABEL: &str = "benzaiten-layout";

/// Typst functions of the probes. Beyond half a page, a table may be split:
/// keeping it whole would leave a large gap.
///
/// Each probe is on its own, so that `--watch` only measures those that change.
const HELPERS: &str = r#"
#let benzaiten-probe(run) = context {
  let margin-of(side) = {
    let m = page.margin
    if type(m) == dictionary {
      let other = if side == "left" { "inside" } else { "outside" }
      m = m.at(side, default: m.at(other, default: m.at("rest", default: auto)))
    }
    if m == auto { return 2.5 / 21 * calc.min(page.width, page.height) }
    let total = if side in ("left", "right") { page.width } else { page.height }
    let m = m + 0%
    m.length.to-absolute() + m.ratio * total
  }
  let sides = margin-of("left") + margin-of("right")
  let ends = margin-of("top") + margin-of("bottom")
  let (w, h) = (page.width - sides, page.height - ends)
  let (lw, lh) = (page.height - sides, page.width - ends)
  let height(content, w) = measure(content, width: w).height
  // A code block is too wide if its lines wrap: only the longest one counts,
  // unless the code of the user changes the look of some lines. `longest` holds it if
  // the number of its characters does not tell it.
  let code-probe(content, longest: none) = {
    if benzaiten-plain {
      if longest == none {
        let longer(a, b) = if b.len() > a.len() { b } else { a }
        longest = content.text.split("\n").fold("", longer)
      }
      content = raw(block: true, longest)
    }
    let wrapped = height(content, w)
    (wrapped > height(content, 100 * w) + 0.1pt, false, false)
  }
  // A table is too wide if its longest words do not fit. Each measurement takes
  // the time of a layout: with only text, a table that has enough room for its
  // longest lines has the same height on any page.
  //
  // The widths of a table are kept if its place cannot change them: the code of
  // the user can write a figure in another size.
  //
  // A `long` table never fits on a page. Unless it has merged cells, `content` is
  // then a sample of it: another cell can be a little wider. `lengths` holds an
  // estimate of the longest word of each column: the converter then splits the words,
  // since a rule on thousands of cells takes more time than their layout.
  let table-probe(
    words, content, page: "any", simple: false, merged: false, captioned: false, long: false,
    lengths: (),
  ) = {
    let natural = if long and merged { (width: calc.inf * 1pt) } else { measure(content) }
    if long { natural.width *= 1.02 }
    let simple = simple and benzaiten-plain and not merged
    let tall(w, h) = if long { true } else if simple and natural.width <= w {
      natural.height > h / 2
    } else {
      height(content, w) > h / 2
    }
    let known = benzaiten-alone and not merged and (benzaiten-plain or not captioned)
    let limits = if known and natural.width > calc.min(w, lw) {
      benzaiten-limits(words, content)
    } else { () }
    // The words need about the room of their lines, or less.
    let wide = if simple and natural.width + words.len() * 0.25em.to-absolute() <= w { false } else {
      let min = if limits != () { limits.first() } else { benzaiten-min-widths(words) }
      min.sum() > w
    }
    let landscape = page in ("landscape", "any") or (page == "auto" and wide)
    let portrait = page == "any" or not landscape
    let room = if portrait { w } else { lw }
    let (cuts, unfit) = ((), false)
    if long and not merged {
      let (min, inset) = if limits != () { (limits.first(), limits.last()) } else {
        (benzaiten-min-widths(words), benzaiten-column-width(([],)))
      }
      if min.sum() > room {
        let em = 1em.to-absolute()
        let widths = benzaiten-share(min.map(_ => 0pt), min, room)
        unfit = calc.min(..widths) < inset + 0.5 * em
        if known {
          cuts = widths.zip(min, lengths).map(((width, min, length)) => {
            if width > min - 0.01pt { return 0 }
            calc.max(1, int(length * ((width - inset) / (min - inset))))
          })
        }
      }
    }
    (
      wide,
      portrait and tall(w, h),
      landscape and tall(lw, lh),
      false,
      if known { (natural.width, ..limits) },
      cuts,
      unfit,
    )
  }
  // A reference finds no number, or a list nothing.
  let missing-probe(is-missing) = (false, false, false, is-missing)
  [#metadata(run(table-probe, code-probe, missing-probe, w, lw))<benzaiten-layout>]
}
"#;

/// Splits the probes in groups to compile one after the other. The template is
/// laid out again for each of them.
pub fn groups<T>(probes: &[T], size: impl Fn(&T) -> usize) -> Vec<&[T]> {
    /// Bytes of Typst source.
    const MAX: usize = 32 * 1024;
    let mut groups = Vec::new();
    let (mut start, mut total) = (0, 0);
    for (i, probe) in probes.iter().enumerate() {
        let size = size(probe);
        if i > start && total + size > MAX {
            groups.push(&probes[start..i]);
            (start, total) = (i, 0);
        }
        total += size;
    }
    groups.push(&probes[start..]);
    groups
}

/// Markup that measures blocks, appended to the document or `alone`. `plain`
/// tells that only the program decides of their look: what cannot change the
/// result is then not measured. `look` is the one of the citations, if there can be some.
pub fn probe_markup<'p>(
    probes: impl Iterator<Item = &'p str>,
    plain: bool,
    alone: bool,
    look: Option<Look>,
) -> String {
    // Typst lays out several pages at the same time, but not the blocks of one. It
    // only reads the content of a block, where a table is in the document too, with
    // its page.
    let (page, start, end) = if alone {
        (
            "#set page(header: none, footer: none, background: none, foreground: none)\n",
            "#block(",
            ")\n\n#pagebreak()",
        )
    } else {
        ("", "#(", ")")
    };
    // The rules of this place are also those of what is measured.
    let cited = look.map_or_else(String::new, |look| {
        format!("#show cite: benzaiten-cited(\"{}\")\n", look_name(look))
    });
    let calls = probes.map(|probe| {
        let run = format!("(table-probe, code-probe, missing-probe, w, lw) => {probe}");
        format!("{start}benzaiten-probe({run}){end}\n\n")
    });
    format!(
        "\n\n#let benzaiten-plain = {plain}\n#let benzaiten-alone = {alone}\n{page}{cited}{HELPERS}\n{}",
        calls.collect::<String>()
    )
}

/// Whether a probe gives the same measurement without the rest of the document.
/// All that it calls is known: nothing there has a number, leads to another place
/// or looks for one.
pub fn is_alone(probe: &str) -> bool {
    /// Functions, or what comes before the first dot.
    const KNOWN: &[&str] = &[
        "align",
        "block",
        "box",
        "bytes",
        "calc",
        "code-probe",
        "emph",
        "enum",
        "h",
        "highlight",
        "image",
        "layout",
        "line",
        "linebreak",
        "link",
        "list",
        "benzaiten-diagram",
        "benzaiten-fit",
        "benzaiten-kbd",
        "benzaiten-math",
        "benzaiten-split",
        "quote",
        "raw",
        "rgb",
        "strike",
        "strong",
        "sub",
        "super",
        "table",
        "table-probe",
        "terms",
        "text",
        "underline",
    ];
    fn known(node: &SyntaxNode) -> bool {
        use SyntaxKind::*;
        let own = match node.kind() {
            FuncCall => {
                let mut callee = node.children().next();
                while let Some(access) = callee.filter(|callee| callee.kind() == FieldAccess) {
                    callee = access.children().next();
                }
                let name = callee.map_or("", |callee| callee.leaf_text());
                // A formula on its own line can have a number, and any one can refer
                // to others.
                let named = node.children().flat_map(|args| args.children());
                let numbered = name == "benzaiten-math"
                    && named.filter(|arg| arg.kind() == Named).any(|arg| {
                        let is = |child: Option<&SyntaxNode>, text| {
                            child.is_some_and(|child| child.leaf_text() == text)
                        };
                        is(arg.children().last(), "true") || is(arg.children().next(), "refs")
                    });
                // `(a * b).to-absolute()`
                let value = callee.is_some_and(|callee| callee.kind() == Parenthesized);
                value || (KNOWN.contains(&name) && !numbered)
            }
            Label | Ref | Heading | Contextual | SetRule | ShowRule | LetBinding | ModuleImport
            | ModuleInclude | Error => false,
            _ => true,
        };
        own && node.children().all(known)
    }
    known(&parse_code(probe))
}

/// Whether Typst code of the user, a style or a template, can give a block another
/// look depending on what the rest of the document holds: it looks for something
/// there, counts, or adds elements that have a number. In doubt, it does.
pub fn reads_document(code: &str) -> bool {
    /// What looks for something, whatever the way it is written.
    const SEARCH: &[&str] = &[
        "counter",
        "eval",
        "figure-list",
        "figure-lists",
        "has-figures",
        "here",
        "locate",
        "location",
        "plugin",
        "position",
        "query",
        "state",
        "std",
    ];
    /// Elements with a number, or that show another one.
    const NUMBERED: &[&str] = &[
        "bibliography",
        "cite",
        "equation",
        "figure",
        "footnote",
        "heading",
        "math",
        "outline",
        "ref",
    ];
    /// Files whose functions are known.
    const FILES: &[&str] = &[
        "\"/@templates/report/common.typ\"",
        "\"/@templates/report/template.typ\"",
    ];
    fn reads(node: &SyntaxNode, parent: SyntaxKind) -> bool {
        use SyntaxKind::*;
        let mut children = node.children().filter(|child| !child.kind().is_trivia());
        match node.kind() {
            Ident | MathIdent => {
                let name = node.leaf_text().as_str();
                // The rules only name them.
                let rule = matches!(parent, SetRule | ShowRule);
                SEARCH.contains(&name) || (!rule && NUMBERED.contains(&name))
            }
            // `heading.where(level: 1)`, `figure.caption` in a rule.
            FieldAccess => {
                let names: Vec<&str> = children.clone().map(|n| n.leaf_text().as_str()).collect();
                match names[..] {
                    [name, ".", "where"] if NUMBERED.contains(&name) => false,
                    [name, ".", _] if parent == ShowRule && NUMBERED.contains(&name) => false,
                    _ => children.any(|child| reads(child, FieldAccess)),
                }
            }
            // The header and the footer are not around a block.
            SetRule
                if children
                    .clone()
                    .any(|n| n.kind() == Ident && n.leaf_text() == "page") =>
            {
                false
            }
            ModuleImport | ModuleInclude => {
                let mut files = children.clone().filter(|n| n.kind() == Str);
                !files.any(|file| FILES.contains(&file.leaf_text().as_str()))
                    || children.any(|child| reads(child, node.kind()))
            }
            Ref | Heading | Equation | Error => true,
            kind => children.any(|child| reads(child, kind)),
        }
    }
    reads(&parse(code), SyntaxKind::Markup)
}

/// Reads the measurements of a document compiled with its probes.
pub fn read(doc: &PagedDocument) -> Vec<BlockLayout> {
    let Some(label) = Label::new(PicoStr::intern(LABEL)) else {
        return Vec::new();
    };
    let probes = doc.introspector().query(&Selector::Label(label));
    let flag = |v: Option<&Value>| matches!(v, Some(Value::Bool(true)));
    probes
        .iter()
        .map(
            |probe| match probe.to_packed::<MetadataElem>().map(|m| &m.value) {
                Some(Value::Array(b)) => BlockLayout {
                    wide: flag(b.as_slice().first()),
                    tall: flag(b.as_slice().get(1)),
                    tall_landscape: flag(b.as_slice().get(2)),
                    missing: flag(b.as_slice().get(3)),
                    sizes: b.as_slice().get(4).and_then(lengths),
                    cuts: b.as_slice().get(5).map(numbers).unwrap_or_default(),
                    unfit: flag(b.as_slice().get(6)),
                },
                _ => BlockLayout::unknown(),
            },
        )
        .collect()
}

fn numbers(value: &Value) -> Vec<usize> {
    let Value::Array(values) = value else {
        return Vec::new();
    };
    let number = |value: &Value| match value {
        Value::Int(n) => usize::try_from(*n).unwrap_or(0),
        _ => 0,
    };
    values.iter().map(number).collect()
}

/// Lengths and arrays of lengths, as Typst code.
fn lengths(value: &Value) -> Option<String> {
    match value {
        Value::Length(length) if length.abs.to_pt().is_finite() => {
            Some(format!("{}pt", length.abs.to_pt()))
        }
        Value::Array(values) => {
            let values: Option<Vec<String>> = values.iter().map(lengths).collect();
            Some(format!("({},)", values?.join(", ")))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keep_all_the_probes_in_their_order() {
        let sizes = [1, 40_000, 20_000, 20_000, 5, 5];
        let found = groups(&sizes, |size| *size);
        assert_eq!(found.concat(), sizes);
        assert_eq!(found.len(), 4);
        // Larger than a group, alone.
        assert_eq!(found[1], [40_000]);
    }

    #[test]
    fn a_wrong_probe_does_not_spoil_the_others() {
        let all: Vec<usize> = (0..64).collect();
        let wide = BlockLayout {
            wide: true,
            ..Default::default()
        };
        let measure = |wrong: &[usize]| {
            let mut runs = 0;
            let found = measure_each(&all, |group| {
                runs += 1;
                let fails = group.iter().any(|i| wrong.contains(i));
                (!fails).then(|| vec![wide.clone(); group.len()])
            });
            assert_eq!(found.len(), all.len());
            let (known, unknown): (Vec<_>, Vec<_>) =
                found.into_iter().partition(|(_, layout)| *layout == wide);
            assert!(unknown.iter().all(|(_, e)| *e == BlockLayout::unknown()));
            assert!(wrong.iter().all(|i| unknown.iter().any(|(j, _)| i == j)));
            (known.len(), runs)
        };
        assert_eq!(measure(&[]), (64, 1));
        let (known, runs) = measure(&[40]);
        assert!(known >= 60 && runs <= 10, "{known} {runs}");
        // The time has a limit, whatever the number of wrong probes.
        let (_, runs) = measure(&all);
        assert!(runs <= 10, "{runs}");
        // The document itself is wrong: once more, without a probe.
        let mut runs = 0;
        let found = measure_each(&all, |_| {
            runs += 1;
            None
        });
        assert_eq!((found.len(), runs), (64, 2));
    }

    #[test]
    fn lengths_are_typst_code() {
        use typst::foundations::{Array, IntoValue};
        use typst::layout::Abs;
        let row: Array = [10.5, 0.1]
            .map(|n| Abs::pt(n).into_value())
            .into_iter()
            .collect();
        let all: Array = [Abs::pt(3.0).into_value(), row.into_value()]
            .into_iter()
            .collect();
        let all = lengths(&all.into_value());
        assert_eq!(all.as_deref(), Some("(3pt, (10.5pt, 0.1pt,),)"));
        assert_eq!(lengths(&Abs::pt(f64::INFINITY).into_value()), None);
        assert_eq!(lengths(&Value::None), None);
    }

    #[test]
    fn code_that_only_changes_the_look_does_not_read_the_document() {
        for code in [
            crate::DEFAULT_STYLE,
            "#set page(footer: context counter(page).display())",
            "#show figure: set block(above: 1em)\n#show figure.caption: strong",
            "#import \"/@templates/report/template.typ\": report\n\
             #let template(meta, body) = report(meta, body, color: rgb(\"#1f5fa8\"))",
        ] {
            assert!(!reads_document(code), "{code}");
        }
        for code in [
            "#show table: it => context counter(table).display()",
            "#show table: it => { let c = std.at(\"counter\"); it }",
            "#show table: it => figure(it, caption: [a])",
            "#show table: it => [#it @a]",
            "#show raw: it => context here().page()",
            "#show strong: it => footnote(it)",
            "#let f = figure\n#show table: f",
            "#show table: it => math.equation(block: true, it)",
            "#import \"other.typ\": *",
            "#include \"/@templates/report/template.typ\" + a",
            "#import \"/@templates/report/common.typ\": figure-list",
            "#let (",
        ] {
            assert!(reads_document(code), "{code}");
        }
    }

    #[test]
    fn a_block_without_a_reference_is_measured_alone() {
        for probe in [
            r#"table-probe((([*a*], [#raw("x");]),), table(columns: 1, table.header([a]), [\#b #emph[c];]))"#,
            r#"table-probe((), table(columns: 1, [#link("https://a.b")[c] #benzaiten-math(block: false, "x", "x");]))"#,
            r#"code-probe(raw(block: true, "x x\nx #footnote[a] <b>"))"#,
            "((900 / 16 * 1em).to-absolute() > 1.6 * w and lw > w, false, false)",
        ] {
            assert!(is_alone(probe), "{probe}");
        }
        assert!(!is_alone("missing-probe(benzaiten-is-missing(\"a\"))"));
        for cell in [
            "#benzaiten-ref(\"a\")[b]",
            "#link(label(\"a\"))[b]",
            "#footnote[a]",
            "a <b>",
            "@a",
            "#[#metadata(none)<a>]",
            "#figure([], caption: [a])",
            "#benzaiten-math(block: true, \"x\", \"x\");",
            "#benzaiten-math(block: false, refs: (\"a\", ), links: false, \"x\", \"x\");",
            "#list([a #cite(<b>)])",
            "#context 1",
            "#heading[a]",
            "#something-new[a]",
        ] {
            let probe = format!("table-probe((), table(columns: 1, [{cell}]))");
            assert!(!is_alone(&probe), "{probe}");
        }
    }
}
