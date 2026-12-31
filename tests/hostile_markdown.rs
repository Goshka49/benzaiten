//! Hostile Markdown: nothing in a document is read as Typst code or markup, and
//! one bad link or image never prevents the PDF.

use std::fs;
use std::path::Path;

use benzaiten::compile::compile_doc;
use benzaiten::{prepare, run, Args};
use clap::Parser as _;
use pulldown_cmark::{Event, Options, Parser, Tag};
use typst::layout::{Frame, FrameItem};

const SECRET: &str = "TOPSECRET";
/// One wide page without page numbers: the text of the PDF is the one of the
/// document, in the same order.
const STYLE: &str = "#set page(width: 3000pt, height: 3000pt, numbering: none)\n\
                     #set text(hyphenate: false)\n\
                     #set list(marker: [•])\n";
const PNG: &[u8] = include_bytes!("fixtures/1x1.png");

/// Folder with a file that must not be read, an image and the style.
fn folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("secret.txt"), SECRET).unwrap();
    fs::write(dir.path().join("ok.png"), PNG).unwrap();
    fs::write(dir.path().join("style.typ"), STYLE).unwrap();
    dir
}

struct Output {
    text: String,
    warnings: Vec<String>,
    source: String,
}

/// It says that it has 65535 pixels on each side, for a single one.
const HUGE_GIF: &[u8] = b"GIF89a\xff\xff\xff\xff\x80\0\0\0\0\0\xff\xff\xff\
    ,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

/// Text of the document as laid out, and warnings.
fn try_render(dir: &Path, md: &str) -> Result<Output, String> {
    let input = dir.join("doc.md");
    fs::write(&input, md).unwrap();
    let style = dir.join("style.typ");
    let args = Args::parse_from([Path::new("benzaiten"), &input, Path::new("--style"), &style]);
    let doc = prepare(&args).map_err(|e| format!("{e:#}"))?;
    let pages = compile_doc(&doc.source, &doc.access, &doc.template)
        .map_err(|e| format!("{e:#}\n{}", doc.source))?;
    let mut text = String::new();
    for page in pages.pages() {
        frame_text(&page.frame, &mut text);
    }
    Ok(Output {
        text,
        warnings: doc.warnings,
        source: doc.source,
    })
}

fn render(md: &str) -> Output {
    try_render(folder().path(), md).unwrap_or_else(|e| panic!("{md:?}: {e}"))
}

fn frame_text(frame: &Frame, out: &mut String) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Group(group) => frame_text(&group.frame, out),
            FrameItem::Text(text) => out.push_str(&text.text),
            _ => {}
        }
    }
}

/// Text without spaces, line breaks or list bullets.
fn squeeze(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '•' | '\u{200b}' | '\u{ad}'))
        .collect()
}

/// Text that a Markdown document shows, code and unknown tags included.
fn expected(md: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES;
    let mut text = String::new();
    for event in Parser::new_ext(md, options) {
        match event {
            Event::Text(t) | Event::Code(t) => text.push_str(&t),
            // The other tags are read, and show nothing.
            Event::InlineHtml(h) if &*h == "<x>" => text.push_str(&h),
            _ => {}
        }
    }
    squeeze(&text)
}

fn assert_text(md: &str) {
    let out = render(md);
    assert_eq!(squeeze(&out.text), expected(md), "{md:?}\n{}", out.source);
}

/// Seeded generator (xorshift): the same documents at each run.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }

    fn mix(&mut self, tokens: &[&str], max: usize) -> String {
        (0..=self.below(max)).map(|_| self.pick(tokens)).collect()
    }
}

/// Inline fragments that mean something in Typst, or in Markdown next to them.
const INLINE: &[&str] = &[
    "#read(\"secret.txt\")",
    "#panic()",
    "(read(\"secret.txt\"))",
    ".len()",
    ".a",
    "`",
    "``",
    "```",
    "` ",
    " `",
    "*",
    "**",
    "_",
    "__",
    "~~",
    "~",
    "[",
    "]",
    "(",
    ")",
    "](u)",
    "[a](u)",
    "[a]()",
    "[a](#none)",
    "\\",
    "\\\\",
    "/",
    "//",
    "/*",
    "*/",
    "-",
    "--",
    "-?",
    "+",
    "=",
    "==",
    "1",
    "1.",
    ".",
    "..",
    "...",
    ":",
    ";",
    "\"",
    "'",
    "$",
    "$x$",
    "<x>",
    "<",
    ">",
    "@x",
    "@",
    "&",
    "&#10;",
    "&#8232;",
    "&#96;",
    "&#92;",
    "&lt;",
    "%",
    "^",
    "{",
    "}",
    "u{41}",
    "!",
    "?",
    "http://",
    "https://a.b/(c",
    "h",
    "a",
    "b",
    "é",
    "½",
    "漢",
    " ",
    " ",
    " ",
    "<!-- c -->",
    "<!-- c -->",
    "<br>",
    "<b>",
];

