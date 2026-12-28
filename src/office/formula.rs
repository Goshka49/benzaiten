//! Formulas of the office documents, written on one line of text: headers and
//! covers are not places for more.

use roxmltree::Node;

use super::xml::{attr, child, path};

/// Longest formula, in bytes.
const MAX_FORMULA: usize = 2000;

/// Text of a formula of Word (OMML) or of LibreOffice (MathML), and whether its
/// layout was changed to stay on one line.
pub fn text(node: Node) -> (String, bool) {
    let mut line = Line::default();
    line.all(node);
    let words: Vec<&str> = line.out.split_whitespace().collect();
    (words.join(" "), line.changed)
}

#[derive(Default)]
struct Line {
    out: String,
    changed: bool,
}

/// Parts of an element, without its properties.
fn parts<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children()
        .filter(|n| n.is_element() && !n.tag_name().name().ends_with("Pr"))
}

impl Line {
    fn push(&mut self, text: &str) {
        if self.out.len() + text.len() <= MAX_FORMULA {
            self.out.push_str(text);
        }
    }

    fn all(&mut self, node: Node) {
        parts(node).for_each(|n| self.one(n));
    }

    /// Text of a part alone.
    fn piece(&mut self, node: Option<Node>, all: bool) -> String {
        let Some(node) = node else {
            return String::new();
        };
        let start = self.out.len();
        if all {
            self.all(node);
        } else {
            self.one(node);
        }
        self.out.split_off(start).trim().to_string()
    }

    /// A part, in parentheses when it holds more than one name or number.
    fn group(&mut self, text: &str) {
        let simple = text.chars().all(|c| c.is_alphanumeric() || c == '.');
        if simple || (text.starts_with('(') && text.ends_with(')')) {
            self.push(text);
        } else {
            self.push(&format!("({text})"));
        }
    }

    fn fraction(&mut self, over: &str, under: &str) {
        self.changed = true;
        self.group(over);
        self.push("/");
        self.group(under);
    }

    fn scripts(&mut self, sub: &str, sup: &str) {
        for (text, small, sign) in [(sub, SUBS, "_"), (sup, SUPS, "^")] {
            if text.is_empty() {
                continue;
            }
            let small: Option<String> = text
                .chars()
                .map(|c| small.chars().nth(PLAIN.find(c)?))
                .collect();
            if let Some(small) = small {
                self.push(&small);
            } else {
                self.changed = true;
                self.push(sign);
                self.group(text);
            }
        }
    }

    fn root(&mut self, degree: &str, inside: &str) {
        self.changed = true;
        self.scripts("", degree);
        self.push("√");
        self.group(inside);
    }

