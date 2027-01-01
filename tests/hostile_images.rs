//! Images that ask for much more than their size: they are left out with a
//! message, and the rest of the document is there. Large but ordinary ones are shown.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const NS: &str = "xmlns='http://www.w3.org/2000/svg' xmlns:x='http://www.w3.org/1999/xlink'";
const TOO_LARGE: &str = "image too large";
const UNREADABLE: &str = "unreadable image";

/// What the program says about a document. It has to end soon, within a few
/// gigabytes.
fn convert(dir: &Path, md: &str, options: &[&str]) -> (bool, String) {
    const TIME: Duration = Duration::from_secs(60);

    std::fs::write(dir.join("doc.md"), md).unwrap();
    let mut command = if cfg!(unix) {
        let mut shell = Command::new("sh");
        let run = "ulimit -v 4000000 2>/dev/null; exec \"$0\" \"$@\"";
        shell.args(["-c", run, env!("CARGO_BIN_EXE_benzaiten")]);
        shell
    } else {
        Command::new(env!("CARGO_BIN_EXE_benzaiten"))
    };
    let log = std::fs::File::create(dir.join("log.txt")).unwrap();
    let mut child = command
        .arg("doc.md")
        .args(options)
        .current_dir(dir)
        // The memory of the threads counts too.
        .env("RAYON_NUM_THREADS", "2")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > TIME {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the conversion does not end");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let text = std::fs::read_to_string(dir.join("log.txt")).unwrap();
    (status.success(), text)
}

/// The document is written, with this message for the image and its line.
fn left_out(name: &str, data: &[u8], problem: &str) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), data).unwrap();
    let (done, log) = convert(dir.path(), &format!("One\n\n![a]({name})\n\nTwo\n"), &[]);
    assert!(done, "{log}");
    assert!(
        log.contains(&format!("doc.md:3: {problem}: {name}")),
        "{log}"
    );
    assert!(dir.path().join("doc.pdf").is_file());
}

/// The document is written without any message.
fn shown(name: &str, data: &[u8]) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(name), data).unwrap();
    let start = Instant::now();
    let (done, log) = convert(dir.path(), &format!("One\n\n![a]({name})\n\nTwo\n"), &[]);
    println!("{name}: {:?}", start.elapsed());
    assert!(done && !log.contains("image"), "{log}");
}

fn svg(content: &str) -> String {
    format!("<svg {NS} width='100' height='100'>{content}</svg>")
}

/// `count` definitions, each one made from the previous one.
fn chain(count: usize, first: &str, next: impl Fn(usize) -> String) -> String {
    let mut all = String::from(first);
    for i in 1..count {
        all.push_str(&next(i));
    }
    all
}

const RECT: &str = "<rect width='9' height='9'/>";

/// Filter whose area is much larger than the drawing.
fn large_filter(name: &str) -> String {
    let steps = "<feGaussianBlur stdDeviation='900'/>".repeat(30);
    format!(
        "<filter id='{name}' filterUnits='userSpaceOnUse' x='-90000' y='-90000' \
         width='190000' height='190000'>{steps}</filter>"
    )
}

#[test]
fn a_text_does_not_hide_what_its_color_needs() {
    let text = |letters: &str| format!("<text y='50' fill='url(#p)'>{letters}</text>");
    let pattern = |side: u32, inside: &str| {
        format!(
            "<pattern id='p' patternUnits='userSpaceOnUse' width='{side}' height='{side}'>\
             {inside}</pattern>"
        )
    };
    // An image as large as the pattern, for a filter.
    let small = "<filter id='s'><feOffset/></filter>";
    let filtered = format!("<g filter='url(#s)'>{}</g>", text("abc"));
    let content = small.to_string() + &pattern(100_000, RECT) + &filtered;
    left_out("a.svg", svg(&content).as_bytes(), TOO_LARGE);
    // A filter inside the pattern.
    let inside = format!("<g filter='url(#f)'>{RECT}</g>");
    let content = large_filter("f") + &pattern(100, &inside) + &text("abc");
    left_out("b.svg", svg(&content).as_bytes(), TOO_LARGE);
    // The pattern is drawn again for each letter.
    let content = pattern(100, &RECT.repeat(3000)) + &text(&"abcdefghij".repeat(3000));
    left_out("c.svg", svg(&content).as_bytes(), TOO_LARGE);

    let content = small.to_string() + &pattern(10, RECT) + &filtered + &text("A short text");
    shown("d.svg", svg(&content).as_bytes());
}

#[test]
fn the_filter_of_a_linked_image_is_measured() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy("tests/fixtures/1x1.png", dir.path().join("a.png")).unwrap();
    let steps = "<feGaussianBlur stdDeviation='900'/>".repeat(30);
    let image = |side: u32, count: usize| {
        let filter = format!("<filter id='f'>{steps}</filter>");
        let image = format!("<image href='../a.png' width='{side}' height='{side}'/>");
        svg(&(filter + &format!("<g filter='url(#f)'>{image}</g>").repeat(count)))
    };
    std::fs::create_dir(dir.path().join("in")).unwrap();
    std::fs::write(dir.path().join("in/large.svg"), image(100_000, 40)).unwrap();
    std::fs::write(dir.path().join("in/small.svg"), image(20, 1)).unwrap();
    let (done, log) = convert(
        dir.path(),
        "![a](in/large.svg)\n\n![b](in/small.svg)\n",
        &[],
    );
    assert!(done, "{log}");
    assert_eq!(
        log,
        format!("warning: doc.md:1: {TOO_LARGE}: in/large.svg\n")
    );
}

