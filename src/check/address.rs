//! Images written in an address, after `data:`.

use super::{TOO_LARGE, UNREADABLE};
use crate::remote;

/// Text after the scheme of an address, in any case.
pub(crate) fn strip_scheme<'u>(url: &'u str, scheme: &str) -> Option<&'u str> {
    let start = url.get(..scheme.len())?;
    start
        .eq_ignore_ascii_case(scheme)
        .then(|| &url[scheme.len()..])
}

/// Content of an address, after `data:`.
pub(crate) fn data_bytes(url: &str) -> Result<Vec<u8>, &'static str> {
    const MAX: usize = remote::MAX_SIZE;

    let (kind, content) = url.split_once(',').ok_or(UNREADABLE)?;
    let base64 = kind.trim_end().to_ascii_lowercase().ends_with(";base64");
    // Each byte takes 4/3 characters, or three with `%`.
    if content.len() > 4 * MAX {
        return Err(TOO_LARGE);
    }
    let mut data: Vec<u8> = percent_encoding::percent_decode_str(content).collect();
    if base64 {
        data = decode_base64(&data).ok_or(UNREADABLE)?;
    }
    if data.len() > MAX {
        return Err(TOO_LARGE);
    }
    Ok(data)
}

/// Decodes Base64. Spaces are accepted, the final `=` can be missing.
pub(crate) fn decode_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    let text = text.trim_ascii_end();
    let text = text.strip_suffix(b"=").unwrap_or(text);
    let text = text.strip_suffix(b"=").unwrap_or(text);
    for byte in text.iter().filter(|b| !b.is_ascii_whitespace()) {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(out)
}

/// Address as the library that reads the SVG files takes it: without the ends of
/// lines, the control characters around it, and what follows `#`.
pub(super) fn cleaned(value: &str) -> String {
    let value = value.trim_matches(|c: char| c <= ' ');
    let value = value.replace(['\t', '\n', '\r'], "");
    match value.split_once('#') {
        Some((address, _)) if !address.is_empty() => address.to_string(),
        _ => value,
    }
}
