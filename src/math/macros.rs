//! Commands that a document defines: `\newcommand` and the like.
//!
//! They are replaced before the formula is translated: what comes out is an
//! ordinary formula, with the limits of any other. As a small text could become a
//! huge formula, or never end, what the macros write is counted, in each formula and
//! in the whole document.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use super::latex::{
    can_define, command_arguments, is_command, is_definition, shown, tokens, Token, MAX_LENGTH,
};
use crate::meta::{Metadata, Value};

/// Macros that call each other, one inside the other.
const MAX_DEPTH: usize = 32;

/// What the macros of a formula can write, in bytes, before they are all replaced.
const MAX_WRITTEN: usize = 100_000;

/// The same for all the formulas of a document.
const MAX_WRITTEN_IN_DOCUMENT: usize = 1_000_000;

/// As in LaTeX.
const MAX_ARGUMENTS: usize = 9;

type Result<T> = std::result::Result<T, String>;

/// Macros known at one place of a document.
#[derive(Debug, Clone, Default)]
pub struct Macros(HashMap<String, Arc<Macro>>);

#[derive(Debug)]
struct Macro {
    arguments: usize,
    /// Value of the first argument, which is then written `[...]`.
    default: Option<Vec<Lexeme>>,
    body: Vec<Part>,
}

#[derive(Debug)]
enum Part {
    Text(Arc<str>),
    /// `#1`, counted from 0.
    Argument(usize),
}

/// Token as it is written.
#[derive(Debug, Clone)]
struct Lexeme {
    text: Arc<str>,
    /// Number of macros that it comes from.
    depth: usize,
}

impl Lexeme {
    fn new(text: impl Into<Arc<str>>, depth: usize) -> Self {
        let text = text.into();
        Self { text, depth }
    }

    fn is(&self, text: &str) -> bool {
        &*self.text == text
    }

    fn is_space(&self) -> bool {
        self.text.chars().all(char::is_whitespace)
    }

    /// Name of a command. A line break is not one.
    fn command(&self) -> Option<&str> {
        let name = self.text.strip_prefix('\\')?;
        (!name.starts_with('\\')).then(|| name.trim())
    }
}

fn lexemes(latex: &str) -> impl DoubleEndedIterator<Item = Lexeme> + '_ {
    let tokens = tokens(latex).into_iter();
    tokens.map(|(_, start, end)| match &latex[start..end] {
        // A backslash at the end is the one of a space.
        "\\" => Lexeme::new("\\ ", 0),
        text => Lexeme::new(text, 0),
    })
}

impl Macros {
    /// Macros of the `math` setting. Those that cannot be read are reported by the
    /// checks of the settings.
    pub fn read(meta: &Metadata) -> Self {
        let mut macros = Self::default();
        let Some(Value::Map(math)) = meta.get("math") else {
            return macros;
        };
        let found = math.iter().find(|(key, _)| key == "macros");
        let Some((_, Value::Map(found))) = found else {
            return macros;
        };
        for (name, body) in found {
            if let Value::Text(body) = body {
                if let Ok((name, body)) = setting(name, body) {
                    macros.0.insert(name, Arc::new(body));
                }
            }
        }
        macros
    }

    /// Replaces the macros of a formula. Its definitions are taken out, and count for
    /// the formulas that follow. `written` is what the macros of the document have
    /// written so far.
    pub fn expand<'l>(&mut self, latex: &'l str, written: &mut usize) -> Result<Cow<'l, str>> {
        // Too long: refused later.
        if latex.len() > MAX_LENGTH {
            return Ok(latex.into());
        }
        let concerned = |token: &Token| matches!(token, Token::Command(name) if is_definition(name) || self.0.contains_key(*name));
        if !tokens(latex).iter().any(|(token, ..)| concerned(token)) {
            return Ok(latex.into());
        }
        let mut expander = Expander {
            input: lexemes(latex).rev().collect(),
            macros: self,
            out: String::new(),
            after_name: false,
            levels: vec![Level::default()],
            left: MAX_WRITTEN,
            written,
        };
        expander.run()?;
        Ok(expander.out.into())
    }
}