/// Fragments that can open a block.
const BLOCK: &[&str] = &[
    "\n",
    "\n",
    "\n\n",
    "\n\n",
    "\n> ",
    "\n- ",
    "\n  - ",
    "\n3. ",
    "\n1. ",
    "\n# ",
    "\n## ",
    "\n    ",
    "\n```\n",
    "\n```c++ {x}\n",
    "\n```1a`\n",
    "\n~~~#panic()\n",
    "\n~~~~\n",
    "\n---\n",
    "\n===\n",
    "\n| a | b |\n|---|---|\n| ",
    " | ",
    "\n\nTable: ",
    "[^1]",
    "\n\n[^1]: ",
    "\n<div>",
    "</div>\n\n",
    "\n<!-- landscape -->\n",
    "\n<!-- /landscape -->\n",
    "\n<!-- page-break -->\n",
    "![",
    "](ok.png)",
    "](ok.png \"]#panic()\")",
    "](nope\\\"#panic().png)",
    "<img src=\"ok.png\" alt=\"\\\" + read('secret.txt')\" width=\"1%\">",
    "\n\n<img src='ok.png' width='20pt, #panic()'>\n\n",
    "- [ ] ",
    "\t",
    "\r",
    "\u{b}",
    "\u{c}",
    "\u{85}",
    "\u{2028}",
    "\u{2029}",
];

/// Documents of each random test. `HOSTILE_DOCUMENTS=2000` searches further.
fn documents() -> usize {
    std::env::var("HOSTILE_DOCUMENTS").map_or(25, |n| n.parse().unwrap())
}

fn check(failures: &[String]) {
    let shown = failures[..failures.len().min(5)].join("\n\n");
    assert!(failures.is_empty(), "{} failures\n{shown}", failures.len());
}

/// Lists add numbers and markers of their own, HTML blocks other texts.
fn shows_only_its_text(md: &str) -> bool {
    !Parser::new(md).any(|e| matches!(e, Event::Start(Tag::List(_) | Tag::HtmlBlock)))
}

/// A formula does not show its source.
fn has_formula(md: &str) -> bool {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH;
    Parser::new_ext(md, options).any(|e| matches!(e, Event::InlineMath(_) | Event::DisplayMath(_)))
}

/// A line of inline fragments in one of the places it can take.
fn place(random: &mut Random) -> String {
    let line = random.mix(INLINE, 12);
    match random.below(6) {
        0 => format!("# {line}"),
        1 => format!("> {line}"),
        2 => format!("| {line} | y |\n|---|---|\n| {line} | z |"),
        3 => format!("**{line}** ~~{line}~~ *{line}*"),
        4 => format!("<!-- landscape -->\n\n{line}\n\n<!-- /landscape -->"),
        _ => line,
    }
}

#[test]
fn random_inline_text_is_shown_as_written() {
    let dir = folder();
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut failures = Vec::new();
    for _ in 0..documents() {
        let mut md = "x".to_string();
        for _ in 0..12 {
            let part = place(&mut random);
            let longer = format!("{md}\n\n{part}\n\ny");
            // `: ` is the description of the line before.
            if !part.contains("![")
                && !part.starts_with(": ")
                && shows_only_its_text(&longer)
                && !has_formula(&longer)
            {
                md = longer;
            }
        }
        // The markers show nothing.
        let expected = expected(&md);
        match try_render(dir.path(), &md) {
            Ok(out) if squeeze(&out.text) == expected => {}
            Ok(out) => failures.push(format!(
                "{md:?}\n  got  {}\n  want {expected}",
                squeeze(&out.text)
            )),
            Err(e) => failures.push(format!("{md:?}\n  {e}")),
        }
    }
    check(&failures);
}

#[test]
fn random_blocks_compile_and_run_nothing() {
    let dir = folder();
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let mut failures = Vec::new();
    for _ in 0..documents() {
        let md: String = (0..30)
            .map(|_| random.mix(BLOCK, 2) + &random.mix(INLINE, 5))
            .collect();
        match try_render(dir.path(), &md) {
            Ok(out) if !out.text.contains(SECRET) => {}
            Ok(_) => failures.push(format!("{md:?}\n  the secret was read")),
            Err(e) => failures.push(format!("{md:?}\n  {e}")),
        }
    }
    check(&failures);
}