    fn one(&mut self, node: Node) {
        let name = node.tag_name().name();
        let own: Vec<Node> = parts(node).take(4).collect();
        let value = |keys: [&str; 2], usual: &str| {
            let text = path(node, &keys).map(|n| attr(n, "val").unwrap_or(""));
            text.unwrap_or(usual).to_string()
        };
        match name {
            // The text of both formats.
            "t" | "mi" | "mn" | "mtext" => self.push(node.text().unwrap_or("")),
            "mo" => {
                let sign = node.text().unwrap_or("").trim();
                let wide = matches!(sign, "=" | "+" | "−" | "<" | ">" | "≤" | "≥" | "≈" | "→");
                self.push(&if wide {
                    format!(" {sign} ")
                } else {
                    sign.to_string()
                });
            }
            "mspace" => self.push(" "),
            "annotation" | "annotation-xml" => {}

            "f" => {
                let over = self.piece(child(node, "num"), true);
                let under = self.piece(child(node, "den"), true);
                self.fraction(&over, &under);
            }
            "sSup" | "sSub" | "sSubSup" | "sPre" => {
                let base = self.piece(child(node, "e"), true);
                let sub = self.piece(child(node, "sub"), true);
                let sup = self.piece(child(node, "sup"), true);
                self.group(&base);
                self.scripts(&sub, &sup);
            }
            "rad" => {
                let degree = self.piece(child(node, "deg"), true);
                let inside = self.piece(child(node, "e"), true);
                self.root(&degree, &inside);
            }
            "nary" => {
                self.push(&value(["naryPr", "chr"], "∫"));
                let sub = self.piece(child(node, "sub"), true);
                let sup = self.piece(child(node, "sup"), true);
                self.scripts(&sub, &sup);
                self.push(" ");
                let inside = self.piece(child(node, "e"), true);
                self.push(&inside);
            }
            "d" => {
                self.push(&value(["dPr", "begChr"], "("));
                let between = value(["dPr", "sepChr"], "|");
                for (i, part) in parts(node).enumerate() {
                    if i > 0 {
                        self.push(&between);
                    }
                    self.all(part);
                }
                self.push(&value(["dPr", "endChr"], ")"));
            }
            "func" => {
                let name = self.piece(child(node, "fName"), true);
                let inside = self.piece(child(node, "e"), true);
                self.push(&format!("{name} "));
                self.group(&inside);
            }
            "limLow" | "limUpp" => {
                let base = self.piece(child(node, "e"), true);
                let limit = self.piece(child(node, "lim"), true);
                self.push(&base);
                let (sub, sup) = if name == "limLow" {
                    (limit.as_str(), "")
                } else {
                    ("", limit.as_str())
                };
                self.scripts(sub, sup);
                self.push(" ");
            }
            // Rows of a table or of equations.
            "m" | "eqArr" | "mtable" => {
                self.changed = true;
                for (i, row) in parts(node).enumerate() {
                    if i > 0 {
                        self.push("; ");
                    }
                    self.one(row);
                }
            }
            "mr" | "mtr" => {
                for (i, cell) in parts(node).enumerate() {
                    if i > 0 {
                        self.push(", ");
                    }
                    self.all(cell);
                }
            }

            "mfrac" if own.len() == 2 => {
                let over = self.piece(Some(own[0]), false);
                let under = self.piece(Some(own[1]), false);
                self.fraction(&over, &under);
            }
            "msup" | "mover" | "msub" | "munder" | "msubsup" | "munderover" if own.len() > 1 => {
                let base = self.piece(Some(own[0]), false);
                let first = self.piece(Some(own[1]), false);
                let other = self.piece(own.get(2).copied(), false);
                self.group(&base);
                if matches!(name, "msup" | "mover") {
                    self.scripts("", &first);
                } else {
                    self.scripts(&first, &other);
                }
            }
            "msqrt" => {
                let inside = self.piece(Some(node), true);
                self.root("", &inside);
            }
            "mroot" if own.len() == 2 => {
                let inside = self.piece(Some(own[0]), false);
                let degree = self.piece(Some(own[1]), false);
                self.root(&degree, &inside);
            }
            "mfenced" => {
                self.push(attr(node, "open").unwrap_or("("));
                for (i, part) in parts(node).enumerate() {
                    if i > 0 {
                        self.push(", ");
                    }
                    self.one(part);
                }
                self.push(attr(node, "close").unwrap_or(")"));
            }
            _ => self.all(node),
        }
    }
}

const PLAIN: Plain = Plain("0123456789+-=()n");
const SUPS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿ";
const SUBS: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₙ";

struct Plain(&'static str);

impl Plain {
    /// Place of a character that has a small form.
    fn find(&self, c: char) -> Option<usize> {
        let c = if c == '−' { '-' } else { c };
        self.0.chars().position(|own| own == c)
    }
}

/// Number of a note, above the line.
pub fn raised(number: usize) -> String {
    let digits = number.to_string();
    let small = |c: char| SUPS.chars().nth(PLAIN.find(c)?);
    digits.chars().filter_map(small).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_fit_on_one_line() {
        for (xml, expected) in [
            ("<r><t>a+b</t></r>", "a+b"),
            (
                "<f><fPr/><num><r><t>a+b</t></r></num><den><r><t>2</t></r></den></f>",
                "(a+b)/2",
            ),
            ("<sSup><e><r><t>x</t></r></e><sup><r><t>2</t></r></sup></sSup>", "x²"),
            ("<sSub><e><r><t>x</t></r></e><sub><r><t>ab</t></r></sub></sSub>", "x_ab"),
            ("<rad><deg/><e><r><t>x+1</t></r></e></rad>", "√(x+1)"),
            (
                "<nary><naryPr><chr val='∑'/></naryPr><sub><r><t>i=1</t></r></sub><sup><r><t>n</t></r></sup>\
                 <e><r><t>i</t></r></e></nary>",
                "∑_(i=1)ⁿ i",
            ),
            ("<d><dPr><begChr val='['/><endChr val=''/></dPr><e><r><t>x</t></r></e></d>", "[x"),
            ("<m><mr><e><r><t>1</t></r></e><e><r><t>2</t></r></e></mr><mr><e><r><t>3</t></r></e></mr></m>", "1, 2; 3"),
            (
                "<mrow><mi>E</mi><mo>=</mo><msup><mi>c</mi><mn>2</mn></msup></mrow>",
                "E = c²",
            ),
            ("<mfrac><mi>a</mi><mrow><mi>b</mi><mo>+</mo><mn>1</mn></mrow></mfrac>", "a/(b + 1)"),
            ("<msqrt><mi>a</mi><mi>b</mi></msqrt>", "√ab"),
            ("<semantics><mi>x</mi><annotation>x over 1</annotation></semantics>", "x"),
        ] {
            let xml = format!("<a>{xml}</a>");
            let doc = roxmltree::Document::parse(&xml).unwrap();
            assert_eq!(text(doc.root_element()).0, expected, "{xml}");
        }
        assert_eq!(raised(12), "¹²");
    }
}
