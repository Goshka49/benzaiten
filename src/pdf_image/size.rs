//! Size of the content of a PDF page, before it is decoded.

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::Read;
use std::time::Instant;

use flate2::read::{DeflateDecoder, ZlibDecoder};
use hayro_svg::hayro_interpret::hayro_syntax::object::{
    Array, Dict, MaybeRef, Name, Number, ObjRef, Object, Stream,
};
use hayro_svg::hayro_interpret::hayro_syntax::page::Page;
use hayro_svg::hayro_interpret::hayro_syntax::Filter;

use crate::check::{is_deep, is_deep_image};

use super::{Problem, MAX_PIXELS, TOO_COMPLEX, TOO_LONG};

/// Size of the decoded content of a page, in bytes.
const MAX_DATA: usize = 500_000_000;

/// Checks all that a page uses, before it is decoded: a few bytes can hold
/// gigabytes, and nothing would stop the library. Tells whether the page can draw
/// with a transparent color.
pub fn check(page: &Page, end: Instant) -> Result<bool, Problem> {
    const MAX_OBJECTS: usize = 1_000_000;

    let mut left = MAX_DATA;
    let mut seen = HashSet::new();
    let mut count = 0;
    let mut see_through = false;
    let mut found = vec![Object::Dict(page.raw().clone())];
    // A page can use the resources of the group of pages that holds it.
    let mut resources = Some(page.resources());
    while let Some(group) = resources {
        for dict in [
            &group.ext_g_states,
            &group.fonts,
            &group.color_spaces,
            &group.x_objects,
            &group.patterns,
            &group.shadings,
        ] {
            found.push(Object::Dict(dict.clone()));
        }
        resources = group.parent();
    }
    while let Some(object) = found.pop() {
        count += 1;
        if count > MAX_OBJECTS {
            return Err(TOO_COMPLEX);
        }
        if Instant::now() > end {
            return Err(TOO_LONG);
        }
        match &object {
            Object::Array(array) => {
                for value in array.raw_iter() {
                    found.extend(follow(page, &mut seen, value));
                }
            }
            Object::Dict(dict) => {
                let opacities = ["ca", "CA"].map(|key| dict.get::<f32>(key).unwrap_or(1.0));
                see_through |= opacities.iter().any(|opacity| *opacity < 1.0);
                follow_entries(page, &mut seen, dict, &mut found);
            }
            Object::Stream(stream) => {
                left = left.checked_sub(decoded(stream)?).ok_or(TOO_COMPLEX)?;
                // Any of them could be the code of a drawing.
                let is_image = |filter: &Filter| {
                    use Filter::{CcittFaxDecode, DctDecode, Jbig2Decode, JpxDecode};
                    matches!(filter, CcittFaxDecode | DctDecode | Jbig2Decode | JpxDecode)
                };
                if !stream.filters().iter().any(is_image) {
                    let content = stream.decoded().unwrap_or_default();
                    let kind = stream.dict().get::<Name>("Subtype");
                    let is_nested = match kind.is_some_and(|kind| kind.as_ref() == b"Image") {
                        true => is_deep_image(&content),
                        false => is_deep(&content),
                    };
                    if is_nested {
                        return Err(TOO_COMPLEX);
                    }
                }
                follow_entries(page, &mut seen, stream.dict(), &mut found);
            }
            _ => {}
        }
    }
    Ok(see_through)
}

/// Object that a value gives, if it is not already known.
fn follow<'a>(
    page: &Page<'a>,
    seen: &mut HashSet<ObjRef>,
    value: MaybeRef<Object<'a>>,
) -> Option<Object<'a>> {
    match value {
        MaybeRef::Ref(to) => seen.insert(to).then(|| page.xref().get(to.into()))?,
        MaybeRef::NotRef(object) => Some(object),
    }
}

