//! PDF standards: names, options of the PDF, and messages for the author.

use std::path::{Path, PathBuf};
use std::process::Command;

struct Folder(tempfile::TempDir);

struct Output {
    ok: bool,
    err: String,
    pdf: Vec<u8>,
}

impl Output {
    fn has(&self, text: &str) -> bool {
        self.pdf.windows(text.len()).any(|w| w == text.as_bytes())
    }

    fn lines(&self) -> Vec<&str> {
        self.err.lines().map(str::trim).collect()
    }
}

impl Folder {
    fn new() -> Self {
        let folder = Self(tempfile::tempdir().unwrap());
        // Opaque: PDF/A-1 refuses transparency.
        image::RgbImage::new(4, 4)
            .save(folder.path("a.png"))
            .unwrap();
        folder
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn command(&self, md: &str, args: &[&str]) -> Command {
        std::fs::write(self.path("doc.md"), md).unwrap();
        let _ = std::fs::remove_file(self.path("doc.pdf"));
        let mut command = Command::new(env!("CARGO_BIN_EXE_benzaiten"));
        command
            .current_dir(self.0.path())
            .env("HOME", self.0.path())
            .env("APPDATA", self.0.path())
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("SOURCE_DATE_EPOCH")
            .arg("doc.md")
            .args(args);
        command
    }

    fn output(&self, mut command: Command) -> Output {
        let out = command.output().unwrap();
        Output {
            ok: out.status.success(),
            err: String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
            pdf: std::fs::read(self.path("doc.pdf")).unwrap_or_default(),
        }
    }

    fn run(&self, md: &str, args: &[&str]) -> Output {
        self.output(self.command(md, args))
    }
}

/// Converts a document that has to pass, for some standards.
fn passes(folder: &Folder, md: &str, args: &[&str]) {
    for standard in ["a-1b", "a-2a", "a-3b", "a-4", "a-2a,ua-1"] {
        // The font of some systems draws these boxes with transparent images.
        let boxes = md.replace("- [x]", "-").replace("- [ ]", "-");
        let md = if standard == "a-1b" { &boxes } else { md };
        let args = [args, &["--pdf-standard", standard]].concat();
        let out = folder.run(md, &args);
        assert!(out.ok, "{standard}: {}\n{md}", out.err);
        assert!(!out.err.contains("warning"), "{standard}: {}", out.err);
    }
}

#[test]
fn a_standard_is_written_in_the_pdf() {
    let folder = Folder::new();
    for name in ["a-2b", "PDF/A-2b", "pdfa2b", "A_2B"] {
        let out = folder.run("# T\n", &["--pdf-standard", name]);
        assert!(out.ok, "{name}: {}", out.err);
        assert!(out.has("<pdfaid:part>2</pdfaid:part>"), "{name}");
        assert!(out.has("<pdfaid:conformance>B</pdfaid:conformance>"));
        assert!(out.has("/CreationDate"));
    }
    let list = "---\npdf-standard: [a-2a, PDF/UA-1]\n---\n# T\n";
    let out = folder.run(list, &[]);
    assert!(out.ok, "{}", out.err);
    assert!(out.has("<pdfuaid:part>1</pdfuaid:part>") && out.has("<pdfaid:part>2</pdfaid:part>"));
}

#[test]
fn nothing_changes_without_a_standard() {
    let folder = Folder::new();
    for md in ["# T\n", "---\npdf-standard: false\n---\n# T\n"] {
        let out = folder.run(md, &[]);
        assert!(out.ok, "{}", out.err);
        assert!(!out.has("pdfaid") && !out.has("/CreationDate"));
    }
}

#[test]
fn the_command_line_replaces_the_setting() {
    let folder = Folder::new();
    let md = "---\npdf-standard: a-2b\n---\n# T\n";
    let out = folder.run(md, &["--pdf-standard", "a-3b"]);
    assert!(out.has("<pdfaid:part>3</pdfaid:part>"), "{}", out.err);
    let out = folder.run(md, &["--pdf-standard", "none"]);
    assert!(out.ok && !out.has("pdfaid"), "{}", out.err);
}

#[test]
fn the_date_can_be_chosen() {
    let folder = Folder::new();
    let run = |epoch: &str| {
        let mut command = folder.command("# T\n", &["--pdf-standard", "a-2b"]);
        command.env("SOURCE_DATE_EPOCH", epoch);
        folder.output(command)
    };
    // 29 February 2024, 23:59:59.
    let out = run("1709251199");
    assert!(out.has("D:20240229235959"), "{}", out.err);
    assert_eq!(out.pdf, run("1709251199").pdf);
    let out = run("tomorrow");
    assert!(
        !out.ok && out.err.contains("SOURCE_DATE_EPOCH"),
        "{}",
        out.err
    );
    let out = run("99999999999999");
    assert!(!out.ok && out.err.contains("too large"), "{}", out.err);
}

#[test]
fn wrong_names_and_combinations_are_explained() {
    let folder = Folder::new();
    for (names, expected) in [
        ("a-9z", "unknown PDF standard \"a-9z\""),
        ("PDF/A", "Did you mean a-2b?"),
        (
            "a-2b,a-3b",
            "only one PDF/A standard, not PDF/A-2b and PDF/A-3b",
        ),
        ("none,a-2b", "`none` cannot be combined with a standard"),
        ("a-4,ua-1", "PDF/A-4 and PDF/UA-1 need different versions"),
        ("a-1a,ua-1", "PDF/A-1a and PDF/UA-1 need different versions"),
    ] {
        let out = folder.run("# T\n", &["--pdf-standard", names]);
        assert!(
            !out.ok && out.err.contains(expected),
            "{names}: {}",
            out.err
        );
        assert!(out.err.contains("--pdf-standard"), "{}", out.err);
        assert!(out.pdf.is_empty());
        let out = folder.run(&format!("---\npdf-standard: [{names}]\n---\n# T\n"), &[]);
        assert!(
            !out.ok && out.err.contains(expected),
            "{names}: {}",
            out.err
        );
    }
}

#[test]
fn ordinary_documents_pass() {
    let folder = Folder::new();
    let md = r#"---
author: Camille Example
math: { numbering: "(1)" }
figures: { list: true, tables-list: true }
---

# Product

![Build](a.png) [![Docs](a.png)](https://example.com) [![](a.png)](https://example.com)

An *introduction*, **bold**, `code`, ~~old~~, a note[^1], again[^1], and <kbd>Ctrl</kbd>.

[^1]: The note, with a [link](https://example.com).

## List and `code`

- one
  1. two

     ```rust
     fn main() {}
     ```
- [x] done
- [ ] to do

Term
: Its meaning

> A quote
>
> - with a list

> [!WARNING]
> Take care.

<details><summary>More</summary>

Hidden text.

</details>

---

Table: Results

| Name | Value |
|------|------:|
| $x$  | [1](#math) |
| `b`  | ![](a.png) |

<table><tr><td rowspan="2">a</td><td>b</td></tr><tr><td>c</td></tr></table>

### Math

In the text $E = mc^2$, or apart:

$$\begin{pmatrix} a & b \\ c & d \end{pmatrix} \tag{A}$$

$$\sqrt{x}$$

## Images

![A square](a.png "The square")

![](a.png "Only a caption")

![](a.png)

Figure: The order

```mermaid
flowchart LR
  A[Order] -->|yes| B[Delivery]
```

<!-- landscape -->

## Wide

Text in landscape.

<!-- /landscape -->

End.
"#;
    passes(&folder, md, &[]);
    passes(&folder, md, &["--template", "report"]);
    passes(&folder, md, &["--toc"]);
}

#[test]
fn covers_and_bands_pass() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("cover.md"),
        "$logo$\n\n# $title$\n\n### Under the title\n\n$recipients$\n",
    )
    .unwrap();
    std::fs::write(folder.path("last.md"), "### $organization$\n\n![](a.png)\n").unwrap();
    let common = "logo: a.png\norganization: ACME\nheader: { left: $logo$, right: $title$ }\n\
                  footer: { center: $page$ / $pages$ }\nrecipients: [{ name: Alex }]\n\
                  revisions: [{ version: 1.0, description: First }]\npage: { background: a.png }\n";
    let body = "# The title\n\n## Part\n\nText.\n\n### Under\n\nEnd.\n";
    for own in [
        "template: report\ncover: cover.md\nlast-page: last.md\n",
        "template: report\nlast-page: true\nconfidential: No\n",
        "template: report\ncover: a.png\ntoc: false\n",
        "template: report\ncover: false\nsidebar: false\n",
    ] {
        passes(&folder, &format!("---\n{common}{own}---\n{body}"), &[]);
    }
}

#[test]
fn merged_files_pass() {
    let folder = Folder::new();
    std::fs::write(
        folder.path("two.md"),
        "# Two\n\n## Part\n\nText[^1].\n\n[^1]: Note\n",
    )
    .unwrap();
    for template in ["default", "report"] {
        passes(
            &folder,
            "# One\n\nText[^1], see [the other](two.md).\n\n[^1]: Note\n",
            &[
                "two.md",
                "--merge",
                "--output",
                "doc.pdf",
                "--template",
                template,
            ],
        );
    }
}

#[test]
fn problems_give_their_line() {
    let folder = Folder::new();
    let md = "# T\n\nText\n\n### Too low\n\n## Good\n\n#### Too low again\n\n![x](a.png)\n";
    let out = folder.run(md, &["--pdf-standard", "ua-1", "--dry-run"]);
    assert!(!out.ok, "a skipped level is refused");
    let lines = out.lines();
    let expected = "PDF/UA-1: this heading skips a level";
    for line in [5, 9] {
        let start = format!("doc.md:{line}: {expected}");
        assert!(lines.iter().any(|l| l.starts_with(&start)), "{}", out.err);
    }
    assert!(out.err.contains("`###` after `##`"), "{}", out.err);
    // Without the standard, nothing is said.
    assert!(folder.run(md, &["--pdf-standard", "a-2a"]).ok);
}

#[test]
fn a_document_without_title_is_refused_for_accessibility() {
    let folder = Folder::new();
    let out = folder.run("Text\n", &["--pdf-standard", "ua-1"]);
    assert!(
        !out.ok && out.err.contains("the document has no title"),
        "{}",
        out.err
    );
    assert!(out.err.contains("# My title"), "{}", out.err);
    let out = folder.run("---\ntitle: T\n---\nText\n", &["--pdf-standard", "ua-1"]);
    assert!(out.ok, "{}", out.err);
}

#[test]
fn a_heading_made_of_an_image_needs_a_text() {
    let folder = Folder::new();
    let args = ["--pdf-standard", "ua-1"];
    let out = folder.run("---\ntitle: T\n---\n# ![A](a.png)\n", &args);
    assert!(!out.ok, "{}", out.err);
    // The advice works.
    let advice = "# ![](logo.png) My product";
    assert!(out.err.contains(advice), "{}", out.err);
    let out = folder.run(&format!("{}\n", advice.replace("logo", "a")), &args);
    assert!(out.ok, "{}", out.err);
}

#[test]
fn transparency_is_refused_by_the_first_standard_only() {
    let folder = Folder::new();
    let md = "---\nwatermark: DRAFT\n---\n# T\n";
    let out = folder.run(md, &["--pdf-standard", "a-1b"]);
    assert!(
        !out.ok && out.err.contains("partly transparent"),
        "{}",
        out.err
    );
    assert!(out.err.contains("use a-2b"), "{}", out.err);
    assert!(folder.run(md, &["--pdf-standard", "a-2b"]).ok);
}

#[test]
fn a_problem_of_an_image_gives_its_line() {
    let folder = Folder::new();
    image::RgbaImage::new(4, 4)
        .save(folder.path("b.png"))
        .unwrap();
    let out = folder.run("# T\n\n![x](b.png)\n", &["--pdf-standard", "a-1b"]);
    let expected = "doc.md:3: PDF/A-1b: the image is partly transparent";
    assert!(!out.ok && out.err.contains(expected), "{}", out.err);
    // The shapes of a pie chart are transparent.
    let md = "# T\n\n```mermaid\n%%{init: {'themeVariables': {'pieOpacity': '0.5'}}}%%\npie\n  \"A\": 1\n  \"B\": 2\n```\n";
    let out = folder.run(md, &["--pdf-standard", "a-1b"]);
    assert!(!out.ok && out.err.contains(expected), "{}", out.err);
}

#[test]
fn an_empty_text_makes_an_image_decorative() {
    let folder = Folder::new();
    let source = |md: &str| {
        std::fs::write(folder.path("doc.md"), md).unwrap();
        let input = folder.path("doc.md");
        let args = <benzaiten::Args as clap::Parser>::parse_from([Path::new("benzaiten"), &input]);
        benzaiten::prepare(&args).unwrap().source
    };
    let artifact = "pdf.artifact(image(\"a.png\"))";
    assert!(source("![](a.png)\n").contains(artifact));
    assert!(source("a ![](a.png)\n").contains(&format!("#box({artifact});")));
    // A caption tells that the image is not a decoration.
    assert!(source("![](a.png \"Plan\")\n").contains("image(\"a.png\", alt: \"Plan\")"));
    let md = "```mermaid\nflowchart LR\n  A[Order] -->|yes| B[Delivery]\n```\n";
    let alt = "\"Mermaid diagram: flowchart. Labels: ";
    let source = source(md);
    let (_, alt) = source.split_once(alt).unwrap();
    let (alt, _) = alt.split_once('"').unwrap();
    for label in ["Order", "yes", "Delivery"] {
        assert!(alt.contains(label), "{alt}");
    }
}

/// PDF file with one page for each content. `resources` can name the object 3, a
/// stream made of `stream`: its dictionary and its content.
fn small_pdf(pages: &[&str], page: &str, resources: &str, stream: (&str, &[u8])) -> Vec<u8> {
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R ", 4 + 2 * i))
        .collect();
    let content = |dict: &str, data: &[u8]| {
        let start = format!("<<{dict}/Length {}>>stream\n", data.len());
        [start.as_bytes(), data, b"\nendstream"].concat()
    };
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", pages.len()).into_bytes(),
        content(stream.0, stream.1),
    ];
    for (i, text) in pages.iter().enumerate() {
        let dict = format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]{page}/Contents {} 0 R\
             /Resources<<{resources}>>>>",
            5 + 2 * i
        );
        objects.push(dict.into_bytes());
        objects.push(content("", text.as_bytes()));
    }
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for (i, object) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", pdf.len());
        pdf.extend(format!("{} 0 obj\n", i + 1).bytes());
        pdf.extend(object);
        pdf.extend(b"\nendobj\n");
    }
    let start = pdf.len();
    let size = objects.len() + 1;
    pdf.extend(table.bytes());
    pdf.extend(
        format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n").bytes(),
    );
    pdf
}