/// The library stops the program when the place of a part does not fit in its numbers.
#[test]
fn a_filter_does_not_reach_too_far() {
    let filtered = |filter: &str| svg(&format!("{filter}<g filter='url(#f)'>{RECT}</g>"));
    for (i, step) in [
        "<feFlood width='1e10' height='1'/>",
        "<feOffset dx='1e10'/>",
        "<feDropShadow dx='1' dy='1e10' stdDeviation='1'/>",
    ]
    .iter()
    .enumerate()
    {
        let content = filtered(&format!("<filter id='f'>{step}</filter>"));
        left_out(&format!("{i}.svg"), content.as_bytes(), TOO_LARGE);
    }
    // Also a filter in the content of another one.
    let content = format!(
        "<filter id='f'><feOffset/></filter>\
         <filter id='g' filterUnits='userSpaceOnUse' x='1e10' width='9000' height='9'>\
         <feFlood/></filter>\
         <g filter='url(#f)'>{RECT}<g filter='url(#g)'>{RECT}</g></g>"
    );
    left_out("in.svg", svg(&content).as_bytes(), TOO_LARGE);
    // Ordinary, far from the origin, as in maps.
    let content = "<filter id='f'><feDropShadow dx='1' dy='1' stdDeviation='1'/></filter>\
         <g transform='translate(-500000 -4000000)'><g filter='url(#f)'>\
         <rect x='500009' y='4000009' width='9' height='9'/></g></g>";
    shown("map.svg", svg(content).as_bytes());
}

/// These steps need images of the same size: the library stops the program when the
/// one of the drawing has another size than the filter.
#[test]
fn the_sizes_in_a_filter_are_the_same() {
    let light = "<feDistantLight azimuth='45' elevation='45'/>";
    for (i, step) in [
        format!("<feDiffuseLighting>{light}</feDiffuseLighting>"),
        format!("<feSpecularLighting>{light}</feSpecularLighting>"),
        "<feComposite in2='SourceAlpha' operator='arithmetic' k2='1'/>".to_string(),
        "<feDisplacementMap in2='SourceGraphic' scale='9'/>".to_string(),
    ]
    .iter()
    .enumerate()
    {
        let filters = format!(
            "<filter id='f'>{step}</filter>\
             <filter id='small' x='0' y='0' width='.5' height='.5'><feOffset/></filter>"
        );
        // Two filters with their own areas.
        let content = format!("{filters}<g filter='url(#small) url(#f)'>{RECT}</g>");
        left_out(&format!("two{i}.svg"), svg(&content).as_bytes(), UNREADABLE);
        // In a group that is cut.
        let content = format!(
            "{filters}<g filter='url(#small)'>{RECT}<g filter='url(#f)'>\
             <rect width='90' height='90'/></g></g>"
        );
        left_out(&format!("in{i}.svg"), svg(&content).as_bytes(), UNREADABLE);
        let content = format!("{filters}<g filter='url(#f) url(#f)'>{RECT}</g>");
        shown(&format!("same{i}.svg"), svg(&content).as_bytes());
    }
}

/// A blur of a few pixels is computed in another way than a large one, and slowly.
#[test]
fn many_small_blurs_are_not_drawn() {
    let blurred = |steps: usize, count: usize| {
        let steps = "<feGaussianBlur stdDeviation='.5'/>".repeat(steps);
        let shape = "<rect width='1900' height='1900' filter='url(#f)'/>".repeat(count);
        format!(
            "<svg {NS} viewBox='0 0 2000 2000'><filter id='f'>{steps}</filter>\
             <g opacity='.5'>{shape}</g></svg>"
        )
    };
    left_out("a.svg", blurred(6, 3).as_bytes(), TOO_LARGE);
    shown("b.svg", blurred(1, 1).as_bytes());
}

/// Such a group is drawn apart in the PDF: the library forgets there that the whole
/// drawing is shown smaller.
#[test]
fn a_group_does_not_hide_the_scale_of_a_filter() {
    let filter = |steps: usize| {
        let step = "<feMorphology operator='dilate' radius='20'/>".repeat(steps);
        format!("<filter id='f'>{step}</filter>")
    };
    let filtered = "<g filter='url(#f)'><rect width='900' height='900'/></g>";
    let drawing = |content: &str| format!("<svg {NS} viewBox='0 0 90000 90000'>{content}</svg>");
    for (i, group) in [
        format!("<g opacity='.5'>{filtered}</g>"),
        format!("<g style='mix-blend-mode:multiply'>{filtered}</g>"),
        format!("<mask id='m' maskUnits='userSpaceOnUse' width='900' height='900'>{filtered}</mask><g mask='url(#m)'>{RECT}</g>"),
        format!("<pattern id='p' patternUnits='userSpaceOnUse' width='900' height='900'>{filtered}</pattern><rect width='900' height='900' fill='url(#p)'/>"),
    ]
    .iter()
    .enumerate()
    {
        let content = drawing(&(filter(20) + group));
        left_out(&format!("{i}.svg"), content.as_bytes(), TOO_LARGE);
    }
    // Without a group, it is small.
    shown("a.svg", drawing(&(filter(20) + filtered)).as_bytes());
    let small = format!("<filter id='f'><feOffset dx='9'/></filter><g opacity='.5'>{filtered}</g>");
    shown("b.svg", drawing(&small).as_bytes());
}