fn follow_entries<'a>(
    page: &Page<'a>,
    seen: &mut HashSet<ObjRef>,
    dict: &Dict<'a>,
    found: &mut Vec<Object<'a>>,
) {
    // What does not serve to draw the page: the pages around it, its notes, and
    // the private data of the programs.
    const OTHERS: [&[u8]; 6] = [
        b"Parent",
        b"Annots",
        b"B",
        b"Metadata",
        b"PieceInfo",
        b"Thumb",
    ];
    for (key, value) in dict.entries() {
        if !OTHERS.contains(&key.as_ref()) {
            found.extend(follow(page, seen, value));
        }
    }
}

/// Size of the content of a stream, in bytes: it is exact for the usual formats,
/// and the most that it can be for the others.
pub fn decoded(stream: &Stream) -> Result<usize, Problem> {
    let dict = stream.dict();
    // The library cuts those that are too large: they are kept as they are.
    let number = |dict: &Dict, long: &str, short: &str| {
        let number = dict
            .get::<Number>(long)
            .or_else(|| dict.get::<Number>(short));
        number.map(|number| u64::try_from(number.as_i64()).unwrap_or(0))
    };
    let width = number(dict, "Width", "W");
    let height = number(dict, "Height", "H");
    if width.unwrap_or(0).saturating_mul(height.unwrap_or(0)) > MAX_PIXELS {
        return Err(TOO_COMPLEX);
    }
    let raw = stream.raw_data();
    // Those of a fax. Without any height, its data tells it.
    let (mut columns, mut rows) = (1728, height.unwrap_or(0));
    // The content is changed again, after it is decoded.
    let mut is_changed = false;
    for key in ["DecodeParms", "DP"] {
        let one = dict.get::<Dict>(key).into_iter();
        let several = dict.get::<Array>(key).into_iter();
        for params in one.chain(several.flat_map(|all| all.iter::<Dict>())) {
            columns = columns.max(number(&params, "Columns", "Columns").unwrap_or(0));
            rows = rows.max(number(&params, "Rows", "Rows").unwrap_or(0));
            is_changed |= number(&params, "Predictor", "Predictor").unwrap_or(1) > 1;
        }
    }
    if columns > MAX_PIXELS {
        return Err(TOO_COMPLEX);
    }
    if rows == 0 {
        rows = u64::MAX;
    }
    let mut data: Cow<[u8]> = Cow::Borrowed(&raw);
    // Without the content, only the most that its size can be is known.
    let mut known = true;
    let mut size = data.len();
    for filter in stream.filters() {
        let content = match filter {
            Filter::AsciiHexDecode => Some(from_hex(&data)),
            Filter::Ascii85Decode => Some(from_ascii85(&data)),
            Filter::FlateDecode if known => inflate(&data)?,
            _ => None,
        };
        let is_exact = !(is_changed && matches!(filter, Filter::FlateDecode));
        size = match filter {
            Filter::AsciiHexDecode | Filter::Ascii85Decode => size,
            Filter::FlateDecode => size.saturating_mul(1032),
            Filter::RunLengthDecode => size.saturating_mul(64),
            // 12 bits give at most the 4096 bytes of the longest entry.
            Filter::LzwDecode => size.saturating_mul(2731),
            Filter::CcittFaxDecode => {
                let bits = (size as u64).saturating_mul(8);
                usize::try_from(columns.saturating_mul(rows.min(bits))).unwrap_or(usize::MAX)
            }
            Filter::JpxDecode | Filter::Jbig2Decode if !known => return Err(TOO_COMPLEX),
            Filter::JpxDecode => {
                check_jpeg2000(&data)?;
                size
            }
            Filter::Jbig2Decode => {
                check_jbig2(&data)?;
                size
            }
            // It is never larger than the dictionary says.
            Filter::DctDecode | Filter::Crypt => size,
        };
        match content.filter(|_| known) {
            Some(content) => {
                size = content.len();
                data = Cow::Owned(content);
                known = is_exact;
            }
            None => known = false,
        }
        if size > MAX_DATA {
            return Err(TOO_COMPLEX);
        }
    }
    Ok(size)
}