/// Drawing, text in a font that the file does not hold, and gradient.
const DRAWING: &str = "1 0 0 rg 10 10 50 50 re f BT /F 20 Tf 20 70 Td (Hello) Tj ET /S sh";
const RESOURCES: &str = "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>\
     /Shading<</S<</ShadingType 2/ColorSpace/DeviceRGB/Coords[100 0 200 0]\
     /Function<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>>>>>";

#[test]
fn a_pdf_file_can_be_shown() {
    let folder = Folder::new();
    let pdf = small_pdf(&[DRAWING], "/Rotate 90", RESOURCES, ("", b""));
    std::fs::write(folder.path("a.pdf"), pdf).unwrap();
    let md = "---\ntemplate: report\ncover: a.pdf\nlast-page: a.pdf\n\
              page: { background: a.pdf }\n---\n# T\n\n![A drawing](a.pdf)\n";
    for standard in ["a-2b", "a-3b", "a-4", "a-2a,ua-1"] {
        let out = folder.run(md, &["--pdf-standard", standard]);
        assert!(out.ok, "{standard}: {}", out.err);
        assert_eq!(out.err, "", "{standard}");
    }
    // `--dry-run` tells the same.
    let out = folder.run(md, &["--pdf-standard", "a-2b", "--dry-run"]);
    assert!(out.ok, "{}", out.err);
    // Without a standard, the file is put as it is.
    assert!(folder.run(md, &[]).has("/BaseFont/Helvetica"));
}