/// Black PNG image with one bit for each pixel: a small file for its size.
fn plain_png(side: u32) -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |name: &[u8], content: &[u8]| {
        data.extend(u32::try_from(content.len()).unwrap().to_be_bytes());
        let mut sum = flate2::Crc::new();
        sum.update(name);
        sum.update(content);
        data.extend(name);
        data.extend(content);
        data.extend(sum.sum().to_be_bytes());
    };
    let mut header = [side.to_be_bytes(); 2].concat();
    header.extend([1, 0, 0, 0, 0]);
    part(b"IHDR", &header);
    let mut lines = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let line = vec![0; 1 + side.div_ceil(8) as usize];
    for _ in 0..side {
        lines.write_all(&line).unwrap();
    }
    part(b"IDAT", &lines.finish().unwrap());
    part(b"IEND", b"");
    data
}

/// Typst does not read the address of a linked image as the disk does.
#[test]
fn an_svg_does_not_hide_a_huge_image_behind_another_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("big.png"), plain_png(60_000)).unwrap();
    let mut places = vec![
        "@attached/big.png".to_string(),
        format!("@disk{}/big.png", root.display()),
    ];
    #[cfg(unix)]
    {
        std::fs::create_dir_all(root.join("in/deep")).unwrap();
        std::os::unix::fs::symlink("in/deep", root.join("short")).unwrap();
        places.push("short/../big.png".to_string());
    }
    for place in places {
        let image = format!("<image width='9' height='9' href='{place}'/>");
        std::fs::write(root.join("a.svg"), svg(&image)).unwrap();
        let (done, log) = convert(&root, "One\n\n![a](a.svg)\n", &[]);
        assert!(done, "{place}: {log}");
        assert_eq!(
            log,
            format!("warning: doc.md:3: {UNREADABLE}: a.svg\n"),
            "{place}"
        );
    }
}

#[test]
fn a_large_filter_is_not_drawn() {
    let shapes = format!("<g filter='url(#f)'>{RECT}</g>").repeat(40);
    for effect in [
        "<feGaussianBlur stdDeviation='900'/>".repeat(30),
        "<feMorphology operator='dilate' radius='90'/>".to_string(),
        "<feTurbulence baseFrequency='1' numOctaves='90000'/>".to_string(),
    ] {
        let filter = format!(
            "<filter id='f' filterUnits='userSpaceOnUse' x='-90000' y='-90000' \
             width='190000' height='190000'>{effect}</filter>"
        );
        left_out("a.svg", svg(&(filter + &shapes)).as_bytes(), TOO_LARGE);
    }
}

#[test]
fn references_that_multiply_are_counted() {
    let twice = |i: usize, to: &dyn Fn(usize) -> String| to(i - 1).repeat(2);
    let clip = chain(40, &format!("<clipPath id='a0'>{RECT}</clipPath>"), |i| {
        let inside = twice(i, &|to| {
            format!("<rect width='9' height='9' clip-path='url(#a{to})'/>")
        });
        format!("<clipPath id='a{i}' clipPathUnits='objectBoundingBox'>{inside}</clipPath>")
    });
    let mask = chain(40, &format!("<mask id='a0'>{RECT}</mask>"), |i| {
        let inside = twice(i, &|to| {
            format!("<rect width='9' height='9' mask='url(#a{to})'/>")
        });
        format!("<mask id='a{i}'>{inside}</mask>")
    });
    let used = chain(40, "<g id='a0'><path d='M0 0h9v9z'/></g>", |i| {
        let inside = twice(i, &|to| format!("<use x:href='#a{to}' x='1'/>"));
        format!("<g id='a{i}'>{inside}</g>")
    });
    let pattern = |i: usize, inside: &str| {
        format!("<pattern id='a{i}' width='1' height='1'>{inside}</pattern>")
    };
    let patterns = chain(40, &pattern(0, RECT), |i| {
        let inside = twice(i, &|to| {
            format!("<rect width='9' height='9' fill='url(#a{to})'/>")
        });
        pattern(i, &inside)
    });
    let marker = chain(40, &format!("<marker id='a0'>{RECT}</marker>"), |i| {
        let to = i - 1;
        format!("<marker id='a{i}'><path marker-mid='url(#a{to})' d='M0 0h1h1h1h1'/></marker>")
    });
    let image = chain(40, "<rect id='a0' width='9' height='9'/>", |i| {
        let to = i - 1;
        let effect = format!("<feImage x:href='#a{to}'/>").repeat(2);
        format!(
            "<filter id='f{i}'>{effect}</filter>\
             <rect id='a{i}' width='9' height='9' filter='url(#f{i})'/>"
        )
    });
    // The link can also come from a style sheet.
    let styled = chain(40, &format!("<mask id='a0'>{RECT}</mask>"), |i| {
        let to = i - 1;
        let inside = format!("<rect class='c{to}' width='9' height='9'/>").repeat(2);
        format!("<style>g rect, .c{to} {{ mask: url( '#a{to}' ) }}</style><mask id='a{i}'>{inside}</mask>")
    });
    for (content, end) in [
        (clip, "<rect width='9' height='9' clip-path='url(#a39)'/>"),
        (mask, "<rect width='9' height='9' mask='url(#a39)'/>"),
        (used, "<use x:href='#a39'/>"),
        (patterns, "<rect width='9' height='9' fill='url(#a39)'/>"),
        (marker, "<path marker-mid='url(#a39)' d='M0 0h1h1h1h1'/>"),
        (image, ""),
        (styled, "<rect class='c39' width='9' height='9'/>"),
    ] {
        left_out("a.svg", svg(&(content + end)).as_bytes(), TOO_LARGE);
    }
}