/// Why an entry of the `macros` setting cannot be used, if so.
pub fn problem(name: &str, body: &str) -> Option<String> {
    setting(name, body).err()
}

/// Macro of the settings. Its arguments are those that it names.
fn setting(name: &str, body: &str) -> Result<(String, Macro)> {
    let name = name.trim();
    let name = name.strip_prefix('\\').unwrap_or(name);
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err("the name of a macro only has letters, without accents".to_string());
    }
    if !can_define(name) {
        return Err(format!("\\{} cannot be defined again", shown(name)));
    }
    if body.len() > MAX_LENGTH {
        return Err(format!("it has more than {MAX_LENGTH} characters"));
    }
    let body: Vec<Lexeme> = lexemes(body).collect();
    let mut depth = 0usize;
    for lexeme in &body {
        if lexeme.is("{") {
            depth += 1;
        } else if lexeme.is("}") {
            depth = depth.checked_sub(1).ok_or("unexpected }")?;
        }
    }
    if depth > 0 {
        return Err("missing }".to_string());
    }
    let mut arguments = 0;
    let mut rest = body.iter();
    while let Some(lexeme) = rest.next() {
        if lexeme.is("#") {
            let number = rest.next().and_then(|next| next.text.parse().ok());
            arguments = arguments.max(number.unwrap_or(0));
        }
    }
    let body = parts(name, body, arguments)?;
    let made = Macro {
        arguments,
        default: None,
        body,
    };
    Ok((name.to_string(), made))
}

/// Reads the body of a macro. `##` is a `#`.
fn parts(name: &str, body: Vec<Lexeme>, arguments: usize) -> Result<Vec<Part>> {
    let mut out = Vec::with_capacity(body.len());
    let mut body = body.into_iter().peekable();
    while let Some(lexeme) = body.next() {
        if !lexeme.is("#") {
            out.push(Part::Text(lexeme.text));
            continue;
        }
        if body.next_if(|next| next.is("#")).is_some() {
            out.push(Part::Text(lexeme.text));
            continue;
        }
        // Without arguments, it is the one of a color.
        if arguments == 0 {
            out.push(Part::Text(lexeme.text));
            continue;
        }
        let number = body.next().and_then(|next| next.text.parse().ok());
        match number {
            Some(number @ 1..=MAX_ARGUMENTS) if number <= arguments => {
                out.push(Part::Argument(number - 1));
            }
            Some(number) => {
                return Err(format!(
                    "\\{name} has {arguments} arguments, and no #{number}"
                ))
            }
            None => return Err(format!("a # alone in \\{name} is written ##")),
        }
    }
    Ok(out)
}

/// Group being read.
#[derive(Debug, Default)]
struct Level {
    /// Arguments that the command before still needs.
    needed: usize,
    /// The command before can take `[...]`.
    option: bool,
    /// Opened by `[`.
    bracket: bool,
}

struct Expander<'m> {
    /// What is left to read, the next one at the end.
    input: Vec<Lexeme>,
    macros: &'m mut Macros,
    out: String,
    /// The last thing written is a command: a letter would change its name.
    after_name: bool,
    levels: Vec<Level>,
    /// What the macros can still write.
    left: usize,
    written: &'m mut usize,
}

