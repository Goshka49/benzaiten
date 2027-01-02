# Changelog

## 0.8.2

### Changed

- A document that shows the same image many times takes much less memory and time.
- A missing output folder is told before the conversion, and not after it.
- A link to the title of the document leads to its first page when the template takes the
  title out of the text.
- Code whose lines are too long because of tabs or of Chinese, Japanese or Korean
  characters goes to a landscape page.
- A size of text of zero or less, such as `font-size: 0pt`, gives a warning: the text
  cannot be read.
- `--new-template --from` names what the template cannot take over: borders and columns of
  the pages, small capitals, page numbers such as `i, ii, iii` or that do not start at 1,
  and images that the model only links to. A field that shows the current chapter is left
  out, with a note: it was replaced with the title of the document, or kept the sample text.

### Fixed

- The rows of a table with a citation were printed on top of each other when it was taller
  than a page, and a wide one stayed in portrait.
- A table of more than 2,000 cells with a citation could stop the conversion ("citation
  could not be located").
- A block that cannot be measured no longer changes the layout of the others.
- The template editor asks before it closes when a value was not accepted, instead of losing
  it without a word. A refused value is no longer counted once its setting was changed in
  another way.
- In the template editor, areas of a header or footer, and parts of a cover or last page,
  that are changed quickly one after the other are all kept.
- The application shows the whole path of the folder that it offers to allow, no longer opens
  a document dropped behind a question, and explains all the names that a template cannot
  have.
- A photo whose extension is the one of another format, such as a PNG named `.jpg`, is
  shown, also as a logo or a cover. For an SVG or a PDF with a wrong extension, the message
  tells how to rename it.
- An image or a file of the settings whose name has accents is found when the disk writes
  them in another form, as some archives made on macOS do.
- Clearer messages for a file that is not UTF-8, a folder given as input, a PDF image
  protected by a password, `none` given with another PDF standard, files attached to a PDF/A
  that refuses them, and a heading made of an image alone with PDF/UA.
- The fonts of the system are searched once, and not twice, for a diagram with an installed
  font.
- `--new-template --from`: the text of the cover and of the last page no longer goes over a
  tall header or footer, a cover laid out in a table is found, and cells merged over several
  rows are kept.
- `--new-template --from` a LibreOffice document: the margins are right for landscape pages
  with a header or a footer and for pages with borders, and the subtitle and the
  confidentiality level become default values.
- `--new-template --from` a Word document saved as Strict Open XML: the sizes written with a
  unit are read.

## 0.8.1

### Security

- A few lines of Markdown, a small image or a small office document could use all the
  memory, never end, or stop the program: a tall table header with a footnote, some filters
  of an SVG, many nearly empty photos, very long lines, a SmartArt drawing that holds
  itself, a page that names a pipe, or settings with thousands of entries.
- In the application, a right given to a document (a folder, the network) could go to
  another one that was opened in the meantime, or stay in the template editor after it was
  taken back.
- Saving an open template no longer writes through a link that leads out of its folder.

### Changed

- The header of a table that holds a footnote is not repeated on the next pages.
- `recipients` and `revisions` have at most 60,000 cells, and a field can no longer be
  repeated thousands of times in a header, a footer or a page.
- An SVG with a lighting, displacement or arithmetic filter inside another filter is not
  shown, and a warning tells it.
- A file of more than 1 GB is not read.

### Fixed

- The application asks before it closes when a text was just typed in the template editor.
- Changing a setting in the template editor no longer loses the comments of some
  `template.yaml` files, for example when a list starts in the same column as its key.
- An open template whose folder was removed is saved in full.
- A failed import or copy no longer removes a template that another program made with the
  same name.
- The application tells when the PDF is older than the document, and when an export failed
  after another document was opened. "Cancel" also works on a computer with one core.
- Internal links lead to the heading that GitHub would choose, also with emoji, accents
  and headings of the same name.
- Both captions of a table that has two are shown.
- `--watch` follows the images that the code of a style or a template shows.
- `--new-template --from`: embedded fonts with close names no longer replace each other,
  hidden fields of LibreOffice stay hidden, and pages after a content control have the right
  header and size.

## 0.8.0

**md2pdf is now Benzaiten**, with a new logo. The PDFs stay the same, but the old name is no
longer read anywhere. If you come from md2pdf:

1. Rename the [storage folder](docs/settings.md#storage-folder), which holds your templates
   and settings: `~/.config/md2pdf` on Linux, `~/Library/Application Support/md2pdf` on
   macOS (and `~/.config/md2pdf` if you use it), `%APPDATA%\md2pdf` on Windows. The new name
   is `benzaiten`.
2. Rename each `md2pdf.yaml` to `benzaiten.yaml`, in that folder and next to your documents.
3. Uninstall md2pdf: Benzaiten is another application for the system. On macOS, also remove
   the old command with `sudo rm /usr/local/bin/md2pdf`, then install the new one from the
   application.
4. In your scripts and in the settings of your shell, replace `md2pdf` with `benzaiten`.

### Added

- The application creates and changes templates, in its "Templates" screen: forms for the
  colors, fonts, headings, pages, header, footer, cover and tables, with a preview that
  follows each change. A template starts blank, from another one, or from a Word or
  LibreOffice document. Your comments in `template.yaml` stay.

## 0.7.0

### Added

- The `md2pdf` command comes with the application. The installer of Windows adds it to
  the `PATH`, the `.deb` and `.rpm` packages put it in `/usr/bin`, and a button of the
  application installs it on macOS. The archives of the command alone stay.

## 0.6.1

### Added

- The application has a "Cancel" button for a conversion that takes long. Closing or
  replacing the document stops it too. The conversion runs in its own process: if it
  fails, the window stays open and tells it.

### Changed

- Large tables take much less time and memory. A table shows at most 60,000 cells, and a
  long one with too many columns for the page is shown as paragraphs. A warning tells
  both.
- An SVG or PDF image that is too complex, or too large once decompressed, is not shown,
  and a warning tells it.
- `--output` no longer replaces a file that is not a PDF.
- The Typst code of a template reads fewer files: not the whole folder of a page named in
  the settings, nor the folders of the other files with `--merge`.
- `--allow` with a folder that does not exist gives a warning, not an error.
- The advice to allow a folder is not given for a whole disk or the personal folder, and
  the name of the folder is quoted.

### Fixed

- The last PDF is kept when the new one cannot be written, for example on a full disk.
- A very long word, such as a hash, no longer leaves the page. Copied from the PDF, also
  from a code block, it has no invisible character any more.
- Some tables inside other tables stopped the conversion.
- `--new-template --from` tells which parts of the model could not be read, and reads
  those in UTF-16.
- The application no longer freezes for several seconds on a document of thousands of
  pages.

## 0.6.0

### Added

- A [desktop application](docs/app.md) for Windows, macOS and Linux: open or drop a
  Markdown file, choose a template, see the pages, export the PDF.
- The library can be used without the command line: turn off the default feature `cli`.

### Changed

- The warning about an image outside the allowed folders gives the folder to allow.

## 0.5.0

### Added

- Formulas can define commands (`\newcommand`, `\def`, `\DeclareMathOperator`), also in
  the `math.macros` setting. `\label`, `\ref` and `\eqref` number formulas and refer to
  them.
- Images, covers, last pages and backgrounds that are PDF files are accepted with
  `--pdf-standard`. Their pages are drawn again, and their text can no longer be selected.
- `--new-template --from` draws the charts of Word and LibreOffice models, and keeps
  their SmartArt diagrams.

### Changed

- Large documents convert up to 4 times faster, with up to 5 times less memory, above
  all those with many tables.

### Fixed

- Import from Word and LibreOffice: texts that were lost (fields, old text boxes,
  formulas, footnotes, nested content) are kept, and a note names what cannot be taken
  over. The lists of the cover and of the last page keep their bullets and numbers.

## 0.4.0

### Added

- `--pdf-standard` and the `pdf-standard` setting make PDF/A files, for archiving, and
  PDF/UA-1 files, for accessibility.
- The `attachments` setting puts files inside the PDF.
- Citations (`[@key, p. 12]`, `@key`) and a list of sources, with the `bibliography`
  and `citation-style` settings and the `<!-- bibliography -->` marker.
- The `lists` setting: bullets, numbers, color, indents and spacing of the lists.
- `--new-template --from` also takes over the lists, the header and footer of a
  different first page or of even pages, the descriptions of the images, and the EMF,
  WMF, EMZ and WMZ images, converted to SVG.

### Changed

- Large documents with tables or code take about half the memory and a third less
  time. With `--watch`, only what has changed is laid out again.
- An image without text is described by its caption. Without a caption, it is marked as
  a decoration. Mermaid diagrams are described by their labels.
- The boxes of the task lists look the same on every computer.
- An image of more than 268 million pixels, and an SVG of more than 50 MB once
  decompressed, are not shown. The cells of a table with more than 500 columns are shown
  as paragraphs.
- Numbers above 3999 in a list with its own `numbering` use the usual digits.

### Fixed

- On macOS, a sign that the font does not have could show as an empty box, even when
  another font had it.
- A PDF no longer replaces an image, an attached file or another file that the document
  uses.
- Text: some documents lost what followed a link with `%00` or an escaped `@` in
  `<code>`. Others were refused because of a citation right after bold or italic text,
  italic text after a styled text and a point, footnotes deep inside each other, or a
  huge `start` of a list. No more warning about `:::` inside a code block, and one for a
  footnote or an image in a title that the template takes out.
- Images: a folder named `@templates` can hold images. An error about a logo or a
  background names the file.
- Settings: the title of the text is no longer lost with an empty `title:` or
  `title: false`. More wrong values are explained with their key. `date`,
  `organization`, `contact`, `notice`, `reference` and `confidential` accept a list, and
  `revisions` and `recipients` accept `false`. Line breaks of the multi-line texts, the
  fields of a `confidential` text on the standard cover, and files that start with a
  byte order mark are read correctly.
- Formulas: `\bigl\lfloor`, `\left\lceil ... \right.` and `\begin{aligned}[t]` are read,
  and `\bigstar`, `\amalg`, `\preccurlyeq` and `\succcurlyeq` show the right sign.
- Diagrams: a label such as `theme: dark` no longer changes the theme, and `<` and `&` in
  titles are no longer shown as `&lt;` and `&amp;`.
- Sources: names with commas, suffixes and lists of pages are shown as written. A name
  with many commas or an unknown role no longer stops the conversion.
- Import from Word and LibreOffice: an image with a wrong extension is corrected, and one
  that cannot be read is skipped with a note, instead of breaking the template. Texts
  that Word cuts into pieces are kept as written. Styles, headers and images in unusual
  places are found.
- A Typst package in a style or a template gives a clear message.

### Security

- A document could run Typst code, and so show other files of its folder, with a `%00` in
  a link, an escaped `@` in `<code>`, the start of a citation after a styled text, or a
  citation in the caption of an image.
- A link in the folder of a document could make the PDF replace any file of the user. A
  PDF is no longer written through a link that leaves its folder, unless `--output` names
  it.
- An `md2pdf.yaml`, or the settings and fonts of a template given by its path, could be
  links to files outside their folder.
- Small files could crash the program, block it, or use all the memory: settings with
  thousands of groups inside each other, very long numbers, tables with thousands of
  columns, images that declare a huge size, compressed SVG images, pipes, and Word or
  LibreOffice files made for it.
- The texts of a document can no longer imitate other messages in the terminal, with line
  breaks or marks that change the direction of the text.
- A path in a document no longer tells whether a file exists outside its folder.

## 0.3.0

### Added

- LaTeX formulas: `$...$`, `$$...$$` and `math` code blocks, with numbers on request.
- Mermaid diagrams, drawn in the colors and the font of the document, without a browser.
- References: `[](#name)` shows "Table 3", "Figure 2" or "Section 1.2", and `#` alone in
  the text of a link becomes the number.
- Lists of figures and tables, with a marker or the `figures` setting, which also sets the
  look of the captions.
- `--merge`: a single PDF from several files, whose links lead to the merged chapters.
- `--watch`: converts again each time a file of the document changes.
- `--remote-images`: downloads the images in `https://`. Off by default, it can only be
  allowed by the user, for all the servers or for some of them.

### Changed

- `$x$` is now a formula. Prices such as `$5 and $10` stay text. For the others, write
  `\$`, or set `math: false`.
- A `mermaid` code block is now drawn. `mermaid: false` keeps the code.
- An image after an anchor, in the same paragraph, keeps its caption.
- An SVG image in the document (`data:`) that uses other files is refused.

## 0.2.0

### Added

- Alerts (`> [!NOTE]`, `TIP`, `IMPORTANT`, `WARNING`, `CAUTION`), with a translated
  title and a look set by `alerts`.
- Common HTML: `<details>`, `<kbd>`, `<sub>`, `<sup>`, headings, lists, links, aligned
  blocks and tables, merged cells included.
- Definition lists, and images written in the document (`data:`).
- Several files at once (`md2pdf *.md`), one PDF for each, with a folder for `-o`.
- Standard input and output (`-`).
- `--strict`: any warning is an error.
- The `default` template uses `color`, `font`, `font-size`, `logo`, `watermark`,
  `header`, `footer`, `page`, `headings`, `table` and other keys that it ignored.

### Changed

- Warnings and layout errors give the line of the Markdown, such as `report.md:12:`.
- A key that looks like a typing mistake gives a warning. A wrong value, such as a
  color, is an error that names its key and its file.
- The title of the metadata replaces the one of the Markdown. Both were shown.
- Other HTML tags are left out and their text is kept. The tags were shown as text.
- A one-line paragraph followed by a line that starts with `: ` is a definition.
- A repeated reference to a footnote shows its number, with a link, without
  parentheses.
- The documentation is split into guides, in `docs/`.

### Fixed

- The title and the author are in the properties of the PDF with every template.
- An address such as `<name@example.com>` opens the mail program.
- A footnote inside another footnote is no longer lost.

## 0.1.1

A corrective release: upgrading is recommended for everyone.

### Changed

- A document only reads the files of its own folder. To use an image, a page or a
  template that is elsewhere, such as `../images/logo.png`, add `--allow <folder>`,
  or list the folder under `allow` in the `md2pdf.yaml` of the storage folder.
- The `md2pdf.yaml` of a document folder and a template given by its path only name
  files of their own folder, in the same way.
- A length in the settings is a number and a unit, such as `11pt`: calculations are
  refused.

### Security

- Inline code in a Markdown file could run Typst code, and so copy the content
  of another file of the computer into the PDF.
- A length in the YAML header, such as `font-size`, could run Typst code, with the
  same result.
- A document could put in the PDF any image, PDF or Markdown file of the computer
  whose path it knew. Typst code and SVG images could read any file. All of them are
  now limited to the folder of the document, the template and the allowed folders.
- On Windows, a document could make the computer connect to a network share.
- Links such as `javascript:` or `file:` are no longer written in the PDF.
- Messages no longer send to the terminal the control characters of a document.
- Predefined choices that repeat each other could use all the memory.
- A note tells when the settings come from the `md2pdf.yaml` of a parent folder.
- Importing a Word or LibreOffice document has limits on size, nesting and
  number of columns. A hostile file could use all the memory, crash the program
  or add code to the template.

### Fixed

- Writing the PDF over the Markdown file (`-o input.md`) is an error. It
  replaced the document.
- Inline code with backticks no longer fails the conversion or loses text.
- An image that cannot be read, or in an unsupported format, gives a warning
  and a visible placeholder. It stopped the whole document, as did an empty link
  (`[text]()`), an invalid image width or `**src/**`.
- Quotes and lists nested too deeply are flattened with a warning.
- A page break inside a content control no longer crashes the import of a
  LibreOffice document.
- Logos, page backgrounds, `.typ` pages and images outside the document folder
  use paths that Typst accepts on Windows.
- An import that fails no longer leaves an incomplete template folder.

### Project

- The tests run on Windows and macOS too, and every archive is launched on its
  own system before a release is published.
- The actions of the workflows are pinned, a published release cannot be replaced, and
  the archives get a proof of origin when the repository is public.
- Dependencies are checked every week for known vulnerabilities.