#[test]
fn the_code_of_a_template_can_show_a_page_of_a_pdf_file() {
    let folder = Folder::new();
    let resources = "/XObject<</X 3 0 R>>";
    // Only the first page draws an image that cannot be read.
    let image = "/Type/XObject/Subtype/Image/Width 9/Height 9/ColorSpace/DeviceRGB\
                 /BitsPerComponent 8/Filter/DCTDecode";
    let pages = ["/X Do", "0 0 1 rg 0 0 50 50 re f"];
    let pdf = small_pdf(&pages, "", resources, (image, b"nothing"));
    std::fs::write(folder.path("a.pdf"), pdf).unwrap();
    let run = |page: usize| {
        let code = format!("#let page(meta) = image(\"a.pdf\", page: {page}, width: 5cm)\n");
        std::fs::write(folder.path("cover.typ"), code).unwrap();
        let md = "---\ntemplate: report\ncover: cover.typ\n---\n# T\n";
        folder.run(md, &["--pdf-standard", "a-2b"])
    };
    let out = run(2);
    assert!(out.ok, "{}", out.err);
    let out = run(1);
    assert!(!out.ok);
    let expected = "a.pdf cannot follow a PDF standard: an image of this page cannot be read";
    assert!(out.err.contains(expected), "{}", out.err);
}