#[test]
fn references_that_go_in_circles_are_refused() {
    let circle = |kind: &str, link: &str| -> String {
        (0..3)
            .map(|i| {
                let to = (i + 1) % 3;
                format!(
                    "<{kind} id='a{i}' width='9' height='9'>\
                     <rect width='9' height='9' {link}='url(#a{to})'/></{kind}>"
                )
            })
            .collect()
    };
    for (kind, link) in [
        ("clipPath", "clip-path"),
        ("mask", "mask"),
        ("pattern", "fill"),
    ] {
        let content = circle(kind, link) + &format!("<g {link}='url(#a0)'>{RECT}</g>");
        left_out("a.svg", svg(&content).as_bytes(), UNREADABLE);
    }
    // The color comes from the group.
    let content = format!(
        "<g fill='url(#p)'><pattern id='p' width='9' height='9'>{RECT}</pattern>{RECT}</g>"
    );
    left_out("a.svg", svg(&content).as_bytes(), UNREADABLE);
    // A marker does not mark its own line.
    let content = "<style>path { marker-end: url(#m) }</style>\
                   <marker id='m' overflow='visible'><path d='M0 0h9v9z'/></marker>\
                   <path d='M0 0h50'/>";
    shown("a.svg", svg(content).as_bytes());
}

#[test]
fn deep_drawings_are_refused() {
    let deep = |count: usize| {
        let content = format!(
            "{}{RECT}{}",
            "<g opacity='.9'>".repeat(count),
            "</g>".repeat(count)
        );
        svg(&content)
    };
    left_out("a.svg", deep(1000).as_bytes(), TOO_LARGE);
    shown("a.svg", deep(60).as_bytes());
}

fn percent(data: &[u8]) -> String {
    data.iter().map(|byte| format!("%{byte:02x}")).collect()
}

fn zipped(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(data).unwrap();
    out.finish().unwrap()
}

/// Drawing with a few thousand elements made of others, `levels` deep.
fn many(levels: usize) -> String {
    let used = chain(levels, "<g id='a0'><path d='M0 0h9v9z'/></g>", |i| {
        let inside = format!("<use x:href='#a{}'/>", i - 1).repeat(2);
        format!("<g id='a{i}'>{inside}</g>")
    });
    svg(&format!("{used}<use x:href='#a{}'/>", levels - 1))
}

#[test]
fn an_image_in_an_image_is_checked_too() {
    let inside = |data: &[u8], start: &str| {
        let data = percent(data);
        svg(&format!(
            "<image width='9' height='9' x:href='{start}image/svg+xml,{data}'/>"
        ))
    };
    left_out(
        "a.svg",
        inside(many(40).as_bytes(), "data:").as_bytes(),
        TOO_LARGE,
    );
    left_out(
        "a.svg",
        inside(many(40).as_bytes(), "&#9;da&#10;ta:").as_bytes(),
        TOO_LARGE,
    );
    left_out(
        "a.svgz",
        &zipped(inside(&zipped(many(40).as_bytes()), "data:").as_bytes()),
        TOO_LARGE,
    );
    // They add up.
    let one = percent(many(14).as_bytes());
    let image = format!("<image width='9' height='9' x:href='data:image/svg+xml,{one}'/>");
    left_out("a.svg", svg(&image.repeat(60)).as_bytes(), TOO_LARGE);
    shown("a.svg", svg(&image).as_bytes());
    // In the address of the document.
    let dir = tempfile::tempdir().unwrap();
    let md = format!(
        "![a](data:image/svg+xml,{})\n",
        percent(many(40).as_bytes())
    );
    let (done, log) = convert(dir.path(), &md, &[]);
    assert!(done && log.contains(TOO_LARGE), "{log}");
}