impl Expander<'_> {
    fn run(&mut self) -> Result<()> {
        while let Some(lexeme) = self.input.pop() {
            let Some(name) = lexeme.command() else {
                self.write(&lexeme)?;
                continue;
            };
            if is_definition(name) {
                self.define(name)?;
            } else if let Some(found) = self.macros.0.get(name).cloned() {
                self.replace(name, &found, lexeme.depth)?;
            } else {
                self.write(&lexeme)?;
            }
        }
        Ok(())
    }

    fn level(&mut self) -> &mut Level {
        self.levels.last_mut().expect("a formula is a level")
    }

    /// Writes what is not a macro.
    fn write(&mut self, lexeme: &Lexeme) -> Result<()> {
        if self.after_name && lexeme.text.starts_with(|c: char| c.is_ascii_alphabetic()) {
            self.out.push(' ');
        }
        self.out.push_str(&lexeme.text);
        if self.out.len() > MAX_LENGTH {
            return Err(format!(
                "with its macros replaced, it has more than {MAX_LENGTH} characters"
            ));
        }
        let command = lexeme.command();
        self.after_name =
            command.is_some_and(|name| name.ends_with(|c: char| c.is_ascii_alphabetic()));
        if lexeme.is_space() && command.is_none() {
            return Ok(());
        }
        let bracket = lexeme.is("[") && self.level().option;
        self.level().option = false;
        if bracket {
            self.levels.push(Level {
                bracket,
                ..Level::default()
            });
            return Ok(());
        }
        if lexeme.is("}") || lexeme.is("]") && self.level().bracket {
            if self.levels.len() > 1 {
                self.levels.pop();
            }
            return Ok(());
        }
        let level = self.level();
        level.needed = level.needed.saturating_sub(1);
        if lexeme.is("{") {
            self.levels.push(Level::default());
        } else if lexeme.is("^") || lexeme.is("_") {
            level.needed += 1;
        } else if let Some(name) = command {
            let (arguments, option) = command_arguments(name);
            level.needed += arguments;
            level.option = option;
        }
        Ok(())
    }

    /// Next element that is not a space, which stays to be read.
    fn peek(&mut self) -> Option<&Lexeme> {
        while self.input.last().is_some_and(Lexeme::is_space) {
            self.input.pop();
        }
        self.input.last()
    }

    /// Argument of a macro: a group without its braces, or one element.
    fn argument(&mut self, name: &str) -> Result<Vec<Lexeme>> {
        let missing = || format!("\\{} without its argument", shown(name));
        self.peek();
        let first = self.input.pop().ok_or_else(missing)?;
        if first.is("}") {
            return Err(missing());
        }
        if !first.is("{") {
            return Ok(vec![first]);
        }
        self.group("}")
    }

    /// `[...]`
    fn option(&mut self) -> Result<Option<Vec<Lexeme>>> {
        if !self.peek().is_some_and(|next| next.is("[")) {
            return Ok(None);
        }
        self.input.pop();
        self.group("]").map(Some)
    }

    /// Reads up to the end of a group, and consumes this end.
    fn group(&mut self, end: &str) -> Result<Vec<Lexeme>> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        while let Some(lexeme) = self.input.pop() {
            if depth == 0 && lexeme.is(end) {
                return Ok(out);
            }
            if lexeme.is("{") {
                depth += 1;
            } else if lexeme.is("}") {
                depth = depth.checked_sub(1).ok_or("unexpected }")?;
            }
            out.push(lexeme);
        }
        Err(format!("missing {end}"))
    }

    /// Puts what a macro stands for in its place.
    fn replace(&mut self, name: &str, found: &Macro, depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(format!(
                "\\{}: more than {MAX_DEPTH} macros inside each other, maybe one that calls \
                 itself",
                shown(name)
            ));
        }
        let mut arguments = Vec::with_capacity(found.arguments);
        if let Some(default) = &found.default {
            arguments.push(self.option()?.unwrap_or_else(|| default.clone()));
        }
        while arguments.len() < found.arguments {
            arguments.push(self.argument(name)?);
        }
        // Counted before it is made. A macro without a text counts too.
        let length = |lexemes: &Vec<Lexeme>| lexemes.iter().map(|l| l.text.len()).sum::<usize>();
        let lengths: Vec<usize> = arguments.iter().map(length).collect();
        let size = found.body.iter().map(|part| match part {
            Part::Text(text) => text.len(),
            // An empty argument takes time too.
            Part::Argument(at) => lengths[*at] + 1,
        });
        let size = size.sum::<usize>() + 1;
        self.left = self
            .left
            .checked_sub(size)
            .ok_or_else(|| format!("its macros write more than {MAX_WRITTEN} characters in all"))?;
        *self.written += size;
        if *self.written > MAX_WRITTEN_IN_DOCUMENT {
            // The next ones do not start again.
            *self.written = MAX_WRITTEN_IN_DOCUMENT;
            return Err(format!(
                "the macros of the document write more than {MAX_WRITTEN_IN_DOCUMENT} \
                 characters in all"
            ));
        }
        let mut body = Vec::with_capacity(size);
        for part in &found.body {
            match part {
                Part::Text(text) => body.push(Lexeme::new(text.clone(), depth + 1)),
                Part::Argument(at) => body.extend_from_slice(&arguments[*at]),
            }
        }
        // `x^\a` and `\frac\a\b` take all that the macro stands for.
        let braces = self.level().needed > 0 && body.len() != 1;
        if braces {
            self.input.push(Lexeme::new("}", depth + 1));
        }
        self.input.extend(body.into_iter().rev());
        if braces {
            self.input.push(Lexeme::new("{", depth + 1));
        }
        Ok(())
    }

    /// Reads a definition, after its command.
    fn define(&mut self, command: &str) -> Result<()> {
        let kind = command.trim_end_matches('*');
        let known = ["newcommand", "renewcommand", "providecommand"];
        let (name, made) = match kind {
            "def" | "gdef" => {
                let name = self.name(command)?;
                let arguments = self.parameters(&name)?;
                let body = parts(&name, self.argument(&name)?, arguments)?;
                let made = Macro {
                    arguments,
                    default: None,
                    body,
                };
                (name, made)
            }
            "DeclareMathOperator" => {
                let name = self.name(command)?;
                let mut body = parts(&name, self.argument(command)?, 0)?;
                let star = &command[kind.len()..];
                let start = [format!("\\operatorname{star}"), "{".to_string()];
                body.splice(0..0, start.map(|text| Part::Text(text.into())));
                body.push(Part::Text("}".into()));
                let made = Macro {
                    arguments: 0,
                    default: None,
                    body,
                };
                (name, made)
            }
            kind if known.contains(&kind) => {
                let name = self.name(command)?;
                let arguments = match self.option()? {
                    Some(count) => {
                        let count: String = count.iter().map(|l| &*l.text).collect();
                        let number = count.trim().parse().ok();
                        number.filter(|n| *n <= MAX_ARGUMENTS).ok_or_else(|| {
                            let count = shown(&count);
                            format!(
                                "\\{name} with [{count}] arguments: expected a number up to \
                                 {MAX_ARGUMENTS}"
                            )
                        })?
                    }
                    None => 0,
                };
                let default = if arguments > 0 { self.option()? } else { None };
                let body = parts(&name, self.argument(command)?, arguments)?;
                if kind == "providecommand"
                    && (is_command(&name) || self.macros.0.contains_key(&name))
                {
                    return Ok(());
                }
                let made = Macro {
                    arguments,
                    default,
                    body,
                };
                (name, made)
            }
            "newenvironment" | "renewenvironment" => {
                return Err(format!(
                    "\\{command} is not supported: only commands can be defined"
                ))
            }
            _ => return Err(format!("\\{command} is not supported: use \\newcommand")),
        };
        self.macros.0.insert(name, Arc::new(made));
        Ok(())
    }

    /// Name of the command that is defined, with or without braces.
    fn name(&mut self, command: &str) -> Result<String> {
        let mut found = self.argument(command)?;
        found.retain(|lexeme| !lexeme.is_space());
        let name = match found.as_slice() {
            [one] => one.command(),
            _ => None,
        };
        let name = name.ok_or_else(|| format!("\\{command} without the name of a command"))?;
        if can_define(name) {
            Ok(name.to_string())
        } else {
            Err(format!("\\{} cannot be defined again", shown(name)))
        }
    }

    /// `#1#2`, before the body of a `\def`. Returns their number.
    fn parameters(&mut self, name: &str) -> Result<usize> {
        let mut count = 0;
        loop {
            match self.peek() {
                Some(next) if next.is("{") => return Ok(count),
                Some(next) if next.is("#") => {}
                Some(_) => break,
                None => return Err(format!("\\{} without its body", shown(name))),
            }
            self.input.pop();
            count += 1;
            let next = self.input.pop();
            if count > MAX_ARGUMENTS || !next.is_some_and(|next| next.is(&count.to_string())) {
                break;
            }
        }
        Err(format!(
            "\\def of \\{}: only arguments such as #1#2 are supported, without a text between \
             them",
            shown(name)
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last formula, once those before are read.
    fn expand(formulas: &[&str]) -> Result<String> {
        let (mut macros, mut written) = (Macros::default(), 0);
        let mut last = Ok(String::new());
        for latex in formulas {
            last = macros.expand(latex, &mut written).map(Cow::into_owned);
        }
        last
    }

    #[test]
    fn macros_are_replaced() {
        for (latex, expected) in [
            (r"\newcommand{\R}{\mathbb{R}}x \in \R", r"x \in \mathbb{R}"),
            (r"\newcommand\R{\mathbb R}\R", r"\mathbb R"),
            (
                r"\renewcommand*{\vec}[1]{\mathbf{#1}}\vec v \vec{ab}",
                r"\mathbf{v} \mathbf{ab}",
            ),
            (
                r"\newcommand{\p}[2][n]{#1^{#2}}\p{2} \p[m]{3}",
                r"n^{2} m^{3}",
            ),
            (r"\def\a#1#2{#2#1}\a b{cd}", r"cdb"),
            (r"\def \a {x}\a y", r"x y"),
            (
                r"\providecommand{\a}{x}\providecommand{\a}{y}\providecommand{\alpha}{z}\a\alpha",
                r"x\alpha",
            ),
            (
                r"\DeclareMathOperator{\rk}{rank}\rk A",
                r"\operatorname{rank} A",
            ),
            (
                r"\DeclareMathOperator*{\am}{arg\,max}\am_x",
                r"\operatorname*{arg\,max}_x",
            ),
            // The name of a command does not take the letter that follows.
            (r"\def\a#1{\alpha#1}\a x\a1", r"\alpha x\alpha1"),
            // An argument is all that the macro stands for.
            (
                r"\def\a{ab}x^\a \frac\a\a \sqrt[\a]\a \a^2",
                r"x^{ab} \frac{ab}{ab} \sqrt[ab]{ab} ab^2",
            ),
            (r"\def\a{b}x^\a \hat\a", r"x^b \hat b"),
            (
                r"\def\be{\begin{aligned}}\def\ee{\end{aligned}}\be a\ee",
                r"\begin{aligned} a\end{aligned}",
            ),
            (r"\def\c{\color{#1f5fa8}}\c x", r"\color{#1f5fa8} x"),
            (
                r"\def\c#1{\textcolor{##1f5fa8}{#1}}\c x",
                r"\textcolor{#1f5fa8}{x}",
            ),
            (r"\def\m#1{\newcommand{#1}[1]{<##1>}}\m\a \a b", r" <b>"),
            (r"% \newcommand{\a}{b}", r"% \newcommand{\a}{b}"),
        ] {
            assert_eq!(expand(&[latex]).as_deref(), Ok(expected), "{latex}");
        }
        let formulas = [
            r"\newcommand{\a}{x}",
            r"\a",
            r"\renewcommand{\a}{y}\foo",
            r"\a",
        ];
        assert_eq!(expand(&formulas[..1]).unwrap(), "");
        assert_eq!(expand(&formulas[..2]).unwrap(), "x");
        assert_eq!(expand(&formulas).unwrap(), "y");
    }

    #[test]
    fn wrong_definitions_say_why() {
        for (latex, why) in [
            (r"\newcommand", r"\newcommand without its argument"),
            (r"\newcommand{\a}", r"\newcommand without its argument"),
            (r"\newcommand{a}{b}", r"\newcommand without the name of a command"),
            (r"\newcommand{\a}{b", r"missing }"),
            (r"\newcommand{\a}[1{b}", r"missing ]"),
            (r"\newcommand{\a}[10]{b}", r"\a with [10] arguments: expected a number up to 9"),
            (r"\newcommand{\a}[1]{#2}", r"\a has 1 arguments, and no #2"),
            (r"\newcommand{\a}[1]{#x}", r"a # alone in \a is written ##"),
            (r"\newcommand{\begin}{b}", r"\begin cannot be defined again"),
            (r"\def\end{b}", r"\end cannot be defined again"),
            (r"\def\{{b}", r"\{ cannot be defined again"),
            (r"\def\a", r"\a without its body"),
            (r"\def\a[#1]{b}", "\\def of \\a: only arguments such as #1#2 are supported, without a text between them"),
            (r"\def\a#2{b}", "\\def of \\a: only arguments such as #1#2 are supported, without a text between them"),
            (r"\newcommand{\a}[1]{#1}\a", r"\a without its argument"),
            (r"\newcommand{\a}[1]{#1}{\a}", r"\a without its argument"),
            (r"\let\a\b", r"\let is not supported: use \newcommand"),
            (r"\newenvironment{a}{b}{c}", r"\newenvironment is not supported: only commands can be defined"),
        ] {
            assert_eq!(expand(&[latex]).unwrap_err(), why, "{latex}");
        }
    }

    #[test]
    fn macros_cannot_explode() {
        let start = std::time::Instant::now();
        let itself = r"\a: more than 32 macros inside each other, maybe one that calls itself";
        for latex in [r"\def\a{\a}\a", r"\def\a{\a\a}\a", r"\def\a{x^\a}\a"] {
            assert_eq!(expand(&[latex]).unwrap_err(), itself, "{latex}");
        }
        for unit in ["x", "", "{}", r"\alpha"] {
            let mut latex = format!(r"\def\a{{{unit}}}");
            for (from, to) in ('a'..'l').zip('b'..='l') {
                let ten = format!(r"\{from}").repeat(10);
                latex.push_str(&format!(r"\def\{to}{{{ten}}}"));
            }
            let why = expand(&[&format!(r"{latex}\l")]).unwrap_err();
            assert!(why.contains(" macros "), "{why}");
        }
        // Arguments that double.
        let latex = format!(
            r"\def\a#1{{#1#1#1#1}}{}x{}",
            r"\a{".repeat(30),
            "}".repeat(30)
        );
        expand(&[&latex]).unwrap_err();
        let many = format!(
            r"\def\a#1{{{}}}\a{{{}}}",
            "#1".repeat(4000),
            "x".repeat(1900)
        );
        let many: Vec<&str> = std::iter::repeat_n(many.as_str(), 100).collect();
        expand(&many).unwrap_err();
        // The whole document.
        let mut formulas = vec![r"\def\a#1{#1#1#1#1#1#1#1#1#1#1}"];
        formulas.extend([r"\a{\a{\a{xx}}}"; 1000]);
        let why = expand(&formulas).unwrap_err();
        assert!(why.starts_with("the macros of the document"), "{why}");
        assert_eq!(expand(&[r"\def\a{b}", "x"]).unwrap(), "x");
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }

    #[test]
    fn macros_of_the_settings() {
        for (name, body, why) in [
            ("R", r"\mathbb{R}", None),
            (r"\norm", r"\lVert#1\rVert", None),
            ("R", r"\mathbb{R", Some("missing }")),
            ("R", "a}", Some("unexpected }")),
            ("R", "#2 #x", Some(r"a # alone in \R is written ##")),
            (
                "R2",
                "x",
                Some("the name of a macro only has letters, without accents"),
            ),
            ("begin", "x", Some(r"\begin cannot be defined again")),
        ] {
            assert_eq!(problem(name, body).as_deref(), why, "{name}: {body}");
        }
    }
}