/// `None` when the library would guess what a damaged content is.
fn inflate(data: &[u8]) -> Result<Option<Vec<u8>>, Problem> {
    // The first bytes tell whether there is a header, that some files forget.
    let has_header = matches!(data, [a, b, ..] if a & 0x0f == 8 && (u16::from(*a) << 8 | u16::from(*b)) % 31 == 0);
    // The checksum at the end can be wrong.
    let raw = if has_header { &data[2..] } else { data };
    let tries: [Box<dyn Read>; 3] = [
        Box::new(ZlibDecoder::new(data)),
        Box::new(DeflateDecoder::new(data)),
        Box::new(DeflateDecoder::new(raw)),
    ];
    for decoder in tries {
        let mut content = Vec::new();
        let result = decoder.take(MAX_DATA as u64 + 1).read_to_end(&mut content);
        if content.len() > MAX_DATA {
            return Err(TOO_COMPLEX);
        }
        if result.is_ok() {
            return Ok(Some(content));
        }
    }
    Ok(None)
}

fn from_hex(data: &[u8]) -> Vec<u8> {
    let digits = data.iter().take_while(|byte| **byte != b'>');
    let digits: Vec<u8> = digits
        .filter_map(|byte| char::from(*byte).to_digit(16))
        .filter_map(|digit| u8::try_from(digit).ok())
        .collect();
    let byte = |pair: &[u8]| pair[0] << 4 | pair.get(1).copied().unwrap_or(0);
    digits.chunks(2).map(byte).collect()
}

fn from_ascii85(data: &[u8]) -> Vec<u8> {
    let mut content = Vec::with_capacity(data.len() / 5 * 4);
    let mut group = Vec::with_capacity(5);
    let flush = |group: &mut Vec<u8>, content: &mut Vec<u8>| {
        let count = group.len();
        if count > 1 {
            group.resize(5, 84);
            let value = group.iter().fold(0u32, |value, digit| {
                value.wrapping_mul(85).wrapping_add(u32::from(*digit))
            });
            content.extend_from_slice(&value.to_be_bytes()[..count - 1]);
        }
        group.clear();
    };
    for byte in data {
        match byte {
            b'!'..=b'u' => group.push(byte - b'!'),
            b'z' => {
                flush(&mut group, &mut content);
                content.extend_from_slice(&[0; 4]);
            }
            b'~' => break,
            _ => {}
        }
        if group.len() == 5 {
            flush(&mut group, &mut content);
        }
    }
    flush(&mut group, &mut content);
    content
}

/// Four bytes of `data`, as a number.
fn number_at(data: &[u8], at: usize) -> Option<u64> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u64::from(u32::from_be_bytes(bytes.try_into().ok()?)))
}

/// The size of a JPEG 2000 image is in its content only. All the places that look
/// like the start of one are checked.
fn check_jpeg2000(data: &[u8]) -> Result<(), Problem> {
    const START: &[u8] = &[0xff, 0x4f, 0xff, 0x51];

    for (at, _) in data
        .windows(4)
        .enumerate()
        .filter(|(_, bytes)| *bytes == START)
    {
        let width = number_at(data, at + 8).unwrap_or(0);
        let height = number_at(data, at + 12).unwrap_or(0);
        if width.saturating_mul(height) > MAX_PIXELS {
            return Err(TOO_COMPLEX);
        }
    }
    Ok(())
}

/// Checks the size of the page and of the parts of a JBIG2 image, which are also
/// in its content only.
fn check_jbig2(data: &[u8]) -> Result<(), Problem> {
    let mut at = 0;
    while let Some(segment) = Segment::read(data, at) {
        // A part whose end is not known would hide those after it.
        if segment.width.saturating_mul(segment.height) > MAX_PIXELS || segment.next.is_none() {
            return Err(TOO_COMPLEX);
        }
        at = segment.next.unwrap_or(data.len());
    }
    Ok(())
}