#[test]
fn entities_are_limited() {
    let doc = |entities: &str, content: &str| {
        format!(
            "<?xml version='1.0'?><!DOCTYPE svg [{entities}]>{}",
            svg(content)
        )
    };
    let long = format!("<!ENTITY a \"{}\">", "x".repeat(200_000));
    left_out(
        "a.svg",
        doc(&long, &format!("<desc>{}</desc>", "&a;".repeat(50_000))).as_bytes(),
        TOO_LARGE,
    );
    let nested = "<!ENTITY a \"<g/><g/>\"><!ENTITY b \"&a;&a;\">";
    left_out("a.svg", doc(nested, "&b;").as_bytes(), TOO_LARGE);
    // As written by Illustrator and Inkscape.
    let illustrator = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
        <!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\" [\n\
        \t<!ENTITY ns_extend \"http://ns.adobe.com/Extensibility/1.0/\">\n\
        \t<!ENTITY ns_ai \"http://ns.adobe.com/AdobeIllustrator/10.0/\">\n\
        \t<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">\n]>\n\
        <svg version=\"1.1\" xmlns:e=\"&ns_extend;\" xmlns:i=\"&ns_ai;\" xmlns=\"&ns_svg;\" \
        width=\"90\" height=\"90\"><switch><g i:extraneous=\"self\"><rect width=\"9\" height=\"9\"/></g></switch></svg>";
    shown("a.svg", illustrator.as_bytes());
    let inkscape = format!(
        "<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.0//EN\" \"http://www.w3.org/TR/2001/REC-SVG-20010904/DTD/svg10.dtd\">{}",
        svg(RECT)
    );
    shown("a.svg", inkscape.as_bytes());
}

#[test]
fn styles_that_take_long_are_refused() {
    let deep = format!(
        "{}<rect class='z' width='9' height='9'/>{}",
        "<g>".repeat(90),
        "</g>".repeat(90)
    );
    let content = format!(
        "<style>q {} .z {{ fill: red }}</style>{}",
        "* ".repeat(30),
        deep.repeat(9)
    );
    left_out("a.svg", svg(&content).as_bytes(), TOO_LARGE);
}

#[test]
fn large_ordinary_drawings_are_shown() {
    // A cloud of points, as Matplotlib writes it.
    let mut points = String::from(
        "<defs><path id='m' d='M0 3C.8 3 1.6 2.7 2.1 2.1 2.7 1.6 3 .8 3 0z' style='stroke:#1f77b4'/>\
         <clipPath id='c'><rect x='7' y='7' width='400' height='300'/></clipPath></defs>\
         <g clip-path='url(#c)'>",
    );
    for i in 0..20_000 {
        let (x, y) = (i % 397, i * 7 % 293);
        write!(
            points,
            "<use x:href='#m' x='{x}.25' y='{y}.5' style='fill:#1f77b4;stroke:#1f77b4'/>"
        )
        .unwrap();
    }
    points.push_str("</g>");
    shown("plot.svg", svg(&points).as_bytes());

    // Boxes with a shadow and arrows between them, as drawing programs write them.
    let mut boxes = String::from(
        "<defs><filter id='s' x='-20%' y='-20%' width='140%' height='160%'>\
         <feGaussianBlur in='SourceAlpha' stdDeviation='1.7' result='b'/>\
         <feOffset in='b' dx='3' dy='3' result='o'/><feFlood flood-color='#3D4574' flood-opacity='.4' result='c'/>\
         <feComposite in='c' in2='o' operator='in' result='s'/>\
         <feMerge><feMergeNode in='s'/><feMergeNode in='SourceGraphic'/></feMerge></filter>\
         <marker id='e' markerWidth='9' markerHeight='9' orient='auto'><path d='M0 0L9 4L0 9z'/></marker>\
         <linearGradient id='g'><stop offset='0' stop-color='#fff'/><stop offset='1' stop-color='#ccc'/></linearGradient>\
         </defs><style>.box { fill: url(#g); stroke: #333; filter: url(#s) }</style>",
    );
    for i in 0..60 {
        let (x, y) = (i % 10 * 100, i / 10 * 100);
        write!(
            boxes,
            "<rect class='box' x='{x}' y='{y}' width='80' height='50'/>\
             <path d='M{x} {y}h90' stroke='#333' marker-end='url(#e)'/><text x='{x}' y='{y}'>Step {i}</text>"
        )
        .unwrap();
    }
    let boxes = format!("<svg {NS} width='1000' height='600'>{boxes}</svg>");
    shown("boxes.svg", boxes.as_bytes());

    // An illustration: blurred shapes over the page, a mask, patterns.
    let mut art = String::from(
        "<defs><filter id='b' x='-.2' y='-.2' width='1.4' height='1.4'><feGaussianBlur stdDeviation='12'/></filter>\
         <pattern id='h' width='4' height='4' patternUnits='userSpaceOnUse'><path d='M0 4L4 0' stroke='#000'/></pattern>\
         <mask id='m'><rect width='800' height='1000' fill='#888'/></mask></defs>",
    );
    for i in 0..30 {
        write!(
            art,
            "<circle cx='{}' cy='{}' r='90' fill='#a4c' filter='url(#b)'/>",
            i * 20,
            i * 30
        )
        .unwrap();
        write!(
            art,
            "<rect x='{}' width='40' height='40' fill='url(#h)' mask='url(#m)'/>",
            i * 20
        )
        .unwrap();
    }
    let art = format!("<svg {NS} viewBox='0 0 800 1000'>{art}</svg>");
    shown("art.svg", art.as_bytes());
}

/// PDF file with these objects, numbered from 1.
fn pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut places = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        places.push(out.len());
        writeln!(out, "{} 0 obj", i + 1).unwrap();
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let start = out.len();
    writeln!(out, "xref\n0 {}\n0000000000 65535 f ", objects.len() + 1).unwrap();
    for place in places {
        writeln!(out, "{place:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF",
        objects.len() + 1
    )
    .unwrap();
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend(data);
    out.extend(b"\nendstream");
    out
}

