---
title: Annual report
author: Alex Martin
date: 2026-01-31
reference: RA-2026-01
version: "1.1"
lang: en
recipients:
  - { name: Sam Taylor, role: approver }
  - { name: Kim Lee, role: reader }
revisions:
  - { version: "1.0", date: 2026-01-12, author: Alex Martin, description: First version }
  - { version: "1.1", date: 2026-01-31, author: Alex Martin, description: Figures of December }
---

# Summary

This example shows what a document can hold, to see the effect of each setting. It has
**bold** and *italic* words, a [link](https://example.com), some `code` and a
footnote.[^1]

[^1]: The text of the footnote.

- First point of a list
- Second point
  - A detail

1. First step
2. Second step

## Figures of the year

| Quarter | Sales | Change |
| --- | ---: | ---: |
| First | 120,000 | 4 % |
| Second | 134,500 | 12 % |
| Third | 128,200 | -5 % |
| Fourth | 151,900 | 18 % |

### By region

The North grows faster than the South. The next paragraph shows the space between two
paragraphs, and the way that the lines of a longer text follow each other on the page,
with the alignment and the line spacing that you have chosen.

> A quote, on a line of its own.

#### Details

A heading of the fourth level.

# Points of attention

> [!NOTE]
> A piece of information that helps to read the document.

> [!TIP]
> A way to do better.

> [!IMPORTANT]
> What the reader must know.

> [!WARNING]
> A risk to keep in mind.

> [!CAUTION]
> What must not be done.

# Next steps

```python
def total(sales):
    return sum(sales)
```

The projects of next year are presented to the board in March.
