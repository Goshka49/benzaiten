//! Charts, SmartArt and rare texts of the office documents: they reach the
//! template, or a note tells that they do not.

use std::io::Write;
use std::path::Path;
use std::process::Command;

use benzaiten::{prepare, Args};
use clap::Parser;

const W: &str = "xmlns:w=\"w\" xmlns:r=\"r\" xmlns:v=\"v\" xmlns:wp=\"wp\" xmlns:a=\"a\" \
     xmlns:wps=\"wps\" xmlns:wpg=\"wpg\" xmlns:wpc=\"wpc\" xmlns:mc=\"mc\" xmlns:m=\"m\" \
     xmlns:c=\"c\" xmlns:cx=\"cx\" xmlns:dgm=\"dgm\" xmlns:dsp=\"dsp\"";
const O: &str = "xmlns:office=\"o\" xmlns:style=\"s\" xmlns:text=\"t\" xmlns:fo=\"f\" \
     xmlns:table=\"b\" xmlns:draw=\"d\" xmlns:svg=\"v\" xmlns:xlink=\"x\" xmlns:chart=\"c\"";
const COVER: &str = "<w:p><w:pPr><w:pStyle w:val=\"T\"/></w:pPr><w:r><w:t>Sample</w:t></w:r></w:p>";
const REST: &str = "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\
     <w:p><w:pPr><w:pStyle w:val=\"H\"/></w:pPr><w:r><w:t>Part</w:t></w:r></w:p>";

type Parts<'a> = &'a [(&'a str, String)];

fn archive(path: &Path, parts: Parts) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, text) in parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

/// Template made from a model: its folder, and the notes of the command.
struct Import {
    dir: tempfile::TempDir,
    notes: String,
}

impl Import {
    fn new(dir: tempfile::TempDir, model: &str) -> Self {
        let output = Command::new(env!("CARGO_BIN_EXE_benzaiten"))
            .args(["--new-template", "./brand", "--from", model])
            .current_dir(&dir)
            .output()
            .unwrap();
        let notes = String::from_utf8(output.stderr).unwrap();
        assert!(output.status.success(), "{notes}");
        Import { dir, notes }
    }

    /// Word document whose cover holds `cover`. The parts are linked to it, with
    /// their path as the identifier.
    fn word(cover: &str, parts: Parts) -> Self {
        Self::word_body(&format!("{COVER}{cover}{REST}"), parts)
    }

    fn word_body(body: &str, parts: Parts) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let links: String = (parts.iter())
            .map(|(path, _)| {
                let kind = path.trim_end_matches(".xml");
                format!("<Relationship Id=\"{path}\" Type=\"x/{kind}\" Target=\"/{path}\"/>")
            })
            .collect();
        let style = |id: &str, name: &str| {
            format!(
                "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/></w:style>"
            )
        };
        let mut all = vec![
            (
                "word/document.xml",
                format!("<w:document {W}><w:body>{body}</w:body></w:document>"),
            ),
            (
                "word/_rels/document.xml.rels",
                format!("<Relationships>{links}</Relationships>"),
            ),
            (
                "styles.xml",
                format!(
                    "<w:styles {W}>{}{}</w:styles>",
                    style("T", "Title"),
                    style("H", "heading 1")
                ),
            ),
        ];
        all[1].1 = all[1].1.replace(
            "</Rel",
            "<Relationship Id=\"s\" Type=\"x/styles\" Target=\"/styles.xml\"/></Rel",
        );
        all.extend(parts.iter().cloned());
        archive(&dir.path().join("model.docx"), &all);
        Self::new(dir, "model.docx")
    }

    /// LibreOffice document whose cover holds `cover`.
    fn libre(cover: &str, styles: &str, parts: Parts) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let style = |name: &str, more: &str| {
            format!(
                "<style:style style:name=\"{name}\" style:family=\"paragraph\">{more}</style:style>"
            )
        };
        let auto = style(
            "B",
            "<style:paragraph-properties fo:break-before=\"page\"/>",
        );
        let mut all = vec![
            (
                "content.xml",
                format!(
                    "<office:document-content {O}><office:automatic-styles>{auto}{styles}\
                     </office:automatic-styles><office:body><office:text>\
                     <text:p text:style-name=\"Title\">Sample</text:p>{cover}\
                     <text:p text:style-name=\"B\"/>\
                     <text:h text:style-name=\"Heading_20_1\" text:outline-level=\"1\">Part</text:h>\
                     </office:text></office:body></office:document-content>"
                ),
            ),
            (
                "styles.xml",
                format!(
                    "<office:document-styles {O}><office:styles>{}{}</office:styles>\
                     </office:document-styles>",
                    style("Title", ""),
                    style("Heading_20_1", "")
                ),
            ),
        ];
        all.extend(parts.iter().cloned());
        archive(&dir.path().join("model.odt"), &all);
        Self::new(dir, "model.odt")
    }

    /// Text of the cover of a small document.
    fn cover(&self) -> String {
        fn walk(frame: &typst::layout::Frame, out: &mut String) {
            for (_, item) in frame.items() {
                match item {
                    typst::layout::FrameItem::Group(group) => walk(&group.frame, out),
                    typst::layout::FrameItem::Text(text) => {
                        out.push_str(&text.text);
                        out.push(' ');
                    }
                    _ => {}
                }
            }
        }
        let input = self.dir.path().join("doc.md");
        std::fs::write(&input, "---\ntemplate: ./brand\n---\n# Plan\n\n## A\n").unwrap();
        let doc = prepare(&Args::parse_from(["benzaiten".as_ref(), input.as_os_str()])).unwrap();
        let pdf = benzaiten::compile::compile_doc(&doc.source, &doc.access, &doc.template).unwrap();
        let mut text = String::new();
        walk(&pdf.pages()[0].frame, &mut text);
        // The space of a list item is a wide one.
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Drawing of a chart, from 1.
    fn chart(&self, number: usize) -> String {
        let path = format!("brand/images/chart-{number}.svg");
        std::fs::read_to_string(self.dir.path().join(path)).unwrap()
    }

    fn charts(&self) -> usize {
        let Ok(files) = std::fs::read_dir(self.dir.path().join("brand/images")) else {
            return 0;
        };
        let names = files.map(|f| f.unwrap().file_name());
        names
            .filter(|n| n.to_string_lossy().starts_with("chart-"))
            .count()
    }
}

