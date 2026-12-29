//! Pages of a document as images, for an interface that shows them.

use anyhow::{Context, Result};

use typst::utils::Scalar;
use typst_layout::Page;
use typst_render::{render, RenderOptions};

use crate::compile::PagedDocument;

/// Most pixels in an image: a page can be as long as its content.
const MAX_PIXELS: f64 = 40_000_000.0;

/// Width and height of each page, in points.
pub fn sizes(doc: &PagedDocument) -> Vec<(f64, f64)> {
    doc.pages().iter().map(size).collect()
}

fn size(page: &Page) -> (f64, f64) {
    let size = page.frame.size();
    (size.x.to_pt(), size.y.to_pt())
}

/// PNG image of a page, counted from 0, with a width in pixels. It is smaller for
/// a page that would take too much memory.
pub fn png(doc: &PagedDocument, page: usize, width: u32) -> Result<Vec<u8>> {
    let page = doc.pages().get(page).context("no such page")?;
    let options = RenderOptions {
        pixel_per_pt: Scalar::new(scale(size(page), width)),
        render_bleed: false,
    };
    render(page, &options)
        .encode_png()
        .context("cannot make the image of the page")
}

/// Pixels for each point.
fn scale((width, height): (f64, f64), pixels: u32) -> f64 {
    let (width, height) = (width.max(1.0), height.max(1.0));
    let asked = f64::from(pixels.max(1)) / width;
    asked.min((MAX_PIXELS / (width * height)).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Access;
    use crate::compile::compile_doc;
    use crate::template::Template;

    #[test]
    fn a_page_has_the_width_asked_for() {
        let source = "#set page(width: 200pt, height: 100pt)\nA\n#pagebreak()\nB";
        let access = Access::new(std::path::Path::new("."));
        let doc = compile_doc(source, &access, &Template::default()).unwrap();
        assert_eq!(sizes(&doc), [(200.0, 100.0); 2]);
        let image = png(&doc, 1, 500).unwrap();
        let size = imagesize::blob_size(&image).unwrap();
        assert_eq!((size.width, size.height), (500, 250));
        assert!(png(&doc, 2, 500).is_err());
    }

    #[test]
    fn a_very_long_page_stays_small() {
        assert_eq!(scale((100.0, 200.0), 300), 3.0);
        let long = scale((600.0, 1_000_000.0), 4000);
        assert!(600.0 * 1_000_000.0 * long * long <= MAX_PIXELS * 1.001);
    }
}
