//! LaTeX formulas.

use crate::escape::escape_text;
use crate::meta::{Metadata, Value};
use crate::settings::{self, Kind};

mod latex;
mod macros;

pub use latex::{convert, is_blank, Formula};
pub use macros::{problem as macro_problem, Macros};

/// What the `math` setting accepts: `true`, `false` or the look of the formulas.
pub const KIND: Kind = Kind::OrFlag(&Kind::Group(&[
    ("font", Kind::Fonts),
    ("size", Kind::Size),
    ("color", Kind::Color),
    ("align", Kind::Align),
    ("numbering", Kind::Numbering),
    ("macros", Kind::Macros),
]));

/// Whether `$...$` is a formula.
pub fn is_enabled(meta: &Metadata) -> bool {
    !settings::is_false(meta.get("math"))
}

/// Typst code that the formulas need, before the template.
pub fn head(meta: &Metadata) -> String {
    if !is_enabled(meta) {
        return String::new();
    }
    // The macros are read before Typst.
    let set = |(key, value): &(String, Value)| *value != Value::Null && key != "macros";
    let look = match meta.get("math") {
        Some(Value::Map(look)) => look.iter().filter(|entry| set(entry)).cloned().collect(),
        _ => Vec::new(),
    };
    let look = Metadata(look).to_typst(&mut |text| escape_text(text));
    format!(
        "#import \"/@benzaiten/math.typ\": formulas\n\
         #let (benzaiten-math, benzaiten-math-rules) = formulas({look})\n\
         #show: benzaiten-math-rules\n"
    )
}