fn run(text: &str) -> String {
    format!("<w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
}

fn par(runs: &str) -> String {
    format!("<w:p>{runs}</w:p>")
}

/// Picture in the text, with this graphic.
fn inline(graphic: &str) -> String {
    par(&format!(
        "<w:r><w:drawing><wp:inline><wp:extent cx=\"4000000\" cy=\"2000000\"/><a:graphic>\
         <a:graphicData>{graphic}</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
    ))
}

fn values(tag: &str, kind: &str, values: &[&str]) -> String {
    let points: String = (values.iter().enumerate())
        .map(|(i, v)| format!("<c:pt idx=\"{i}\"><c:v>{v}</c:v></c:pt>"))
        .collect();
    format!("<c:{tag}><c:{kind}Ref><c:{kind}Cache>{points}</c:{kind}Cache></c:{kind}Ref></c:{tag}>")
}

fn series(name: &str, color: &str, numbers: &[&str]) -> String {
    format!(
        "<c:ser><c:tx><c:strRef><c:strCache><c:pt idx=\"0\"><c:v>{name}</c:v></c:pt></c:strCache>\
         </c:strRef></c:tx><c:spPr><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val=\"{color}\"/></a:solidFill></a:ln></c:spPr>\
         {}{}</c:ser>",
        values("cat", "str", &["North", "South"]),
        values("val", "num", numbers)
    )
}

/// Chart with two series and a title.
fn chart(plot: &str, more: &str) -> String {
    let series = series("Paper", "11AA33", &["10", "20"]) + &series("Web", "3344CC", &["15", "5"]);
    format!(
        "<c:chartSpace {W}><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Sales</a:t></a:r></a:p>\
         </c:rich></c:tx></c:title><c:plotArea><c:{plot}>{more}{series}<c:axId val=\"1\"/><c:axId val=\"2\"/></c:{plot}>\
         <c:catAx><c:axId val=\"1\"/></c:catAx><c:valAx><c:axId val=\"2\"/></c:valAx></c:plotArea><c:legend><c:legendPos val=\"r\"/></c:legend></c:chart>\
         </c:chartSpace>"
    )
}

fn count(text: &str, what: &str) -> usize {
    text.matches(what).count()
}

#[test]
fn common_charts_of_word_are_drawn() {
    let kinds = [
        ("barChart", "<c:barDir val=\"col\"/>"),
        (
            "barChart",
            "<c:barDir val=\"bar\"/><c:grouping val=\"stacked\"/>",
        ),
        ("lineChart", ""),
        ("areaChart", "<c:grouping val=\"percentStacked\"/>"),
        ("pieChart", "<c:varyColors val=\"1\"/>"),
        ("doughnutChart", "<c:holeSize val=\"50\"/>"),
        ("scatterChart", ""),
    ];
    let names: Vec<String> = (0..kinds.len()).map(|i| format!("c{i}.xml")).collect();
    let cover: String = (names.iter())
        .map(|n| inline(&format!("<c:chart r:id=\"{n}\"/>")))
        .collect();
    let parts: Vec<(&str, String)> = (names.iter().zip(kinds))
        .map(|(name, (plot, more))| (name.as_str(), chart(plot, more)))
        .collect();
    let import = Import::word(&cover, &parts);
    assert_eq!(import.charts(), kinds.len(), "{}", import.notes);
    for (i, (plot, _)) in kinds.iter().enumerate() {
        let svg = import.chart(i + 1);
        assert!(svg.contains(">Sales<"), "{plot}: {svg}");
        if !plot.contains("pie") && !plot.contains("doughnut") {
            assert!(svg.contains(">Web<"), "{plot}: {svg}");
            assert!(svg.to_uppercase().contains("#3344CC"), "{plot}: {svg}");
        }
        if *plot != "scatterChart" {
            assert!(svg.contains(">North<"), "{plot}: {svg}");
        }
    }
    assert!(!import.notes.contains("chart"), "{}", import.notes);
    import.cover();
}

#[test]
fn charts_that_cannot_be_drawn_are_told() {
    let surface = chart("surfaceChart", "");
    let waterfall = format!(
        "<cx:chartSpace {W}><cx:chart><cx:plotArea><cx:plotAreaRegion>\
         <cx:series layoutId=\"waterfall\"/></cx:plotAreaRegion></cx:plotArea></cx:chart></cx:chartSpace>"
    );
    let flat = chart("bar3DChart", "<c:barDir val=\"col\"/>");
    let cover = inline("<c:chart r:id=\"s.xml\"/>")
        + &inline("<cx:chart r:id=\"w.xml\"/>")
        + &inline("<c:chart r:id=\"f.xml\"/>")
        + &inline("<c:chart r:id=\"missing\"/>");
    let import = Import::word(
        &cover,
        &[("s.xml", surface), ("w.xml", waterfall), ("f.xml", flat)],
    );
    assert_eq!(import.charts(), 1);
    for kind in ["surface", "waterfall", "3D"] {
        assert!(import.notes.contains(kind), "{kind}: {}", import.notes);
    }
    assert!(count(&import.notes, "chart") >= 4, "{}", import.notes);
}

#[test]
fn only_what_the_template_uses_is_kept_and_told() {
    // The text after the cover is a sample, which is dropped.
    let body = format!(
        "{COVER}{REST}{}{}",
        inline("<c:chart r:id=\"a.xml\"/>"),
        inline("<c:chart r:id=\"s.xml\"/>")
    );
    let parts = [
        ("a.xml", chart("lineChart", "")),
        ("s.xml", chart("surfaceChart", "")),
    ];
    // The last page has no heading.
    let import = Import::word_body(&format!("{body}{REST}"), &parts);
    assert_eq!(import.charts(), 0);
    assert!(!import.notes.contains("chart"), "{}", import.notes);
}

#[test]
fn charts_of_libreoffice_are_drawn() {
    let cell = |text: &str| {
        format!("<table:table-cell office:value-type=\"string\"><text:p>{text}</text:p></table:table-cell>")
    };
    let number = |value: u8| {
        format!("<table:table-cell office:value-type=\"float\" office:value=\"{value}\"><text:p>{value}</text:p></table:table-cell>")
    };
    let row = |cells: String| format!("<table:table-row>{cells}</table:table-row>");
    let object = |class: &str| {
        format!(
            "<office:document-content {O}><office:automatic-styles>\
             <style:style style:name=\"r\" style:family=\"chart\"><style:graphic-properties \
             draw:fill=\"solid\" draw:fill-color=\"#cc5500\"/></style:style></office:automatic-styles>\
             <office:body><office:chart><chart:chart chart:class=\"chart:{class}\" \
             svg:width=\"8cm\" svg:height=\"5cm\"><chart:title><text:p>Visits</text:p></chart:title>\
             <chart:plot-area><chart:axis chart:dimension=\"x\"><chart:categories \
             table:cell-range-address=\"local-table.$A$2:.$A$3\"/></chart:axis>\
             <chart:axis chart:dimension=\"y\"/><chart:series chart:style-name=\"r\" \
             chart:values-cell-range-address=\"local-table.$B$2:.$B$3\" \
             chart:label-cell-address=\"local-table.$B$1\"/></chart:plot-area>\
             <table:table table:name=\"local-table\">{}{}{}</table:table>\
             </chart:chart></office:chart></office:body></office:document-content>",
            row(cell("") + &cell("Site")),
            row(cell("May") + &number(12)),
            row(cell("June") + &number(30)),
        )
    };
    let frame = |inside: &str| {
        format!(
            "<text:p><draw:frame text:anchor-type=\"as-char\" svg:width=\"8cm\" svg:height=\"5cm\">\
             {inside}</draw:frame></text:p>"
        )
    };
    let cover = frame("<draw:object xlink:href=\"./Object 1\"/>")
        + &frame("<draw:object xlink:href=\"./Object 2\"/>")
        // A picture stands for the kinds that are not drawn.
        + &frame("<draw:object xlink:href=\"./Object 3\"/><draw:image xlink:href=\"./ObjectReplacements/Object 3\"/>");
    let picture = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>";
    let import = Import::libre(
        &cover,
        "",
        &[
            ("Object 1/content.xml", object("bar")),
            ("Object 2/content.xml", object("surface")),
            ("Object 3/content.xml", object("surface")),
            ("ObjectReplacements/Object 3", picture.to_string()),
        ],
    );
    let svg = import.chart(1);
    for text in [">Visits<", ">May<", ">June<", "#cc5500"] {
        assert!(svg.contains(text), "{text}: {svg}");
    }
    assert_eq!(count(&import.notes, "surface"), 1, "{}", import.notes);
    let cover = std::fs::read_to_string(import.dir.path().join("brand/cover.typ")).unwrap();
    assert_eq!(count(&cover, "images/"), 2, "{cover}");
}

/// Data of a SmartArt diagram, which names its drawing.
fn diagram(drawing: &str) -> String {
    let point = |id: u8, text: &str| {
        format!(
            "<dgm:pt modelId=\"{id}\"><dgm:t><a:p><a:r><a:t>{text}</a:t></a:r></a:p></dgm:t></dgm:pt>"
        )
    };
    let link = |from: u8, to: u8, order: u8| {
        format!("<dgm:cxn modelId=\"c{to}\" srcId=\"{from}\" destId=\"{to}\" srcOrd=\"{order}\"/>")
    };
    format!(
        "<dgm:dataModel {W}><dgm:ptLst><dgm:pt modelId=\"0\" type=\"doc\"/>{}{}{}</dgm:ptLst>\
         <dgm:cxnLst>{}{}{}</dgm:cxnLst><dgm:extLst><a:ext><dsp:dataModelExt relId=\"{drawing}\"/>\
         </a:ext></dgm:extLst></dgm:dataModel>",
        point(1, "Second"),
        point(2, "First"),
        point(3, "Detail"),
        link(0, 1, 1),
        link(0, 2, 0),
        link(2, 3, 0),
    )
}

#[test]
fn diagrams_use_their_drawing_or_their_texts() {
    let drawing = format!(
        "<dsp:drawing {W}><dsp:spTree><dsp:sp><dsp:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/>\
         <a:ext cx=\"1500000\" cy=\"800000\"/></a:xfrm><a:prstGeom prst=\"chevron\"/>\
         <a:solidFill><a:srgbClr val=\"12AB34\"/></a:solidFill></dsp:spPr>\
         <dsp:txBody><a:bodyPr/><a:p><a:r><a:t>Drawn step</a:t></a:r></a:p></dsp:txBody>\
         </dsp:sp></dsp:spTree></dsp:drawing>"
    );
    let cover = inline("<dgm:relIds r:dm=\"data1.xml\"/>");
    let import = Import::word(
        &cover,
        &[("data1.xml", diagram("draw1.xml")), ("draw1.xml", drawing)],
    );
    let text = import.cover();
    assert!(
        text.contains("Drawn step") && !text.contains("Detail"),
        "{text}"
    );
    let source = std::fs::read_to_string(import.dir.path().join("brand/cover.typ")).unwrap();
    assert!(source.to_lowercase().contains("12ab34"), "{source}");
    assert!(!import.notes.contains("SmartArt"), "{}", import.notes);

    // The texts are in the order of the links.
    let import = Import::word(&cover, &[("data1.xml", diagram("draw1.xml"))]);
    let text = import.cover();
    let places = ["First", "Detail", "Second"].map(|t| text.find(t).unwrap());
    assert!(places.is_sorted(), "{text}");
    assert!(import.notes.contains("SmartArt"), "{}", import.notes);

    let import = Import::word(&cover, &[]);
    assert!(import.notes.contains("SmartArt"), "{}", import.notes);
}

#[test]
fn rare_texts_of_word_are_kept() {
    let field = |code: &str, result: &str| {
        let mark = |kind: &str| format!("<w:r><w:fldChar w:fldCharType=\"{kind}\"/></w:r>");
        format!(
            "{}<w:r><w:instrText>{code}</w:instrText></w:r>{}{result}{}",
            mark("begin"),
            mark("separate"),
            mark("end")
        )
    };
    let boxed = |text: &str| {
        format!(
            "<wps:wsp><wps:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1500000\" cy=\"300000\"/>\
             </a:xfrm><a:prstGeom prst=\"rect\"/></wps:spPr><wps:txbx><w:txbxContent>{}\
             </w:txbxContent></wps:txbx></wps:wsp>",
            par(&run(text))
        )
    };
    let old_box = |tag: &str, text: &str| {
        format!(
            "<v:{tag} style=\"width:120pt;height:24pt\"><v:textbox><w:txbxContent>{}\
             </w:txbxContent></v:textbox></v:{tag}>",
            par(&run(text))
        )
    };
    let pict = |inside: &str| par(&format!("<w:r><w:pict>{inside}</w:pict></w:r>"));
    let cell = |inside: &str| format!("<w:tc>{inside}</w:tc>");
    let control = |inside: &str| format!("<w:sdt><w:sdtContent>{inside}</w:sdtContent></w:sdt>");
    let math = |text: &str| format!("<m:r><m:t>{text}</m:t></m:r>");

    let holders = [
        "w:hyperlink",
        "w:ins",
        "w:moveTo",
        "w:smartTag",
        "w:customXml",
        "w:bdo",
        "w:dir",
    ];
    let mut kept: Vec<String> = Vec::new();
    let mut texts = String::new();
    for (i, tag) in holders.iter().enumerate() {
        texts += &format!("<{tag}>{}</{tag}>", run(&format!("in{i} ")));
        kept.push(format!("in{i}"));
    }
    let mut cover = par(&texts);
    let mut add = |xml: String, words: &[&str]| {
        cover += &xml;
        kept.extend(words.iter().map(|w| w.to_string()));
    };
    add(
        par(&(format!(
            "<w:fldSimple w:instr=\"REF a\">{}</w:fldSimple>",
            run("simple")
        ) + &field("REF b", &run("complex"))
            + &field(
                &format!(
                    "IF </w:instrText></w:r>{}<w:r><w:instrText> = 1",
                    field("PAGE", &run("GONE1"))
                ),
                &run("condition"),
            ))),
        &["simple", "complex", "condition"],
    );
    add(
        par("<w:r><w:t>non</w:t><w:noBreakHyphen/><w:t>break</w:t><w:cr/><w:t>line</w:t>\
             <w:sym w:font=\"Symbol\" w:char=\"F061\"/></w:r>\
             <w:r><w:ruby><w:rt><w:r><w:t>above</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>base</w:t></w:r></w:rubyBase></w:ruby></w:r>"),
        &["non-break", "line", "\u{3b1}", "above", "base"],
    );
    add(
        par(&format!(
            "{}<w:r><w:ptab w:relativeTo=\"margin\" w:alignment=\"right\"/></w:r>{}",
            run("leftward"),
            run("rightward")
        )),
        &["leftward", "rightward"],
    );
    add(
        par(&format!(
            "<m:oMath>{}<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f></m:oMath>",
            math("sum="),
            math("top"),
            math("low")
        )),
        &["sum=top/low"],
    );
    add(inline(&boxed("newbox")), &["newbox"]);
    add(
        inline(&format!("<wpg:wgp>{}</wpg:wgp>", boxed("grouped"))),
        &["grouped"],
    );
    add(
        inline(&format!("<wpc:wpc>{}</wpc:wpc>", boxed("canvas"))),
        &["canvas"],
    );
    add(pict(&old_box("shape", "oldbox")), &["oldbox"]);
    add(pict(&old_box("roundrect", "roundbox")), &["roundbox"]);
    add(
        pict("<v:shape type=\"#_x0000_t136\" style=\"width:150pt;height:24pt\"><v:textpath string=\"wordart\"/></v:shape>"),
        &["wordart"],
    );
    add(
        format!(
            "<mc:AlternateContent><mc:Choice Requires=\"zz\"/><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>",
            par(&run("fallback"))
        ),
        &["fallback"],
    );
    let row = |cells: String| format!("<w:tr>{cells}</w:tr>");
    add(
        format!(
            "<w:tbl><w:tblGrid><w:gridCol w:w=\"3000\"/><w:gridCol w:w=\"3000\"/></w:tblGrid>{}{}</w:tbl>",
            row(cell(&par(&run("cell"))) + &control(&cell(&par(&run("heldcell"))))),
            control(&row(
                cell(&control(&par(&run("heldrow"))))
                    + &cell(&format!("<w:tbl>{}</w:tbl>", row(cell(&par(&run("innertable"))))))
            )),
        ),
        &["cell", "heldcell", "heldrow", "innertable"],
    );
    add(
        par("<w:r><w:t>noted</w:t><w:footnoteReference w:id=\"2\"/></w:r>"),
        &["noted", "explained"],
    );
    // What Word does not show.
    let hidden = par(&format!(
        "<w:del><w:r><w:delText>GONE2</w:delText></w:r></w:del><w:moveFrom>{}</w:moveFrom>\
         <w:r><w:rPr><w:vanish/></w:rPr><w:t>GONE3</w:t></w:r>",
        run("GONE4")
    ));
    let notes = format!(
        "<w:footnotes {W}><w:footnote w:id=\"2\">{}</w:footnote></w:footnotes>",
        par(&run("explained"))
    );
    let import = Import::word(&(cover + &hidden), &[("footnotes.xml", notes)]);
    let text = import.cover();
    // A text can be cut in pieces, where the hyphens are for example.
    let whole = text.replace(' ', "");
    for word in &kept {
        assert!(whole.contains(word.as_str()), "{word}: {text}");
    }
    assert!(!text.contains("GONE"), "{text}");
    assert!(import.notes.contains("formula"), "{}", import.notes);
}

#[test]
fn rare_texts_of_libreoffice_are_kept() {
    let par = |text: &str| format!("<text:p>{text}</text:p>");
    let frame = |inside: &str| {
        format!(
            "<text:p><draw:frame text:anchor-type=\"as-char\" svg:width=\"5cm\" svg:height=\"1cm\">\
             {inside}</draw:frame></text:p>"
        )
    };
    let cell = |inside: &str| format!("<table:table-cell>{inside}</table:table-cell>");
    let math = "<math xmlns=\"http://www.w3.org/1998/Math/MathML\"><semantics><mrow><mi>rate</mi>\
        <mo>=</mo><mfrac><mi>a</mi><mi>b</mi></mfrac></mrow><annotation>GONE1</annotation></semantics></math>";
    let cover = [
        "<text:tracked-changes><text:changed-region><text:deletion><text:p>GONE2</text:p></text:deletion>\
         </text:changed-region></text:tracked-changes>".to_string(),
        par("one<text:s text:c=\"2\"/>two<text:tab/><text:span>three<text:span>four</text:span></text:span>\
             <text:a xlink:href=\"http://x\">five</text:a><text:span text:style-name=\"Hid\">GONE3</text:span>\
             <text:ruby><text:ruby-base>base</text:ruby-base><text:ruby-text>above</text:ruby-text></text:ruby>"),
        par("<text:conditional-text>condition</text:conditional-text>\
             <text:database-display>database</text:database-display><text:sender-title>sender</text:sender-title>\
             <text:hidden-text text:is-hidden=\"true\">GONE4</text:hidden-text>\
             <text:user-field-input>input</text:user-field-input><text:script>GONE5</text:script>"),
        par("noted<text:note><text:note-citation>1</text:note-citation><text:note-body><text:p>explained</text:p>\
             </text:note-body></text:note><office:annotation><text:p>GONE6</text:p></office:annotation>"),
        frame(&format!("<draw:text-box>{}</draw:text-box>", par("framed"))),
        frame("<draw:object xlink:href=\"./Object 1\"/>"),
        "<text:p><draw:custom-shape text:anchor-type=\"as-char\" svg:width=\"5cm\" svg:height=\"1cm\">\
         <text:p>shaped</text:p></draw:custom-shape></text:p>".to_string(),
        "<text:p><draw:g text:anchor-type=\"as-char\"><draw:g><draw:ellipse svg:x=\"0cm\" svg:y=\"0cm\" \
         svg:width=\"5cm\" svg:height=\"1cm\"><text:p>grouped</text:p></draw:ellipse></draw:g></draw:g></text:p>".to_string(),
        format!("<text:section>{}</text:section><text:section text:display=\"none\">{}</text:section>", par("section"), par("GONE7")),
        format!("<table:table><table:table-column table:number-columns-repeated=\"2\"/><table:table-row>{}{}</table:table-row></table:table>",
            cell(&par("cell")),
            cell(&format!("<table:table><table:table-row>{}</table:table-row></table:table>", cell(&par("innertable"))))),
    ]
    .concat();
    let hidden = "<style:style style:name=\"Hid\" style:family=\"text\"><style:text-properties \
         text:display=\"none\"/></style:style>";
    let import = Import::libre(
        &cover,
        hidden,
        &[("Object 1/content.xml", math.to_string())],
    );
    let text = import.cover();
    let whole = text.replace(' ', "");
    for word in [
        "one",
        "two",
        "three",
        "four",
        "five",
        "base",
        "above",
        "condition",
        "database",
        "sender",
        "input",
        "noted",
        "explained",
        "framed",
        "rate=a/b",
        "shaped",
        "grouped",
        "section",
        "cell",
        "innertable",
    ] {
        assert!(whole.contains(word), "{word}: {text}");
    }
    assert!(!text.contains("GONE"), "{text}");
    assert!(import.notes.contains("formula"), "{}", import.notes);
    // Columns without a width share the one of the page.
    let source = std::fs::read_to_string(import.dir.path().join("brand/cover.typ")).unwrap();
    assert!(!source.contains("columns: (0pt"), "{source}");
}

#[test]
fn lists_of_the_cover_keep_their_marks() {
    let item = |level: u8, text: &str| {
        par(&format!(
            "<w:pPr><w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>{}",
            run(text)
        ))
    };
    let level = |at: u8, format: &str, text: &str| {
        format!(
            "<w:lvl w:ilvl=\"{at}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{format}\"/>\
             <w:lvlText w:val=\"{text}\"/></w:lvl>"
        )
    };
    let numbering = format!(
        "<w:numbering {W}><w:abstractNum w:abstractNumId=\"0\">{}{}</w:abstractNum>\
         <w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num></w:numbering>",
        level(0, "decimal", "%1."),
        level(1, "bullet", "*")
    );
    let cover = item(0, "first") + &item(1, "inner") + &item(0, "second");
    let text = Import::word(&cover, &[("numbering.xml", numbering)]).cover();
    assert!(text.contains("1. first * inner 2. second"), "{text}");

    let item = |text: &str| format!("<text:list-item><text:p>{text}</text:p></text:list-item>");
    let list = |items: String| format!("<text:list text:style-name=\"L\">{items}</text:list>");
    let styles =
        "<text:list-style style:name=\"L\"><text:list-level-style-number text:level=\"1\" \
         style:num-format=\"a\" style:num-suffix=\")\"/></text:list-style>";
    let cover = list(item("first") + &item("second")) + &list(item("again"));
    let text = Import::libre(&cover, styles, &[]).cover();
    assert!(text.contains("a) first b) second a) again"), "{text}");
}

/// Hidden fields and notes, as in Word.
#[test]
fn hidden_fields_of_libreoffice_stay_hidden() {
    let hidden = "<style:style style:name=\"Hid\" style:family=\"text\"><style:text-properties \
         text:display=\"none\"/></style:style>";
    let cover = "<text:p>shown<text:subject/><text:span text:style-name=\"Hid\"><text:author-name/>\
         <text:s text:c=\"3\"/><text:tab/><text:user-defined text:name=\"Client\">GONE1</text:user-defined>\
         <text:note><text:note-citation>7</text:note-citation><text:note-body><text:p>GONE2</text:p>\
         </text:note-body></text:note></text:span></text:p>";
    let import = Import::libre(cover, hidden, &[]);
    let source = std::fs::read_to_string(import.dir.path().join("brand/cover.typ")).unwrap();
    assert!(source.contains("subject"), "{source}");
    for gone in ["author", "client", "GONE", "#tab", "\u{2077}"] {
        assert!(!source.contains(gone), "{gone}: {source}");
    }
}

/// Two fonts whose names give the same file name.
#[test]
fn embedded_fonts_do_not_replace_each_other() {
    let key = "{00000000-0000-0000-0000-000000000000}";
    let long = "A font with a name of more than forty characters";
    let fonts: String = [("My Font", "a"), ("My-Font", "b"), (long, "c")]
        .iter()
        .map(|(name, id)| {
            format!(
                "<w:font w:name=\"{name}\"><w:embedRegular r:id=\"{id}\" w:fontKey=\"{key}\"/></w:font>"
            )
        })
        .collect();
    let links: String = ["a", "b", "c"]
        .map(|id| format!("<Relationship Id=\"{id}\" Type=\"x/font\" Target=\"/{id}.odttf\"/>"))
        .concat();
    let import = Import::word(
        "",
        &[
            ("fontTable.xml", format!("<w:fonts {W}>{fonts}</w:fonts>")),
            (
                "_rels/fontTable.xml.rels",
                format!("<Relationships>{links}</Relationships>"),
            ),
            ("a.odttf", "first".to_string()),
            ("b.odttf", "second".to_string()),
            ("c.odttf", "third".to_string()),
        ],
    );
    let files = std::fs::read_dir(import.dir.path().join("brand/fonts")).unwrap();
    let mut files: Vec<String> = files
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    files.sort();
    assert_eq!(files, ["first", "second", "third"]);
}