const CATALOG: &str = "<< /Type /Catalog /Pages 2 0 R >>";
const PAGES: &str = "<< /Type /Pages /Kids [3 0 R] /Count 1 >>";

/// PDF file with one page: more of its dictionary, then the objects from 4.
fn one_page(page: &str, objects: &[Vec<u8>]) -> Vec<u8> {
    let page = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 90 90] {page} >>");
    let mut all = vec![CATALOG.into(), PAGES.into(), page.into_bytes()];
    all.extend(objects.iter().cloned());
    pdf(&all)
}

/// `size` times the same byte, compressed.
fn repeated(size: usize) -> Vec<u8> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    let block = vec![b' '; 1 << 20];
    for _ in 0..size >> 20 {
        out.write_all(&block).unwrap();
    }
    out.finish().unwrap()
}

fn deflated(data: &[u8]) -> Vec<u8> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(data).unwrap();
    out.finish().unwrap()
}

#[test]
fn deep_pdf_files_are_refused() {
    let nest = |count: usize| format!("{}{}", "[".repeat(count), "]".repeat(count));
    let deep = nest(1_000_000);
    left_out("a.pdf", &one_page(&format!("/A {deep}"), &[]), TOO_LARGE);
    let dicts = format!("{}1{}", "<</A ".repeat(500_000), ">>".repeat(500_000));
    left_out("a.pdf", &one_page(&format!("/A {dicts}"), &[]), TOO_LARGE);
    // Brackets that do not count.
    let hidden = "[(])%]\n".repeat(300_000) + &"]".repeat(300_000);
    left_out("a.pdf", &one_page(&format!("/A {hidden}"), &[]), TOO_LARGE);
    // They only look so.
    let text = format!("({})", "[ ".repeat(100_000));
    shown(
        "a.pdf",
        &one_page(&format!("/A {} /B {text}", nest(50)), &[]),
    );
}

/// PDF file whose objects from 2 are in a compressed one.
fn packed(objects: &[&str], more: &str) -> Vec<u8> {
    packed_with(objects, more, "", |data| data)
}

/// The same, for a file that is encrypted with an empty password. The keys are those
/// of the object 4.
fn locked(objects: &[&str; 2]) -> Vec<u8> {
    const KEY: [u8; 16] = [
        0x2e, 0x12, 0x3e, 0x32, 0x75, 0x51, 0x20, 0x3c, 0xf1, 0xff, 0xa3, 0xea, 0x27, 0x59, 0xb5,
        0x69,
    ];
    let lock =
        "/ID [(0123456789abcdef)] /Encrypt << /Filter /Standard /V 2 /R 3 /Length 128 /P -4 \
         /O <36451bd39d753b7c1d10922c28e6665aa4f3353fb0348b536893e3b1db5c579b> \
         /U <71d84a4944e8c4c9251aa9da054e4f3500000000000000000000000000000000> >>";
    packed_with(objects, "", lock, |data| {
        // RC4.
        let mut state: Vec<u8> = (0..=255).collect();
        let mut j = 0;
        for i in 0..256 {
            j = (j + usize::from(state[i]) + usize::from(KEY[i % 16])) % 256;
            state.swap(i, j);
        }
        let (mut i, mut j) = (0, 0);
        let encrypt = |byte| {
            i = (i + 1) % 256;
            j = (j + usize::from(state[i])) % 256;
            state.swap(i, j);
            byte ^ state[(usize::from(state[i]) + usize::from(state[j])) % 256]
        };
        data.into_iter().map(encrypt).collect()
    })
}

fn packed_with(
    objects: &[&str],
    more: &str,
    trailer: &str,
    encrypt: impl FnOnce(Vec<u8>) -> Vec<u8>,
) -> Vec<u8> {
    let mut head = String::new();
    let mut body = String::new();
    for (i, object) in objects.iter().enumerate() {
        write!(head, "{} {} ", i + 2, body.len()).unwrap();
        body.push_str(object);
        body.push(' ');
    }
    let holder = objects.len() + 2;
    let mut out = b"%PDF-1.7\n".to_vec();
    let first = out.len();
    writeln!(out, "1 0 obj\n{CATALOG}\nendobj").unwrap();
    let second = out.len();
    let dict = format!(
        "/Type /ObjStm /N {} /First {} /Filter /FlateDecode {more}",
        objects.len(),
        head.len()
    );
    writeln!(out, "{holder} 0 obj").unwrap();
    let data = encrypt(deflated((head + &body).as_bytes()));
    out.extend(stream(&dict, &data));
    out.extend(b"\nendobj\n");
    let start = out.len();
    let mut table = vec![0u8; 7];
    table.push(1);
    table.extend((first as u32).to_be_bytes());
    table.extend([0, 0]);
    for i in 0..objects.len() {
        table.push(2);
        table.extend((holder as u32).to_be_bytes());
        table.extend((i as u16).to_be_bytes());
    }
    table.push(1);
    table.extend((second as u32).to_be_bytes());
    table.extend([0, 0]);
    let dict = format!(
        "/Type /XRef /W [1 4 2] /Size {} /Root 1 0 R {trailer}",
        holder + 1
    );
    writeln!(out, "{} 0 obj", holder + 1).unwrap();
    out.extend(stream(&dict, &table));
    write!(out, "\nendobj\nstartxref\n{start}\n%%EOF").unwrap();
    out
}