/// Part of a JBIG2 image.
struct Segment {
    /// Size in pixels, or zero if it draws nothing.
    width: u64,
    height: u64,
    /// Where the next part starts.
    next: Option<usize>,
}

impl Segment {
    fn read(data: &[u8], start: usize) -> Option<Self> {
        let number = number_at(data, start)?;
        let flags = *data.get(start + 4)?;
        let count = *data.get(start + 5)? >> 5;
        let (count, mut at) = if count == 7 {
            let count = usize::try_from(number_at(data, start + 5)? & 0x1fff_ffff).ok()?;
            (count, start + 9 + (count + 1).div_ceil(8))
        } else {
            (usize::from(count), start + 6)
        };
        at += count
            * match number {
                0..=256 => 1,
                257..=65536 => 2,
                _ => 4,
            };
        at += if flags & 0x40 == 0 { 1 } else { 4 };
        let length = number_at(data, at)?;
        at += 4;
        // Texts, half-tones, lines, corrections, and the page itself.
        let draws = matches!(flags & 0x3f, 4..=7 | 20..=23 | 36..=43 | 48);
        let size = |place| number_at(data, place).filter(|_| draws).unwrap_or(0);
        Some(Self {
            width: size(at),
            height: size(at + 4),
            next: (length != 0xffff_ffff).then(|| at + length as usize),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_of_a_pdf_are_read() {
        assert_eq!(from_hex(b"48 65 6C6c 6F7>00"), b"Hellop");
        assert_eq!(from_ascii85(b"87cURD]i,\"Ebo80~>zz"), b"Hello World!");
        assert_eq!(from_ascii85(b"z87cUR DZ"), b"\0\0\0\0Hello"[..9]);
        assert_eq!(from_ascii85(b"!"), b"");
    }

    #[test]
    fn a_content_too_large_is_not_read_to_the_end() {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        for _ in 0..=MAX_DATA >> 20 {
            std::io::Write::write_all(&mut encoder, &vec![0; 1 << 20]).unwrap();
        }
        let data = encoder.finish().unwrap();
        assert!(data.len() < 1_000_000);
        assert_eq!(inflate(&data), Err(TOO_COMPLEX));
        assert_eq!(inflate(b"\x78\x9cnot compressed"), Ok(None));
    }

    #[test]
    fn the_size_of_an_image_is_read_in_its_content() {
        let jpeg2000 = |width: u32, height: u32| {
            let mut data = b"any box \xff\x4f\xff\x51\0\x2f\0\0".to_vec();
            data.extend(width.to_be_bytes());
            data.extend(height.to_be_bytes());
            check_jpeg2000(&data)
        };
        assert_eq!(jpeg2000(4000, 3000), Ok(()));
        assert_eq!(jpeg2000(400_000, 3000), Err(TOO_COMPLEX));

        // A table, then the page or a part of it.
        let jbig2 = |kind: u8, width: u32, height: u32, length: u32| {
            let mut data = vec![0, 0, 0, 0, 53, 0, 1, 0, 0, 0, 2, 9, 9];
            data.extend([0, 0, 0, 1, kind, 0x20, 0, 1]);
            data.extend(length.to_be_bytes());
            data.extend(width.to_be_bytes());
            data.extend(height.to_be_bytes());
            check_jbig2(&data)
        };
        assert_eq!(jbig2(48, 5000, 7000, 8), Ok(()));
        assert_eq!(jbig2(48, 50_000, 7000, 8), Err(TOO_COMPLEX));
        assert_eq!(jbig2(38, 50_000, 7000, 8), Err(TOO_COMPLEX));
        assert_eq!(jbig2(53, 50_000, 7000, 8), Ok(()));
        assert_eq!(jbig2(38, 10, 10, u32::MAX), Err(TOO_COMPLEX));
        assert_eq!(jbig2(38, 10, 10, u32::MAX - 1), Ok(()));
    }
}
