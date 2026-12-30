//! Images of the pages, for the addresses in `page:` that the interface shows.

use benzaiten_app::worker::Worker;
use percent_encoding::percent_decode_str;
use tauri::http::{header, Response, StatusCode};

/// Widest image, for a page that is zoomed in on a very dense screen.
const MAX_WIDTH: u32 = 4000;

/// Answer for `/<version>/<page>/<width>`.
pub fn answer(worker: &Worker, path: &str) -> Response<Vec<u8>> {
    let image = parse(path).and_then(|(version, page, width)| worker.page(version, page, width));
    let (status, kind, body) = match image {
        Some(image) => (StatusCode::OK, "image/png", image),
        None => (StatusCode::NOT_FOUND, "text/plain", Vec::new()),
    };
    // The versions start again at 1 with the program: nothing may be kept.
    let response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CACHE_CONTROL, "no-store")
        .body(body);
    response.expect("valid headers")
}

fn parse(path: &str) -> Option<(u64, usize, u32)> {
    let path = percent_decode_str(path).decode_utf8().ok()?;
    let mut parts = path.trim_start_matches('/').split('/');
    let version = parts.next()?.parse().ok()?;
    let page = parts.next()?.parse().ok()?;
    let width: u32 = parts.next()?.parse().ok()?;
    parts
        .next()
        .is_none()
        .then_some((version, page, width.clamp(1, MAX_WIDTH)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_names_a_page() {
        assert_eq!(parse("/3%2F0%2F800"), Some((3, 0, 800)));
        assert_eq!(parse("/3/12/99999"), Some((3, 12, MAX_WIDTH)));
        for wrong in ["/", "/3/0", "/3/0/800/1", "/a/0/800", "/3/-1/800"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