#[test]
fn compressed_objects_are_checked() {
    let page = |more: &str| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 90 90] {more} >>");
    shown("a.pdf", &packed(&[PAGES, &page("")], ""));
    let deep = format!("/A {}{}", "[".repeat(1_000_000), "]".repeat(1_000_000));
    left_out("a.pdf", &packed(&[PAGES, &page(&deep)], ""), TOO_LARGE);
    shown("a.pdf", &locked(&[PAGES, &page("")]));
    left_out("a.pdf", &locked(&[PAGES, &page(&deep)]), TOO_LARGE);
    let round = "<< /Type /Pages /Kids [2 0 R] >>";
    left_out("a.pdf", &locked(&[round, &page("")]), UNREADABLE);
    left_out("a.pdf", &packed(&[round, &page("")], ""), UNREADABLE);
    // How to read the compressed object is inside it.
    let circle = packed(&[PAGES, &page(""), "90"], "/DecodeParms 4 0 R");
    left_out("a.pdf", &circle, UNREADABLE);
}

#[test]
fn the_pages_of_a_pdf_file_are_counted() {
    let circle = [
        CATALOG,
        "<< /Type /Pages /Kids [3 0 R] >>",
        "<< /Type /Pages /Kids [2 0 R] >>",
    ];
    left_out(
        "a.pdf",
        &pdf(&circle.map(|o| o.as_bytes().to_vec())),
        UNREADABLE,
    );
    let mut objects = vec![CATALOG.as_bytes().to_vec()];
    for i in 3..45 {
        objects.push(format!("<< /Type /Pages /Kids [{i} 0 R {i} 0 R] >>").into_bytes());
    }
    objects.push(b"<< /Type /Page /MediaBox [0 0 9 9] >>".to_vec());
    left_out("a.pdf", &pdf(&objects), TOO_LARGE);
}

#[test]
fn the_content_of_a_pdf_file_is_limited() {
    let flate = "/Filter /FlateDecode";
    let large = repeated(3 << 30);
    left_out(
        "a.pdf",
        &one_page("/Contents 4 0 R", &[stream(flate, &large)]),
        TOO_LARGE,
    );
    let twice = deflated(&large);
    let filters = "/Filter [/FlateDecode /FlateDecode]";
    left_out(
        "a.pdf",
        &one_page("/Contents 4 0 R", &[stream(filters, &twice)]),
        TOO_LARGE,
    );
    // The same one, many times.
    let contents = format!("/Contents [{}]", "4 0 R ".repeat(40));
    let part = stream(flate, &repeated(200 << 20));
    left_out("a.pdf", &one_page(&contents, &[part]), TOO_LARGE);
    // The table of the objects.
    let mut table = b"%PDF-1.7\n1 0 obj\n".to_vec();
    let start = table.len() - 8;
    let dict = "/Type /XRef /W [1 4 2] /Size 9 /Root 1 0 R /Filter /FlateDecode";
    table.extend(stream(dict, &large));
    write!(table, "\nendobj\nstartxref\n{start}\n%%EOF").unwrap();
    left_out("a.pdf", &table, TOO_LARGE);
    let mut table = b"%PDF-1.7\n1 0 obj\n".to_vec();
    table.extend(stream(
        "/Type /XRef /W [0 0 0] /Size 4000000000 /Root 1 0 R",
        b"a",
    ));
    write!(table, "\nendobj\nstartxref\n{start}\n%%EOF").unwrap();
    left_out("a.pdf", &table, UNREADABLE);
}

#[test]
fn a_fax_image_is_measured() {
    for columns in [
        "5294967296",
        "4294967295",
        "9999999999999999999999",
        "1000000000.5",
    ] {
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width 9 /Height 9 /BitsPerComponent 1 \
             /ColorSpace /DeviceGray /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns {columns} >>"
        );
        // Lines that repeat the white one above.
        let image = stream(&dict, &[0xff; 9000]);
        let page = "/Contents 4 0 R /Resources << /XObject << /A 5 0 R >> >>";
        let file = one_page(page, &[stream("", b"q 9 0 0 9 0 0 cm /A Do Q"), image]);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.pdf"), file).unwrap();
        let options = ["--pdf-standard", "a-2b"];
        let (done, log) = convert(dir.path(), "![a](a.pdf)\n", &options);
        assert!(!done, "{log}");
        assert!(log.contains("too large or too complex"), "{log}");
    }
}

#[test]
fn a_long_pdf_file_is_shown() {
    // Many pages, some with a large image.
    let count = 700;
    let mut objects = vec![CATALOG.as_bytes().to_vec(), Vec::new()];
    let mut kids = String::new();
    let mut random = 1u32;
    let mut noise = |size: usize| -> Vec<u8> {
        let next = std::iter::repeat_with(|| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            random as u8
        });
        next.take(size).collect()
    };
    for i in 0..count {
        let page = objects.len() + 1;
        write!(kids, "{page} 0 R ").unwrap();
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents {} 0 R \
                 /Resources << /XObject << /A {} 0 R >> >> >>",
                page + 1,
                page + 2
            )
            .into_bytes(),
        );
        let lines = "0 0 m 5 5 l S\n".repeat(2000);
        objects.push(stream("/Filter /FlateDecode", &deflated(lines.as_bytes())));
        let size = if i % 50 == 0 { 1200 } else { 90 };
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {size} /Height {size} /BitsPerComponent 8 \
             /ColorSpace /DeviceRGB /Filter /FlateDecode"
        );
        objects.push(stream(&dict, &deflated(&noise(size * size * 3))));
    }
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>").into_bytes();
    let file = pdf(&objects);
    println!("{} MB", file.len() >> 20);
    shown("a.pdf", &file);
}