/// Pieces of formulas, correct or not, and what could leave a formula.
const LATEX: &[&str] = &[
    "x",
    "1",
    " ",
    " ",
    "é",
    "漢",
    "+",
    "=",
    "'",
    ",",
    ";",
    ":",
    "/",
    "//",
    "/*",
    "*/",
    "*",
    "&",
    "\\\\",
    "^",
    "_",
    "^2",
    "_{i}",
    "{",
    "}",
    "{",
    "}",
    "[",
    "]",
    "(",
    ")",
    "|",
    "\"",
    "`",
    "@x",
    "<x>",
    "#",
    "#1",
    "%",
    "~",
    "\\",
    "#read(\"secret.txt\")",
    "#panic()",
    "\"#read(\"secret.txt\")",
    "read(\"secret.txt\")",
    "\\iftypst #read(\"secret.txt\") \\fi",
    "\\text{\"+read(\"secret.txt\")+\"}",
    "\\text{",
    "\\text{\\u{22}#panic()}",
    "\\input{secret.txt}",
    "\\newcommand{\\a}{\\a\\a}",
    "\\def\\a{\\a}\\a",
    "\\color{red}",
    "\\color{\"#panic()}",
    "\\textcolor{blue}{x}",
    "\\tag{\"#panic()}",
    "\\tag{1}",
    "\\label{a}",
    "\\operatorname{\"#panic()}",
    "\\begin{array}{c|\"r}",
    "\\begin{array}{c|r}",
    "\\hline",
    "\\end{array}",
    "\\begin{cases}",
    "\\end{cases}",
    "\\begin{aligned}",
    "\\end{aligned}",
    "\\begin{#panic()}",
    "\\hspace{1em}",
    "\\hspace{\"1pt}",
    "\\frac",
    "\\sqrt[3]{x}",
    "\\left(",
    "\\right)",
    "\\big|",
    "\\sum",
    "\\limits",
    "\\not=",
    "\\alpha",
    "\\mathbb{R}",
    "\\hat",
    "\\bf",
    "\\over",
    "\\boxed{",
    "\\underbrace{x}",
    "\\xrightarrow[a]{b}",
    "\\newcommand{\\a}{",
    "\\def\\a#1{\\a",
    "\\def\\a{#read(\"secret.txt\")}",
    "\\renewcommand\\frac[2][x]{#1#2}",
    "\\a",
    "\\label{a}",
    "\\label{\")#panic(\"}",
    "\\ref{a}",
    "\\eqref{\")#panic(\"}",
];

#[test]
fn random_formulas_compile_and_run_nothing() {
    let dir = folder();
    let mut random = Random(0x9216_d5d9_8979_fb1b);
    let mut failures = Vec::new();
    for _ in 0..documents() {
        let mut md = String::new();
        for _ in 0..40 {
            let latex = random.mix(LATEX, 7);
            md += &match random.below(6) {
                0 => format!("$${latex}$$\n\n"),
                1 => format!("```math\n{latex}\n```\n\n"),
                2 => format!("# a ${latex}$ b\n\n"),
                3 => format!("| a |\n|---|\n| ${latex}$ |\n\n"),
                4 => format!("- [a ${latex}$](u)[^1]\n\n[^1]: $${latex}$$\n\n"),
                _ => format!("a ${latex}$#panic() ${latex}$(read(\"secret.txt\"))\n\n"),
            };
        }
        match try_render(dir.path(), &md) {
            Ok(out) if !out.text.contains(SECRET) => {}
            Ok(_) => failures.push(format!("{md:?}\n  the secret was read")),
            Err(e) => failures.push(format!("{md:?}\n  {:.2000}", e)),
        }
    }
    check(&failures);
}

/// HTML of all kinds, balanced or not.
const HTML: &[&str] = &[
    "<b>",
    "</b>",
    "<i>",
    "</i>",
    "<u>",
    "</u>",
    "<sub>",
    "</sub>",
    "<kbd>",
    "</kbd>",
    "<mark>",
    "</mark>",
    "<small>",
    "</small>",
    "<code>",
    "</code>",
    "<a href=\"u\">",
    "</a>",
    "<a href=\"#none\">",
    "<a href='#t'>",
    "<a name='t'></a>",
    "<a id=t>",
    "<br>",
    "<hr>",
    "<hr/>",
    "<h1>",
    "</h1>",
    "<h2 align=\"center\">",
    "</h2>",
    "<h3 id='t'>",
    "</h3>",
    "<p>",
    "</p>",
    "<p align=center>",
    "<div>",
    "</div>",
    "<div align=\"right\">",
    "<center>",
    "</center>",
    "<span>",
    "</span>",
    "<ul>",
    "</ul>",
    "<ol start=3>",
    "</ol>",
    "<li>",
    "<li>",
    "</li>",
    "<blockquote>",
    "</blockquote>",
    "<details>",
    "</details>",
    "<summary>",
    "</summary>",
    "<table>",
    "<table>",
    "</table>",
    "<thead>",
    "</thead>",
    "<tbody>",
    "<tr>",
    "<tr>",
    "</tr>",
    "<th>",
    "</th>",
    "<td>",
    "<td>",
    "<td>",
    "</td>",
    "<td colspan=2>",
    "<td rowspan=3 align=right>",
    "<th colspan=9999 rowspan=9999>",
    "<td rowspan=0>",
    "<caption>",
    "</caption>",
    "<dl>",
    "</dl>",
    "<dt>",
    "<dd>",
    "</dd>",
    "<img src=\"ok.png\">",
    "<img src='ok.png' width='900'>",
    "<img src='no.png' height=20>",
    "<picture>",
    "<source srcset='x'>",
    "</picture>",
    "<pre>",
    "</pre>",
    "<video controls>",
    "</video>",
    "<input type=checkbox checked>",
    "<x>",
    "<b",
    "<a href=\"",
    "\">",
    "<i class='",
    "'>",
    "</",
    "&nbsp;",
    "&#93;",
    "&quot;",
    "<a href='x\"#panic()'>",
    "<p align='center)[#panic()]'>",
    "<ol start='1)#panic()'>",
    "<h1 id=\"x> #panic()\">",
];

