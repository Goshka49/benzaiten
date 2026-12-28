---
author: Camille Example
numbering: "1.1"
toc: true
math: { numbering: "(1)", macros: { E: '\mathbb{E}' } }
figures: { list: true, tables-list: true }
---

# Technical document

## Formulas

The formula $E = mc^2$ stands in the text, and a price such as $5 or $10 stays a price.

$$
\newcommand{\normal}[2]{\mathcal{N}\left(#1, #2\right)}
$$

<a id="gauss"></a>

$$
\int_{-\infty}^{+\infty} e^{-x^2}\,dx = \sqrt{\pi}
$$

A document can define its own commands, such as `\normal` for $X \sim \normal{0}{\sigma^2}$,
and refer to a formula by its label: $\eqref{eq:variance}$ is the variance.

$$
\operatorname{Var}(X) = \E[X^2] - \E[X]^2 \label{eq:variance}
$$

## Diagrams

<a id="order"></a>

Figure: The path of an order

```mermaid
flowchart LR
  A[Order] --> B{In stock?}
  B -->|yes| C[Delivery]
  B -->|no| D[(Supplier)]
  D --> C
```

## References

[](#gauss), [](#order), [](#sales) and [](#diagrams) are numbered automatically. A link
can also have its own words, as in [see table #](#sales).

<a id="sales"></a>

Table: Sales by region

| Region | Sales | Growth        |
|--------|------:|:-------------:|
| North  |    12 | $\frac{1}{4}$ |
| South  |    14 | $-2\,\%$      |
