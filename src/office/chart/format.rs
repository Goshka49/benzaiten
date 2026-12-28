//! Numbers and dates written as a format code of Excel asks.

/// Decimal sign, then the one between the thousands.
type Signs = (char, char);

/// Signs of a language. A narrow space between the thousands is not in all the
/// fonts.
pub fn signs(lang: &str) -> Signs {
    match lang.split('-').next().unwrap_or("") {
        "fr" | "cs" | "sk" | "pl" | "ru" | "uk" | "sv" | "nb" | "nn" | "no" | "fi" | "bg"
        | "hu" => (',', '\u{a0}'),
        "de" | "es" | "it" | "pt" | "nl" | "da" | "tr" | "el" | "ro" | "id" | "hr" | "sl" => {
            (',', '.')
        }
        _ => ('.', ','),
    }
}

/// Text of a value. `code` is a format of Excel, such as `#,##0.0 "km"`.
pub fn number(value: f64, code: &str, signs: Signs) -> String {
    // Positive; negative; zero.
    let mut sections = split(code);
    let mut value = value;
    let mut signed = value < 0.0;
    let section = match sections.len() {
        0 => String::new(),
        1 => sections.swap_remove(0),
        n => {
            let index = match value {
                v if v < 0.0 => 1,
                0.0 if n > 2 => 2,
                _ => 0,
            };
            signed &= index != 1;
            let section = sections.swap_remove(index);
            // `0;-0;;`: the zeros are not shown.
            if section.is_empty() {
                return section;
            }
            section
        }
    };
    value = value.abs();
    if let Some(date) = date(value, &section) {
        return date;
    }
    let (mut before, mut after) = (String::new(), String::new());
    let mut digits = String::new();
    let mut chars = section.chars().peekable();
    while let Some(c) = chars.next() {
        let place = if digits.is_empty() {
            &mut before
        } else {
            &mut after
        };
        match c {
            '0' | '#' | '?' | '.' | ',' => digits.push(c),
            'E' if matches!(chars.peek(), Some('+' | '-')) => {
                // Exponents are written for the large numbers anyway.
                while chars.next_if(|c| matches!(c, '+' | '-' | '0')).is_some() {}
            }
            '"' => place.extend(chars.by_ref().take_while(|c| *c != '"')),
            '\\' => place.extend(chars.next()),
            // The space as wide as the next character.
            '_' => drop(chars.next()),
            '*' => drop(chars.next()),
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                // `[$€-407]`: a currency. The others are colors and conditions.
                if let Some(currency) = inside.strip_prefix('$') {
                    place.push_str(currency.split('-').next().unwrap_or(""));
                }
            }
            c => place.push(c),
        }
    }
    let is_text = digits.is_empty() && section.contains('"') && !before.is_empty();
    if is_text && !section.contains('@') {
        return before.trim().to_string();
    }
    let general = section.trim().is_empty() || section.to_lowercase().contains("general");
    if general || (digits.is_empty() && !section.contains('@')) {
        let text = grouped(value, None, false, signs);
        return format!("{}{text}", if signed { "-" } else { "" });
    }
    if before.contains('%') || after.contains('%') {
        value *= 100.0;
    }
    let decimals = digits.split_once('.').map_or(0, |(_, d)| {
        d.chars().filter(|c| matches!(c, '0' | '#' | '?')).count()
    });
    let whole = digits.split('.').next().unwrap_or("");
    let thousands = whole.trim_end_matches(',').contains(',');
    // Each comma at the end divides by a thousand.
    let last = digits.trim_end_matches(',');
    for _ in 0..(digits.len() - last.len()).min(4) {
        value /= 1000.0;
    }
    let text = grouped(value, Some(decimals.min(10)), thousands, signs);
    let zero = !text.contains(|c: char| ('1'..='9').contains(&c));
    let sign = if signed && !zero { "-" } else { "" };
    format!("{sign}{before}{text}{after}").trim().to_string()
}