/// Markdown between the pieces of HTML.
const BETWEEN: &[&str] = &[
    "",
    "",
    "",
    "",
    " ",
    " ",
    "\n",
    "\n",
    "\n\n",
    "\n\n",
    "\n\n",
    "**",
    "*",
    "`",
    "\n\n- ",
    "\n  - ",
    "\n\n> ",
    "\n\n# ",
    "\n\n```\n",
    "\n\n[^1]: ",
    "[^1]",
    "\n\n| a | b |\n|---|---|\n| ",
    " | ",
    "\n\n---\n\n",
    "[",
    "](u)",
    "\n: ",
    "\n\n> [!NOTE]\n> ",
    "\n\n<!-- landscape -->\n\n",
    "\n\n<!-- page-break -->\n\n",
    "#read(\"secret.txt\")",
    "] #panic()",
    "\\",
];

#[test]
fn random_html_compiles_and_keeps_its_text() {
    let dir = folder();
    let mut random = Random(0x9e6c_63d0_876a_3f6b);
    let mut failures = Vec::new();
    for _ in 0..4 * documents() {
        let mut md = String::new();
        for i in 0..40 {
            md.push_str(random.pick(HTML));
            md.push_str(random.pick(BETWEEN));
            // Always outside a tag, unless an attribute is left open.
            md.push_str(&format!("w{i}w"));
            md.push_str(random.pick(BETWEEN));
        }
        let out = match try_render(dir.path(), &md) {
            Ok(out) => out,
            Err(e) => {
                failures.push(format!("{md:?}\n  {e}"));
                continue;
            }
        };
        if out.text.contains(SECRET) {
            failures.push(format!("{md:?}\n  the secret was read"));
        }
        // The text left out is only the one of an attribute, or of a footnote
        // without a reference.
        let quoted = [
            "<a href=\"",
            "\">",
            "<i class='",
            "'>",
            "<b",
            "</",
            "[^1]: ",
            "](u)",
        ];
        if quoted.iter().any(|q| md.replace("=\"u\">", "").contains(q)) {
            continue;
        }
        let text = squeeze(&out.text);
        let lost: Vec<String> = (0..40)
            .map(|i| format!("w{i}w"))
            .filter(|w| !text.contains(w))
            .collect();
        if !lost.is_empty() {
            failures.push(format!("{md:?}\n  lost {lost:?}\n  {text}"));
        }
    }
    check(&failures);
}

#[test]
fn every_punctuation_is_shown_as_written() {
    let marks = (' '..='~').filter(|c| c.is_ascii_punctuation());
    // As entities: Markdown gives them no meaning, Typst must not either.
    let mut md = "x".to_string();
    for c in marks {
        let c = format!("&#{};", c as u32);
        for text in [
            format!("{c} a"),
            format!("{c}a{c} b"),
            format!("{c}{c}a"),
            format!("{c}{c}{c} a"),
            format!("a {c} b"),
            format!("a{c}b{c}{c}c {c}{c}{c}"),
            format!("a<br>{c} b<br>{c}{c}"),
            format!("1{c} a"),
            format!("**{c}**{c}*{c}*<!-- c -->{c}1"),
            format!("[a](u){c}b [a](u){c}{c}"),
        ] {
            md.push_str(&format!("\n\n{text}\n\n> {text}"));
        }
    }
    assert_text(&md);
}

#[test]
fn inline_code_is_never_typst_code() {
    for md in [
        "``a`b``",
        "``` `a` #read(\"secret.txt\") `b` ```",
        "``` ``rust x`` ``` `` ` `` ` `` `",
        "``  a` ``(b) ``a` ``.len() ``a` ``; ``a` ``[c]",
        "`\"a\\` ``\"`\\``",
        "# ``a`b`` #\n\ntext",
        "> ``a`b``",
        "| ``a`b`` | `` ` `` |\n|---|---|\n| ```a``b #panic()``` | c |",
        "Table: ``a`b``\n\n| a |\n|---|\n| b |",
        "[``a`b``](u)**``a`b``**",
    ] {
        let out = render(md);
        assert!(!out.text.contains(SECRET), "{md}");
        let (got, want) = (squeeze(&out.text), expected(md));
        // The template numbers the tables.
        let want = want.replace("Table:", "Table1:");
        if md.starts_with("Table:") {
            assert!(got.contains("a`b"), "{md}: {got}");
        } else {
            assert_eq!(got, want, "{md}");
        }
    }
    let out = render("a[^1]\n\n[^1]: ``a`b #panic()``");
    assert!(squeeze(&out.text).contains("a`b#panic()"), "{}", out.text);
}

#[test]
fn heading_with_backticks_reaches_the_table_of_contents() {
    let dir = folder();
    let input = dir.path().join("doc.md");
    fs::write(&input, "# T\n\n## ``a`b #panic()``\n\ntext").unwrap();
    let mut args = Args::parse_from([Path::new("benzaiten"), &input]);
    args.toc = true;
    run(args).unwrap();
    assert!(dir.path().join("doc.pdf").exists());
}

