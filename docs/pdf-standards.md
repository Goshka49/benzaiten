# PDF standards: archiving and accessibility

Benzaiten can make PDF files that follow a standard:

- PDF/A keeps a document readable for a long time. Archives and administrations ask for it.
- PDF/UA-1 makes it usable with a screen reader and other assistive tools.

```bash
benzaiten --pdf-standard a-2b report.md
benzaiten --pdf-standard a-2a,ua-1 report.md    # both
```

The same in the header of the document, in `benzaiten.yaml` or in a template:

```yaml
pdf-standard: [a-2a, ua-1]     # or one name: a-2b
```

The command line replaces the setting, and `--pdf-standard none` removes it. When the PDF
cannot follow the standard, Benzaiten gives the reasons, with their line, and writes nothing.
`--dry-run` checks this too.

- [Which one to choose](#which-one-to-choose)
- [What the document needs](#what-the-document-needs)
- [Images](#images) and [PDF files](#pdf-files)
- [Date](#date)
- [Limits](#limits)

## Which one to choose

| Name                   | Use                                                              |
|------------------------|------------------------------------------------------------------|
| `a-2b`                 | Archiving: the usual choice                                      |
| `a-2u`                 | The same, and all the text can be copied and searched            |
| `a-2a`                 | The same, and the structure of the document is kept              |
| `a-3b`, `a-3u`, `a-3a` | As `a-2`, with [attached files](attachments.md)                  |
| `a-1b`, `a-1a`         | Old version, only if someone asks for it: nothing is transparent |
| `a-4`, `a-4f`, `a-4e`  | Newest version, that fewer programs know. `a-4f` attaches files  |
| `ua-1`                 | Accessibility                                                    |

Other spellings are accepted, such as `PDF/A-2b`. A PDF follows only one PDF/A standard.
`ua-1` can be added to those of `a-2` and `a-3`.

## What the document needs

An ordinary document needs no change for PDF/A. PDF/UA-1 asks more of its author:

- a title: `# My title` at the start, or `title` in the header;
- headings in order: `###` comes after `##`, not just after `#`. Benzaiten refuses a heading
  that skips a level, and does not change it: only the author knows which level is right;
- a text for each image that means something;
- no text both underlined and struck through, such as a link in `~~...~~`;
- no link in the header or the footer.

Benzaiten does the rest: formulas are described by their LaTeX source, and diagrams by their
`accTitle`, `accDescr` or title, or else by their labels. Logos, backgrounds and drawings of
the templates are marked as decorations.

## Images

```markdown
![Sales rise from 12 to 14 in 2026](chart.png)
![](separator.png)
```

The text between the brackets is read aloud to who cannot see the image. Without it, the
caption is used. An image with neither is a decoration, which screen readers skip.

In a template written in Typst, use `image("chart.png", alt: "...")`, or
`pdf.artifact(image("line.png"))` for a decoration.

### PDF files

An image, a cover, a last page or a background can be a PDF file, in Typst code too. No
standard accepts a PDF inside another one as it is: Benzaiten draws the page again, at the same
place and size. Without a standard, the file is kept as it is.

- Its lines and its text stay sharp, but the text can no longer be selected, searched or read
  aloud. With `ua-1`, describe the image: `![What it says](plan.pdf)`.
- Its photos are kept without loss, so the PDF can be larger. Colors for print (CMYK) become
  RGB. The gradients are images of 72 dots per inch.
- With `a-1b` and `a-1a`, a page with something transparent, a gradient included, is refused.
- Some pages are refused, with the reason: those that are damaged, very large or very long to
  draw, some repeated patterns and masks, and fonts that need a table of characters (some old
  Chinese, Japanese and Korean files). Convert these to SVG or PNG.

## Date

A PDF that follows a standard holds the date when it was made. To always get the same file from
the same document, set the variable `SOURCE_DATE_EPOCH` to a number of seconds since 1970:

```bash
SOURCE_DATE_EPOCH=1767225600 benzaiten --pdf-standard a-2b report.md
```

Without a standard, a PDF has no date.

## Limits

- Every character needs a font that has it. Emoji need a font of emoji on the computer.
- `a-1b` and `a-1a` refuse transparent images, the `watermark` of the templates, and some
  Mermaid diagrams, emoji and task lists, drawn with transparency.
- No program can check everything: that a text really describes its image, for example. To check
  a PDF with another program, use [veraPDF](https://verapdf.org).