/// Sections of a format, up to three.
fn split(code: &str) -> Vec<String> {
    let mut sections = vec![String::new()];
    let (mut quoted, mut escaped) = (false, false);
    for c in code.chars().take(200) {
        if c == ';' && !quoted && !escaped {
            sections.push(String::new());
            continue;
        }
        escaped = c == '\\' && !escaped;
        quoted ^= c == '"';
        if let Some(last) = sections.last_mut() {
            last.push(c);
        }
    }
    sections.truncate(3);
    sections
}

/// Positive number, with all its decimals unless their count is given.
fn grouped(value: f64, decimals: Option<usize>, thousands: bool, signs: Signs) -> String {
    let text = match decimals {
        // Halves are rounded up, as in Excel.
        Some(count) if value < 1e15 => format!("{:.count$}", value * (1.0 + 1e-14)),
        None if value == 0.0 || (1e-5..1e15).contains(&value) => {
            let text = format!("{value:.9}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            text.to_string()
        }
        _ => format!("{value:.2e}").replace('e', "E+").replace("+-", "-"),
    };
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if thousands && i > 0 && (whole.len() - i) % 3 == 0 && !whole.contains('E') {
            out.push(signs.1);
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out.push(signs.0);
        out.push_str(rest);
    }
    out
}

/// Date of a number of days since 1900, when the format is one of dates.
fn date(days: f64, code: &str) -> Option<String> {
    let mut out = String::new();
    let mut found = false;
    let lower = code.to_lowercase();
    if lower.contains("general") || lower.contains(['#', '0', '?']) || days > 3_000_000.0 {
        return None;
    }
    let (year, month, day) = civil(days as i64 - 25_569);
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            'y' | 'm' | 'd' => {
                let mut count = 1;
                while chars.next_if_eq(&c).is_some() {
                    count += 1;
                }
                found = true;
                out.push_str(&match (c, count) {
                    ('y', 1 | 2) => format!("{:02}", year.rem_euclid(100)),
                    ('y', _) => format!("{year:04}"),
                    ('m', 1) => month.to_string(),
                    ('d', 1) => day.to_string(),
                    // The names of the months and days depend on the language.
                    ('m', _) => format!("{month:02}"),
                    _ => format!("{day:02}"),
                });
            }
            '[' => chars.by_ref().take_while(|c| *c != ']').for_each(drop),
            '"' => out.extend(chars.by_ref().take_while(|c| *c != '"')),
            '\\' => out.extend(chars.next()),
            '/' | '-' | '.' | ' ' | ',' => out.push(c),
            // Hours, or a text.
            _ => return None,
        }
    }
    found.then(|| out.trim().to_string())
}

/// Year, month and day of a number of days since 1970.
fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_follow_their_format() {
        for (value, code, expected) in [
            (1234.5, "General", "1234.5"),
            (0.1 + 0.2, "", "0.3"),
            (1234.5, "#,##0", "1,235"),
            (-1234567.0, "#,##0.00", "-1,234,567.00"),
            (0.256, "0%", "26%"),
            (0.256, "0.0%", "25.6%"),
            (12.0, "0 \"km; h\"", "12 km; h"),
            (12.0, "[$€-407] #,##0", "€ 12"),
            (-5.0, "0;(0)", "(5)"),
            (0.0, "0;-0;\"none\"", "none"),
            (0.0, "0;-0;", ""),
            (2_500_000.0, "0.0,,\"M\"", "2.5M"),
            (46023.0, "yyyy-mm-dd", "2026-01-01"),
            (46023.0, "d/m/yy", "1/1/26"),
            (-0.001, "0.0", "0.0"),
            (3e20, "General", "3.00E+20"),
            (7.0, "\u{1f600}\\", "7"),
        ] {
            assert_eq!(number(value, code, ('.', ',')), expected, "{code}");
        }
        assert_eq!(number(1234.5, "#,##0.0", signs("de-DE")), "1.234,5");
        assert_eq!(number(1234.5, "#,##0.0", signs("fr")), "1\u{a0}234,5");
    }
}