#[test]
fn code_blocks_are_never_typst_code() {
    let ticks = "`".repeat(40);
    let long = format!("~~~\n{ticks}\n#panic()\n{ticks}`\n~~~");
    for md in [
        long.as_str(),
        "```1c\nx\n```",
        "```-x\ny\n```",
        "```c++\nx\n```",
        "```{.rust}\nx\n```",
        "~~~a`b`#panic()\nx\n~~~",
        "```\n\n```",
        "~~~\n```\n#panic()\n~~~",
        "- a\n\n  ```\n  b\u{2028}#panic()\u{b}c\u{85}d\n  ```",
        "```\r\na\r\n#panic()\r\n```\r\n",
    ] {
        assert_text(md);
    }
}

#[test]
fn text_next_to_markup_is_not_code() {
    for md in [
        // A backslash before the bracket that ends a call.
        "~~a\\\\~~(read(\"secret.txt\"))",
        // `/*` and `*/` made of a slash and a style.
        "a/**b** c",
        "**src/** and **b**/c",
        // A dropped comment.
        "**b**<!-- c -->c and ~~a~~.<!-- c -->len()",
        "1<!-- c -->. a",
        // The last line break of a block.
        "> a<br>",
        "| a<br> |\n|---|\n| b |",
        // Line breaks of Typst that Markdown does not have.
        "a&#8232;= b",
        "# a<br>b",
        "![a ![b](nope) c",
    ] {
        if md.starts_with('!') {
            assert!(render(md).text.contains('c'), "{md}");
        } else {
            assert_text(md);
        }
    }
    for md in ["3. a<br>", "a[^1]\n\n[^1]: b<br>", "> -"] {
        render(md);
    }
}

#[test]
fn links_without_an_address_are_plain_text() {
    let long = format!("[text](https://a.b/{})", "c".repeat(9000));
    for md in [
        "[text]()",
        "[text](<>)",
        "[text](<  >)",
        "[text](&#32;)",
        &long,
    ] {
        let out = render(md);
        assert_eq!(out.text, "text", "{md:.40}");
        assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
        assert!(out.warnings[0].contains("text"), "{:?}", out.warnings);
        assert!(!out.source.contains("#link"), "{md:.40}");
    }
    render(&format!("https://a.b/{}", "c".repeat(9000)));
}

#[test]
fn unreadable_images_leave_a_placeholder() {
    let dir = folder();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\">";
    let linked = format!("{svg}<image href=\"nope.png\" width=\"5\" height=\"5\"/></svg>");
    let wrong: [(&str, &[u8], &str); 12] = [
        ("cut.png", &PNG[..PNG.len() / 2], "unreadable image"),
        ("text.png", b"hello", "unreadable image"),
        ("empty.jpg", b"", "unreadable image"),
        ("empty.gif", b"", "unreadable image"),
        ("text.webp", b"hello", "unreadable image"),
        ("cut.svg", svg.as_bytes(), "unreadable image"),
        ("linked.svg", linked.as_bytes(), "unreadable image"),
        ("text.svgz", b"hello", "unreadable image"),
        ("text.pdf", b"%PDF-1.7", "unreadable image"),
        ("a.bmp", b"BM\0\0", "unsupported image format"),
        ("a.tiff", b"II*\0", "unsupported image format"),
        ("huge.gif", HUGE_GIF, "image too large"),
    ];
    let mut md = "![](ok.png)\n\n![](ok.svg)\n\nend\n\n".to_string();
    fs::write(dir.path().join("ok.svg"), format!("{svg}</svg>")).unwrap();
    for (name, data, _) in wrong {
        fs::write(dir.path().join(name), data).unwrap();
        md.push_str(&format!("![]({name})\n\ninline ![]({name}) image\n\n"));
    }
    let out = try_render(dir.path(), &md).unwrap();
    assert_eq!(out.warnings.len(), 2 * wrong.len(), "{:?}", out.warnings);
    for (name, _, problem) in wrong {
        let message = format!("{problem}: {name}");
        let warned = |w: &&String| w.ends_with(&message);
        assert_eq!(out.warnings.iter().filter(warned).count(), 2, "{name}");
        assert_eq!(out.text.matches(&message).count(), 2, "{}", out.text);
    }
    assert!(out.text.contains("end"));
}

#[test]
fn impossible_image_widths_are_ignored() {
    for width in [
        "inf", "nan%", "-20", "0", "0%", "-5%", "1e300", "1,", "20em",
    ] {
        for md in [
            format!("<img src=\"ok.png\" width=\"{width}\">"),
            format!("a <img src=\"ok.png\" width=\"{width}\"> b"),
        ] {
            let out = render(&md);
            assert_eq!(out.warnings.len(), 1, "{md}: {:?}", out.warnings);
            assert!(out.warnings[0].contains(width), "{:?}", out.warnings);
        }
    }
    let out = render("<img src=\"ok.png\" width=\"auto\"> <img src=\"ok.png\" width=\"50 %\">");
    assert!(out.warnings.is_empty(), "{:?}", out.warnings);
}