#[test]
fn a_transparent_pdf_file_is_refused_by_the_oldest_standard() {
    let folder = Folder::new();
    let states = "/ExtGState<</A<</ca .5>>>>";
    let run = |content: &str, standard: &str| {
        let pdf = small_pdf(&[content], "", states, ("", b""));
        std::fs::write(folder.path("a.pdf"), pdf).unwrap();
        folder.run("# T\n\n![x](a.pdf)\n", &["--pdf-standard", standard])
    };
    let out = run("0 0 50 50 re f", "a-1b");
    assert!(out.ok, "{}", out.err);
    let out = run("/A gs 0 0 50 50 re f", "a-2b");
    assert!(out.ok, "{}", out.err);
    let out = run("/A gs 0 0 50 50 re f", "a-1b");
    assert!(!out.ok);
    assert!(out.err.contains("transparent"), "{}", out.err);
    assert!(out.err.contains("use a-2b"), "{}", out.err);
}

#[test]
fn a_pdf_file_that_cannot_be_drawn_again_is_refused() {
    let folder = Folder::new();
    let tile = "/Type/Pattern/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 9 9]\
                /XStep 20/YStep 20/Resources<<>>";
    let form = "/Type/XObject/Subtype/Form/BBox[0 0 200 100]/Resources<</XObject<</X 3 0 R>>>>";
    let huge = "/Type/XObject/Subtype/Image/Width 200000/Height 200000\
                /ColorSpace/DeviceRGB/BitsPerComponent 8";
    let shade = "/Pattern<</P<</PatternType 2/Shading<</ShadingType 2/ColorSpace/DeviceRGB\
                 /Coords[0 0 9 0]/Function<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>\
                 >>>>>>";
    let font = "/Font<</J<</Type/Font/Subtype/Type0/BaseFont/Any/Encoding/90ms-RKSJ-H\
                /DescendantFonts[<</Type/Font/Subtype/CIDFontType2/BaseFont/Any/CIDSystemInfo\
                <</Registry(Adobe)/Ordering(Japan1)/Supplement 2>>/FontDescriptor\
                <</Type/FontDescriptor/FontName/Any/Flags 4>>>>]>>>>";
    let blank = vec![b' '; 100];
    let again = format!("0 0 m{} S{}", " 9 9 l".repeat(20_000), " /X Do".repeat(10)).into_bytes();
    for (content, resources, stream, problem) in [
        (
            "/Pattern cs /P scn 0 0 99 99 re f",
            "/Pattern<</P 3 0 R>>",
            tile,
            "repeated pattern",
        ),
        // It draws itself ten times, and so on.
        ("/X Do", "/XObject<</X 3 0 R>>", form, "too large"),
        ("/X Do", "/XObject<</X 3 0 R>>", huge, "too large"),
        (
            "/Pattern cs /P scn 0 0 1000000 1000000 re f",
            shade,
            "",
            "too large",
        ),
        (
            "BT /J 20 Tf 9 9 Td (ab) Tj ET",
            font,
            "",
            "table of characters",
        ),
    ] {
        let data = if stream == form { &again } else { &blank };
        let pdf = small_pdf(&[content], "", resources, (stream, data));
        std::fs::write(folder.path("a.pdf"), pdf).unwrap();
        let md = "# T\n\n![x](a.pdf)\n";
        assert!(folder.run(md, &[]).ok, "{content}");
        let out = folder.run(md, &["--pdf-standard", "a-2b"]);
        assert!(!out.ok && out.pdf.is_empty(), "{content}");
        let start = "doc.md:3: a.pdf cannot follow a PDF standard: ";
        assert!(out.err.contains(start), "{content}: {}", out.err);
        assert!(out.err.contains(problem), "{content}: {}", out.err);
        assert!(!out.err.contains("panicked"), "{}", out.err);
    }
}
