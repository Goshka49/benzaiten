# Formulas

Formulas are written in LaTeX, as on GitHub.

- [In the text and on their own line](#in-the-text-and-on-their-own-line)
- [What is a formula and what is a price](#what-is-a-formula-and-what-is-a-price)
- [What can be written](#what-can-be-written)
- [Your own commands](#your-own-commands)
- [Numbers and references](#numbers-and-references)
- [Settings](#settings)
- [Wrong formulas](#wrong-formulas)
- [Limits](#limits)

## In the text and on their own line

````markdown
Einstein wrote $E = mc^2$.

$$\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}$$

```math
\begin{align}
(a+b)^2 &= (a+b)(a+b) \\
        &= a^2 + 2ab + b^2
\end{align}
```
````

Formulas also work in headings, tables, lists, quotes, footnotes, definitions and links.
In a heading or a link, `$$...$$` stays on the line.

Markdown reads the text around `$$` first: a line of the formula that starts with `+ `,
`- ` or `> ` opens a list or a quote, and an empty line ends the formula. A
```` ```math ```` block has no such problem, and is the best choice for several lines.

In a table, a `|` is written `\|`, or `\vert`. Inside a block of HTML, a formula needs an
empty line before and after it, as the rest of Markdown.

## What is a formula and what is a price

The opening `$` has no space after it, and the closing one has no space before it and no
digit after it. `$5 and $10`, `$5-$10`, `$10, US$ 5` and `$HOME/$USER` are text.

When a text still becomes a formula, write `\$`. To turn all the formulas off:

```yaml
math: false
```

## What can be written

- Fractions, roots, binomials, powers and indices, sums, integrals, limits.
- Greek letters, operators, relations, arrows, sets, delimiters with `\left` and `\right`
  or `\big` to `\Bigg`.
- Letters: `\mathbb`, `\mathcal`, `\mathfrak`, `\mathbf`, `\mathrm`, `\boldsymbol`...
- Accents, `\overline`, `\underbrace`, `\overset`, `\xrightarrow`, `\cancel`, `\boxed`.
- Text: `\text{if } x > 0`, `\operatorname{rank}`.
- Colors: `\color{red}`, `\textcolor{#1f5fa8}{x}`, `\colorbox{yellow}{x}`.
- Environments: `matrix`, `pmatrix`, `bmatrix`, `vmatrix`, `cases`, `array`, `align`,
  `aligned`, `gather`, `split`, `equation` and the forms with `*`.
- `\tag{2a}`, in place of the number of a formula on its own line.

The full list of commands is in
[commands.txt](../templates/math/commands.txt).

## Your own commands

A formula can define commands for itself and for those after it in the file, as on
GitHub:

````markdown
```math
\newcommand{\norm}[1]{\left\lVert #1 \right\rVert}
\DeclareMathOperator{\rank}{rank}
```

For all $x$, $\norm{x} \ge 0$.
````

A formula with nothing but definitions is not shown, leaves no gap and takes no number.

| Command | |
|---|---|
| `\newcommand{\x}[2][a]{...}` | Up to 9 arguments. The first one can have a default value. `\renewcommand` does the same. |
| `\providecommand{\x}{...}` | Only if `\x` does not exist. |
| `\def\x#1#2{...}` | Without a text between the arguments. |
| `\DeclareMathOperator{\x}{...}` | Name in upright letters, such as `rank`. With `*`, the limits are under it. |

A command that exists can be defined again, except those that Benzaiten reads in a special
way, such as `\begin` or `\left`. In a command with arguments, a `#` that is not one of
them is written `##`: `\textcolor{##1f5fa8}{#1}`.

For all your documents, put them in the [`math` setting](#settings), in `benzaiten.yaml` or
in `template.yaml`. The number of arguments is the highest one in the text:

```yaml
math:
  macros:
    E: '\mathbb{E}'
    norm: '\left\lVert #1 \right\rVert'
```

Write them between single quotes, so that YAML keeps the backslashes. A definition in
the document comes before one in the settings. With `--merge`, each file only has its own
definitions and those of the settings.

## Numbers and references

A `\label` gives a name and a number to a formula on its own line:

````markdown
$$E = mc^2 \label{eq:energy}$$

By $\eqref{eq:energy}$, or equation $\ref{eq:energy}$, or [](#eq:energy).
````

| In the document | In the PDF |
|---|---|
| `\eqref{eq:energy}` | (1) |
| `\ref{eq:energy}` | 1 |
| `[](#eq:energy)` | Equation (1) |

- `\ref` and `\eqref` work alone in a formula, `$\eqref{eq:energy}$`, or inside a longer
  one. They are links, and also lead to the anchors and headings of the [other
  references](references.md).
- A formula with a `\label` has a number even without the `numbering` setting, as in
  LaTeX. `numbering: false` removes it: a reference then gives a warning.
- The text of a `\tag` is the number of its formula.
- A formula has one number, even over several lines: all its labels lead to it.
- An unknown label is shown `??`, with a warning. A label written twice gives a warning
  too, and the first one counts.

## Settings

```yaml
math:
  numbering: "(1)"
  align: left
  size: 1.1em
  color: "#1f5fa8"
  font: STIX Two Math
```

| Setting | Default | |
|---|---|---|
| `numbering` | those with a `\label` | Numbers of the formulas on their own line: `true` for `(1)`, a pattern such as `"[1]"`, or `false` for none. A formula with a `\tag` is not counted. |
| `align` | `center` | Place of the formulas on their own line. |
| `size` | the one of the text | |
| `color` | the one of the text | |
| `font` | New Computer Modern Math | A font made for formulas, installed on the computer or in the fonts of the template. New Computer Modern Math is used for what it does not have. |
| `macros` | | [Your own commands](#your-own-commands), by name. |

## Wrong formulas

A formula that cannot be read gives a warning with its line, and the PDF shows its source
as code:

```
line 12: formula shown as written: unknown command \foo
```

A formula keeps its LaTeX source as alternative text, for screen readers.

## Limits

- No package, no `\newenvironment` and no `\let`.
- One number per formula, not per line of an `align`.
- A `\label` in a footnote cannot be a target.
- At most 32 of your own commands inside each other. What they write is limited to 100,000
  characters in a formula and 1,000,000 in the PDF, including the steps in between.
- A formula that is wider than the page is not broken: use `aligned` or `split`.
- In an `array`, the lines at the outer edges are not drawn.
- A formula has at most 10,000 bytes, once your own commands are replaced, and 24
  levels, 3 boxes (`\boxed`, `\phantom`, `\colorbox`...) inside each other, and 6 braces
  or binomials inside each other. Braces and environments count as levels.
- A formula never runs code and never reads a file.