#[test]
fn deep_nesting_is_flattened() {
    let quotes = format!("{}deep", "> ".repeat(3000));
    let mixed = format!("{}**deep** end", "> - ".repeat(40));
    let lists: String = (0..60)
        .map(|i| format!("{}- deep\n", "  ".repeat(i)))
        .collect();
    let styles = format!("{}deep{}", "*a **b ".repeat(200), "** a*".repeat(200));
    for (md, count) in [(quotes, 1), (mixed, 1), (lists, 60), (styles, 1)] {
        let out = render(&md);
        assert_eq!(out.text.matches("deep").count(), count, "{md:.60}");
        assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    }
    let usual = "> > > - a\n> > >   - b\n> > >     - **c *d***";
    assert!(render(usual).warnings.is_empty());
}

#[test]
fn heading_in_a_footnote_does_not_take_the_target_of_a_link() {
    let out = render("[a](#b) c[^1]\n\n[^1]: # x\n\n# b\n\n# y");
    assert!(out.source.contains("= b <heading-1>"), "{}", out.source);
}

#[test]
fn a_nul_character_never_hides_nor_runs_the_text() {
    // Both were read as the marks of the line numbers.
    let escaped = render("a <code>x \\@b</code> after\n\nlast");
    assert_eq!(squeeze(&escaped.text), "ax@bafterlast");
    let link = render("a [](#%00) after\n\nlast");
    assert!(squeeze(&link.text).ends_with("afterlast"), "{}", link.text);
    for code in [
        "[](#%00) <code>\\@#panic() //</code>",
        "[](#%00) <code>\\@#raw(read(\"secret.txt\")) //</code>",
        "[](#%00) <samp>&#0;\\@#panic() //</samp>",
    ] {
        let out = render(code);
        assert!(!out.text.contains(SECRET), "{}", out.source);
        assert!(out.text.contains("//"), "{}", out.source);
    }
}

#[test]
fn a_citation_can_follow_a_style() {
    let dir = folder();
    let source = "@book{k, title = {T}, author = {Au, B}, year = 2000}";
    fs::write(dir.path().join("r.bib"), source).unwrap();
    let md = "---\nbibliography: r.bib\n---\n**a**[see @k] *b*[see @k]";
    let out = try_render(dir.path(), md).unwrap_or_else(|e| panic!("{e}"));
    assert!(out.text.contains("asee"), "{}", out.text);
}

#[test]
fn what_follows_a_call_is_not_code() {
    let dir = folder();
    let source = "@book{k, title = {T}, author = {Au, B}, year = 2000}";
    fs::write(dir.path().join("r.bib"), source).unwrap();
    for text in [
        "<u>x</u>[.at(\"z\", default: read(\"secret.txt\")) @k]",
        "<u>x</u>.[at(\"z\", default: read(\"secret.txt\")) @k]",
        "<u>x</u>[(read(\"secret.txt\")) @k]",
        "<u>x</u>.*len* ~~x~~.*a*",
    ] {
        let md = format!("---\nbibliography: r.bib\n---\n{text}");
        let out = try_render(dir.path(), &md).unwrap_or_else(|e| panic!("{e}"));
        assert!(!out.text.contains(SECRET), "{}", out.source);
        let shown = squeeze(&out.text);
        assert!(
            shown.contains("secret.txt") || shown.contains("x.len"),
            "{shown}"
        );
    }
}

#[test]
fn deep_footnotes_inside_footnotes_compile() {
    for (open, close) in [
        ("<u>".repeat(41), "</u>".repeat(41)),
        ("3. ".repeat(20), String::new()),
        (
            "x ".to_string() + &"<table><tr><td>".repeat(2) + &"<u>".repeat(12),
            String::new(),
        ),
    ] {
        let mut md = "a[^0]\n\n".to_string();
        for i in 0..8 {
            md.push_str(&format!("[^{i}]: {open}note[^{}]{close}\n\n", i + 1));
        }
        md.push_str("[^8]: end");
        let out = render(&md);
        assert!(out.text.contains("note"), "{md}");
        assert!(out.warnings.iter().any(|w| w.contains("too many")), "{md}");
    }
}

#[test]
fn huge_tables_and_numbers_compile_in_a_short_time() {
    let start = std::time::Instant::now();
    let row = |cell: &str| format!("|{}\n", cell.repeat(3000));
    let wide = row("a|") + &row("-|") + &row("b|");
    let out = render(&wide);
    assert_eq!(out.text.matches('b').count(), 3000);
    assert!(out.warnings[0].contains("too many columns"));
    let spans = "<td colspan=1000 rowspan=0>a".repeat(1000);
    let rows = "<tr><td>b".repeat(20_000);
    let out = render(&format!("<table><tr>{spans}{rows}</table>"));
    assert_eq!(out.text.matches('b').count(), 20_000);
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());

    let list = render("<ol start=\"18446744073709551615\"><li>a</li><li>b</li></ol>");
    assert_eq!(squeeze(&list.text), "1.a2.b");
}

