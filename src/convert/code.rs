//! Code, in the text and in blocks.

use super::*;

impl<'e> TypstWriter<'_, 'e> {
    /// Inline raw text. Two backticks are an empty text in Typst, and after
    /// three the first word is a language: code that holds a backtick is given
    /// as a string.
    pub(super) fn raw_inline(&mut self, code: &str) {
        let code = code.replace(is_newline, " ");
        if let Some(length) = self.cut {
            let parts: Vec<String> = cut_words(&code, length, |_| CODE_WIDTH)
                .map(raw_call)
                .collect();
            self.out.push_str(&parts.join("#benzaiten-gap;"));
            return;
        }
        self.out
            .push_str(&if code.is_empty() || code.contains('`') {
                raw_call(&code)
            } else {
                format!("`{code}`")
            });
    }

    /// Raw code block, with an optional language.
    pub(super) fn code_block(&mut self, it: &mut Events<'e>, info: &str) {
        let code = code_text(it);
        self.write_code(&code, info);
    }

    pub(super) fn write_code(&mut self, code: &str, info: &str) {
        // Typst knows more line breaks than Markdown.
        let code = code.replace("\r\n", "\n").replace(is_newline, "\n");
        let lang = sanitize_lang(info);
        let fence = fence_for(&code, 3);
        let newline = if code.ends_with('\n') { "" } else { "\n" };
        let markup = format!("{fence}{lang}\n{code}{newline}{fence}");
        let pattern: Vec<String> = code.lines().map(line_pattern).collect();
        // The number of characters is not the width of these lines.
        let longest = if code.contains(|c| c == '\t' || is_wide(c)) {
            let longest = (0..)
                .zip(code.lines())
                .max_by_key(|(_, line)| code_width(line));
            let longest = longest.map_or("", |(at, _): (usize, _)| &pattern[at]);
            format!(", longest: \"{longest}\"")
        } else {
            String::new()
        };
        let layout = self.measure(format!(
            "code-probe(raw(block: true, \"{}\"){longest})",
            pattern.join("\\n")
        ));
        self.orient(layout.wide);
        self.sep();
        self.out.push_str(&markup);
        self.pending_sep = true;
    }
}

/// Line of a probe, in a Typst string: as long as a line of code, but with spaces
/// everywhere so that it wraps if it is too long. Typst knows the width of the tabs, and a
/// line can end after any wide character.
fn line_pattern(line: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in line.chars() {
        if c == '\t' {
            out.push_str("\\t");
        } else if is_wide(c) {
            // The font depends on the script, and the system can miss one of them.
            out.push(match c {
                _ if c.is_alphabetic() => c,
                '\u{1f300}'..='\u{1faff}' => '😀',
                _ => '中',
            });
        } else {
            out.push(if space { ' ' } else { 'x' });
            space = !space;
            continue;
        }
        space = false;
    }
    out.truncate(out.trim_end().len());
    out
}

/// Width of a line of code in the default style, in tenths of a letter.
fn code_width(line: &str) -> usize {
    /// Distance between the tab stops, in letters.
    const TAB: usize = 2;
    let (mut column, mut wide) = (0, 0);
    for c in line.chars() {
        column += if c == '\t' { TAB - column % TAB } else { 1 };
        wide += usize::from(is_wide(c));
    }
    // A wide character takes 1em, and a letter 0.6em.
    10 * column + 7 * wide
}

/// Whether a character is wider than a letter in the fonts of the code: those of
/// Chinese, Japanese and Korean, and most emoji.
fn is_wide(c: char) -> bool {
    matches!(
        c,
        '\u{1100}'..='\u{115f}'
            | '\u{2e80}'..='\u{303e}'
            | '\u{3041}'..='\u{a4cf}'
            | '\u{a960}'..='\u{a97c}'
            | '\u{ac00}'..='\u{d7a3}'
            | '\u{f900}'..='\u{faff}'
            | '\u{fe30}'..='\u{fe6f}'
            | '\u{ff01}'..='\u{ff60}'
            | '\u{ffe0}'..='\u{ffe6}'
            | '\u{1f300}'..='\u{1f64f}'
            | '\u{1f680}'..='\u{1f6ff}'
            | '\u{1f900}'..='\u{1faff}'
            | '\u{20000}'..='\u{3fffd}'
    )
}

/// Text of a code block. Consumes up to its end.
pub(super) fn code_text(it: &mut Events) -> String {
    it.take_content()
        .iter()
        .filter_map(|(event, _)| match event {
            Event::Text(text) => Some(&**text),
            _ => None,
        })
        .collect()
}

/// Raw text given as a string. The semicolon ends the call: what follows is not
/// code.
pub(super) fn raw_call(code: &str) -> String {
    format!("#raw(\"{}\");", escape_string(code))
}

/// Raw delimiter (backticks) longer than any run in the content.
pub(super) fn fence_for(content: &str, min: usize) -> String {
    let mut max_run = 0;
    let mut run = 0;
    for ch in content.chars() {
        if ch == '`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    let n = (max_run + 1).max(min).max(1); // at least `min` backticks
    "`".repeat(n)
}

/// Plain language name, `[A-Za-z][A-Za-z0-9-]*`, that starts the info string:
/// `rust` for `rust,ignore` or `{.rust}`. Typst would add any other to the code.
pub(super) fn sanitize_lang(info: &str) -> String {
    let name = info.trim_start_matches(['{', '.', ' ']);
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return String::new();
    }
    name.chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}
