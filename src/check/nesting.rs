//! Depth of the objects of a PDF file.

/// Lists and dictionaries inside each other. Real files stay below 20, and the
/// smallest stack has enough room for these.
const MAX_DEPTH: u32 = 256;

/// Whether a list or a dictionary somewhere in `data` holds too many others inside
/// each other: the library reads them with functions that call themselves.
///
/// The library can start anywhere, even in the middle of a text or of an image. So
/// all the starts are followed together: for each way to read the current byte, only
/// the deepest one is kept.
pub(crate) fn is_deep(data: &[u8]) -> bool {
    has_depth(data, MAX_DEPTH, true)
}

/// The same for a whole file. A list alone only counts after the number of an object:
/// the points of an image can look like many lists.
pub(super) fn is_deep_file(data: &[u8]) -> bool {
    has_depth(data, MAX_DEPTH, false)
}

/// The same for an image, when a file could use it as a drawing too: a large area
/// can have the color that looks like lists, and there is much more stack there.
pub(crate) fn is_deep_image(data: &[u8]) -> bool {
    has_depth(data, 50_000, true)
}

fn has_depth(data: &[u8], max: u32, anywhere: bool) -> bool {
    // Only spaces and comments since the number of an object.
    let mut follows = anywhere;
    // Outside of the texts and comments.
    let mut depth = 0u32;
    // In a comment.
    let mut comment = None;
    // Before each text that is open: texts can hold other parentheses.
    let mut texts: Vec<u32> = Vec::new();
    let mut escaped = false;
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        let is_escaped = escaped;
        escaped = byte == b'\\' && !is_escaped;
        match byte {
            b'[' if depth > 0 || follows => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'<' if data.get(at + 1) == Some(&b'<') => {
                depth += 1;
                at += 1;
            }
            b'>' if data.get(at + 1) == Some(&b'>') => {
                depth = depth.saturating_sub(1);
                at += 1;
            }
            b'(' => {
                match texts.last_mut() {
                    // Part of the text for some, start of a text for the others.
                    Some(open) if is_escaped => *open = depth.max(*open),
                    _ => texts.push(depth),
                }
                depth = 0;
            }
            b')' if is_escaped => depth = 0,
            b')' => depth = texts.pop().unwrap_or(0),
            b'%' => {
                comment = comment.max(Some(depth));
                depth = 0;
            }
            b'\n' | b'\r' => depth = depth.max(comment.take().unwrap_or(0)),
            // The library reads no object that has them.
            b'{' | b'}' => depth = 0,
            _ => {}
        }
        if !anywhere {
            follows = data[..=at].ends_with(b"obj")
                || follows
                    && (comment.is_some()
                        || matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' '));
        }
        if depth > max {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_lists_count() {
        let many = |text: &str| is_deep(text.repeat(1000).as_bytes());
        for text in [
            "[", "<<", "<</A ", "[(])", "[(\\)])", "[%]\n", "(]) [", "[(()])", "[%(\n",
        ] {
            assert!(many(text), "{text}");
        }
        for text in [
            "[]",
            "<< /A [ << >> ] >>",
            "[(]",
            "[}",
            "([)",
            "%[\n",
            "[ (a) ]",
        ] {
            assert!(!many(text), "{text}");
        }
        // From the middle of a text.
        assert!(is_deep(format!("({}", "[".repeat(300)).as_bytes()));
        assert!(!is_deep("[".repeat(256).as_bytes()));
        // The points of an image.
        let lists = "[".repeat(300);
        assert!(!is_deep_file(format!("1 0 obj 5 {lists}").as_bytes()));
        for start in ["1 0 obj", "1 0 obj %a\n ", "<</A"] {
            assert!(
                is_deep_file(format!("{start}{lists}").as_bytes()),
                "{start}"
            );
        }
    }
}