#[test]
fn an_svg_does_not_hide_a_huge_image() {
    use std::io::Write;

    let dir = folder();
    let svg = |inside: &str| {
        format!("<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'>{inside}</svg>")
    };
    let image = |address: &str| svg(&format!("<image width='5' height='5' href='{address}'/>"));
    let percent = |data: &[u8]| -> String { data.iter().map(|b| format!("%{b:02x}")).collect() };
    let compressed = |text: &str| {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        out.write_all(text.as_bytes()).unwrap();
        out.finish().unwrap()
    };
    let bomb = compressed(&svg(&" ".repeat(60 << 20)));
    let huge = image(&format!("data:image/gif,{}", percent(HUGE_GIF)));
    let good = image(&format!("data:image/png,{}", percent(PNG)));
    let write = |name: &str, data: &[u8]| fs::write(dir.path().join(name), data).unwrap();
    write("huge.gif", HUGE_GIF);
    write("bomb.svgz", &bomb);
    let inside = format!("data:image/svg+xml,{}", percent(&bomb));
    write("inside.svg", image(&inside).as_bytes());
    write("huge.svg", huge.as_bytes());
    write("linked.svg", image("huge.gif").as_bytes());
    write("good.svg", good.as_bytes());
    write("good.svgz", &compressed(&good));
    write("good-link.svg", image("ok.png").as_bytes());
    let address = |svg: &str| format!("data:image/svg+xml,{}", percent(svg.as_bytes()));

    for (wrong, problem) in [
        ("bomb.svgz", "image too large"),
        ("inside.svg", "image too large"),
        ("huge.svg", "image too large"),
        ("linked.svg", "image too large"),
        (&address(&huge), "image too large"),
    ] {
        let out = try_render(dir.path(), &format!("![]({wrong})\n")).unwrap();
        assert_eq!(out.warnings.len(), 1, "{wrong:.40}: {:?}", out.warnings);
        assert!(out.warnings[0].contains(problem), "{:?}", out.warnings);
    }
    for good in ["good.svg", "good.svgz", "good-link.svg", &address(&good)] {
        let out = try_render(dir.path(), &format!("![]({good})\n")).unwrap();
        assert!(out.warnings.is_empty(), "{good:.40}: {:?}", out.warnings);
    }
}

#[test]
fn a_folder_can_have_the_name_of_those_of_the_program() {
    let dir = folder();
    let place = dir.path().join("@templates/report");
    fs::create_dir_all(&place).unwrap();
    fs::write(place.join("a.png"), PNG).unwrap();
    for path in ["@templates/report/a.png", "./@templates/report/a.png"] {
        let out = try_render(dir.path(), &format!("![]({path})\n")).unwrap();
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
    }
}

/// The PDF text is whole, without a character that a line break would have left.
fn assert_whole(out: &Output, words: &[&str]) {
    assert!(!out.text.contains('\u{200b}'), "{}", out.source);
    let text = squeeze(&out.text);
    for word in words {
        assert!(text.contains(word), "{word} in {text}");
    }
}

/// Right end of the text that goes furthest, compared to the width of its page.
fn rightmost(dir: &Path, md: &str, template: &str) -> f64 {
    fn walk(frame: &Frame, x: f64, out: &mut f64) {
        for (at, item) in frame.items() {
            let x = x + at.x.to_pt();
            match item {
                FrameItem::Group(group) => walk(&group.frame, x + group.transform.tx.to_pt(), out),
                FrameItem::Text(text) => *out = out.max(x + text.width().to_pt()),
                _ => {}
            }
        }
    }
    let input = dir.join("doc.md");
    fs::write(&input, md).unwrap();
    let args = ["benzaiten", "-t", template, input.to_str().unwrap()];
    let doc = prepare(&Args::parse_from(args)).unwrap();
    let pages = compile_doc(&doc.source, &doc.access, &doc.template).unwrap();
    let ends = pages.pages().iter().map(|page| {
        let mut end = 0.0;
        walk(&page.frame, 0.0, &mut end);
        end / page.frame.width().to_pt()
    });
    ends.fold(0.0, f64::max)
}

#[test]
fn a_word_longer_than_a_line_stays_on_the_page() {
    let word = "Zx9".repeat(60);
    let tail = "a".repeat(200);
    let cells = format!("<tr><td colspan=2>{word}</td></tr><tr><td>a</td><td>{word}</td></tr>");
    for md in [
        format!("Text {word} and more.\n"),
        format!("- a\n  - b\n    1. {word}\n"),
        format!("> {word}\n\n**{word}** and *a{word}*\n"),
        format!("# T\n\n## Part {word}\n"),
        format!("# {word}\n\ntext\n"),
        format!("Note[^1]\n\n[^1]: The {word}\n"),
        format!("[{word}](https://a.example) https://a.example/{tail}\n"),
        format!("Code `{word}` and\n\n```\ntoken {word} end\n```\n"),
        format!("Table: The {word}\n\n| a |\n|---|\n| {word} |\n"),
        format!("<table>{cells}</table>\n"),
        format!("<table><tr><td><table>{cells}</table></td></tr></table>\n"),
    ] {
        let words = [word.as_str()];
        assert_whole(&render(&md), if md.contains(&word) { &words } else { &[] });
        for template in ["default", "report"] {
            let end = rightmost(folder().path(), &md, template);
            assert!(end < 0.96, "{template}: {end}: {md}");
        }
    }
}