#[test]
fn the_other_places_of_an_image_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.svg"), many(40)).unwrap();
    std::fs::write(
        dir.path().join("a.pdf"),
        one_page(&format!("/A {}", "[".repeat(1_000_000)), &[]),
    )
    .unwrap();
    for name in ["a.svg", "a.pdf"] {
        let md = format!("---\nlogo: {name}\n---\n\n<img src=\"{name}\" width=\"50\">\n");
        let (_, log) = convert(dir.path(), &md, &[]);
        assert!(log.contains(TOO_LARGE), "{log}");
        // Named by the code of a style.
        std::fs::write(dir.path().join("s.typ"), format!("#image(\"{name}\")\n")).unwrap();
        let (done, log) = convert(dir.path(), "One\n", &["--style", "s.typ"]);
        assert!(!done && log.contains(TOO_LARGE), "{log}");
    }
}

/// Photo of one color in this format.
fn photo(format: image::ImageFormat, color: [u8; 3]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::from_pixel(40, 30, image::Rgb(color));
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

#[test]
fn a_photo_with_the_extension_of_another_format_is_shown() {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    std::fs::create_dir(at("in")).unwrap();
    for (name, format) in [
        ("a.jpg", Png),
        ("b.png", Jpeg),
        ("c.jpeg", WebP),
        ("d.webp", Gif),
    ] {
        // Three images: a PDF keeps one copy of those that are the same.
        for (i, name) in [name.to_string(), format!("2{name}"), format!("in/{name}")]
            .iter()
            .enumerate()
        {
            std::fs::write(at(name), photo(format, [i as u8 * 90, 9, 9])).unwrap();
        }
        let md = format!(
            "---\ntemplate: report\nlogo: {name}\ncover: {name}\nlast-page: {name}\n\
             footer: '![f]({name})'\n---\n# T\n\n![a](2{name})\n\nText ![a](in/{name}) \
             <img src=\"{name}\" width=\"50\">\n\n![a]({name} \"Caption\")\n"
        );
        let (done, log) = convert(dir.path(), &md, &["--strict"]);
        assert!(done, "{name}: {log}");
        let pdf = std::fs::read(at("doc.pdf")).unwrap();
        let images = pdf.windows(14).filter(|part| part == b"/Subtype/Image");
        // Some have their transparency in another one.
        assert!(images.count() >= 3, "{name}");
    }
}

#[test]
fn a_wrong_extension_hides_nothing() {
    const SVG: &str = "this file is an SVG image, rename it to end with .svg";
    left_out("a.jpg", &plain_png(40_000), TOO_LARGE);
    left_out("a.png", svg("<rect width='9' height='9'/>").as_bytes(), SVG);
    left_out("a.jpg", many(40).as_bytes(), SVG);
    left_out(
        "a.webp",
        &one_page("", &[]),
        "this file is a PDF, rename it to end with .pdf",
    );
    left_out(
        "a.svg",
        &photo(image::ImageFormat::Png, [9; 3]),
        "this file is a PNG image, rename it to end with .png",
    );
    // A photo that is damaged.
    let png = photo(image::ImageFormat::Png, [9; 3]);
    left_out("a.jpg", &png[..40], UNREADABLE);
}

#[test]
fn a_pdf_file_with_a_password_is_named_so() {
    let objects = [
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 90 90] >>",
    ];
    let open = locked(&objects);
    shown("a.pdf", &open);
    // What tells that a password is right.
    let at = open.windows(4).position(|part| part == b"/U <").unwrap() + 4;
    let mut closed = open;
    closed[at..at + 8].copy_from_slice(b"00000000");
    left_out("a.pdf", &closed, "PDF protected by a password");
}

/// A user can copy the advice of a message in a terminal.
#[cfg(unix)]
#[test]
fn the_advice_for_an_image_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let docs = dir.path().join("docs");
    std::fs::create_dir(&docs).unwrap();
    let place = dir.path().canonicalize().unwrap();
    let place = place.display();
    for (address, advice) in [
        ("/logo.png", None),
        ("../img/a.png", Some(format!("--allow \"{place}/img\""))),
        ("../a$(b)/a.png", Some(format!("--allow '{place}/a$(b)'"))),
        ("../a%60b%60/a.png", Some(format!("--allow '{place}/a`b`'"))),
        ("../a'$b/a.png", Some(format!("--allow '{place}/a'\\''$b'"))),
        (
            "../a%0Ab/a.png",
            Some("give its folder to --allow".to_string()),
        ),
    ] {
        let (done, log) = convert(&docs, &format!("![a](<{address}>)\n"), &[]);
        assert!(done && log.contains("outside the document folder"), "{log}");
        match advice {
            Some(advice) => assert!(log.contains(&format!("{advice})")), "{advice}: {log}"),
            None => assert!(!log.contains("allow"), "{log}"),
        }
    }
}