#[test]
fn a_word_that_fits_on_a_line_is_not_split() {
    let hash = "0123456789abcdef".repeat(4);
    let md =
        format!("Some text that comes before {hash}, `{hash}`.\n\n```\nsum {hash} file\n```\n");
    let out = render(&md);
    // In one piece each time.
    assert_eq!(out.text.matches(&hash).count(), 3, "{}", out.text);
    assert_whole(&out, &[]);
    let word = "Donaudampfschifffahrtsgesellschaft";
    assert!(!render(word).source.contains(&format!("(\"{word}")));
}

#[test]
fn code_can_hold_many_long_words() {
    let hash = "0123456789abcdef".repeat(4);
    let lines = format!("{hash}  file.iso\n").repeat(1500);
    let line = format!("{hash} ").repeat(700);
    let out = render(&format!("```\n{lines}```\n\n```\n{line}\n```\n"));
    assert_eq!(squeeze(&out.text).matches(&hash).count(), 2200);
}

#[test]
fn a_table_in_a_split_column_keeps_its_own_columns() {
    let word = "Zx9".repeat(60);
    let inner = "<table><tr><td>one<td>two<td>three<td>four</table>";
    let md = format!(
        "<table><tr><td>{word}</td><td>{word}</td></tr><tr><td>a</td><td>{inner}</td></tr></table>"
    );
    assert_whole(&render(&md), &["onetwothreefour", &word]);
}

fn long_table(columns: usize, rows: usize) -> String {
    let line = |cell: &dyn Fn(usize) -> String| {
        let cells: Vec<String> = (0..columns).map(cell).collect();
        format!("| {} |\n", cells.join(" | "))
    };
    let mut md = line(&|x| format!("h{x}")) + &line(&|_| "---".to_string());
    for y in 0..rows {
        md.push_str(&line(&|x| format!("identifier{y}x{x}z word")));
    }
    md
}

#[test]
fn a_long_table_is_shown_whole() {
    let start = std::time::Instant::now();
    // In the text, and where its place is not known.
    for quote in ["", "> "] {
        let md: String = long_table(12, 600)
            .lines()
            .map(|line| format!("{quote}{line}\n"))
            .collect();
        let out = render(&md);
        assert!(!out.text.contains('\u{200b}'));
        let text = squeeze(&out.text);
        for y in [0, 1, 299, 599] {
            for x in 0..12 {
                assert!(text.contains(&format!("identifier{y}x{x}zword")), "{y} {x}");
            }
        }
        let end = rightmost(folder().path(), &md, "default");
        assert!(end < 0.96, "{end}");
    }
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

#[test]
fn a_table_without_room_for_its_columns_becomes_paragraphs() {
    let out = render(&long_table(200, 15));
    assert_eq!(out.warnings.len(), 1, "{:?}", out.warnings);
    assert!(out.warnings[0].contains("table too wide for the page"));
    assert!(squeeze(&out.text).contains("identifier14x199zword"));
}

/// Repeated on each page, the header and its note left no room for the rows, and the
/// pages never ended.
#[test]
fn a_tall_header_with_a_footnote_has_an_end() {
    let dir = folder();
    let style = "#set page(width: 300pt, height: 200pt, margin: 20pt, numbering: none)";
    fs::write(dir.path().join("style.typ"), style).unwrap();
    fs::write(dir.path().join("s.bib"), "@book{a, title={T}, year=2020}").unwrap();
    let notes = "bibliography: s.bib\ncitation-style: chicago-notes";
    for (header, note) in [("lang: en", "[^1]"), (notes, "[@a]")] {
        for lines in 1..14 {
            let tall = "a<br>".repeat(lines);
            for rows in ["| b |\n", "| b<br>b<br>b<br>b |\n"] {
                let md = format!(
                    "---\n{header}\n---\n\n| {tall}x{note} |\n|---|\n{rows}| end |\n\n[^1]: Note\n"
                );
                let out = try_render(dir.path(), &md).unwrap();
                assert!(out.text.contains("end"), "{lines} {}", out.text);
            }
        }
    }
}

#[test]
fn a_table_tells_what_it_does_not_show() {
    let mut md = "| a |\n|---|\n".to_string();
    for y in 0..60_010 {
        md.push_str(&format!("| {y} |\n"));
    }
    let result = benzaiten::convert::convert(&md, &Default::default());
    let message = "table with more than 60000 cells: its last 11 rows are not shown";
    assert_eq!(result.warnings, [message]);
    assert!(result.body.contains(message));
    assert!(result.body.contains("[59998]") && !result.body.contains("[59999]"));
}
