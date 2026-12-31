# Template editor: design

## Goal

Let someone who does not use a terminal, nor write YAML, create a template and change
it: colors, fonts, headings, page, header, footer, cover, tables. The pages follow each
change. It is the second step of the [desktop application](2026-12-28-desktop-app-design.md).

Not in this version: deleting or renaming a template, several templates at once, a
visual editor of Typst code, forms for `choices`, `lists` and the columns of the tables
(they stay editable as text).

## Approaches

- **A working copy** (chosen): the editor changes a copy of the folder, and the preview
  uses this copy. "Save" writes the changed files to the template. A half-made change
  never reaches the documents that use the template, and the engine needs nothing new.
- **Direct changes**: no "Save", but a mistake breaks the template at once.
- **Settings given in the request**: no copy, but the cover and the images are files too:
  the engine would need a second way to read each of them.

For `template.yaml`:

- **Change the text in place** (chosen): only the value that changes is written, the
  comments and the order stay. The result is read again and compared with what is
  expected before it is kept.
- **Write the file again**: simple, but the comments of the user are lost.

## Rules

- The first list of settings stays the only one: `settings::Kind` gives the type of each
  key to the interface. The interface only chooses the order, the groups and the texts.
- A setting that is not set takes no place in the file. "Default" removes the key.
- Built-in templates cannot be changed. A new template starts from the starter one, which
  uses `report`, from one of the user, or from a Word or LibreOffice document.
- A template with its own Typst code opens too, with a note: some settings may do nothing.
- "Save" refuses to replace a file that another program changed since the opening, unless
  the user confirms. Only changed files are written, each in one step.
- The interface never gives a path to read: the files to add are chosen in a dialog that
  Rust opens. The names of the text files must be those of the working copy.
- Closing the window, the template or opening another one with unsaved changes asks first.

## Parts

```
src/yaml_edit.rs            one change in a YAML text, comments kept
src/template/draft.rs       working copy: open, change, add files, save
src/settings.rs             schema() and problem(): types and checks for the forms
app/src/editor.rs           commands of the editor
app/samples/                example documents, for the preview without a document
app/ui/preview.js           preview shared by the two screens
app/ui/screens/templates.js the screen; app/ui/editor/ its parts
```

## Between the interface and Rust

| Command | Answer |
| --- | --- |
| `template_schema()` | object: `key` to `Schema` |
| `template_fonts()` | names of the fonts that can be used, sorted, with those of the open template |
| `open_template({ template })` | `State`. `template` is a name or the path of a folder |
| `create_template({ name, from })` | `{ state, notes }`. `from`: `null`, `{ kind: "template", name }` or `{ kind: "office", path }`; `notes`: texts |
| `template_state()` | `State`, or `null` when no template is open |
| `change_template({ path, value })` | `State`. `path`: list of keys such as `["page", "format"]`; `value`: `null` removes the key, and the groups left empty. Fails, without a change, if the value is not accepted |
| `write_template_text({ name, text })` | `State`. A file of `texts`, or a new `cover.md` or `last-page.md` |
| `add_template_file({ kind })` | `{ name, state }`, or `null` when the dialog is closed. `kind`: `image` (images and PDF) or `font`. The file is copied in the working copy; `name` is what a setting holds: the file, or the family of the font |
| `save_template({ force })` | `{ state, conflicts }`. `conflicts`: names of the files changed by another program. If there are some and `force` is `false`, nothing is written |
| `close_template()` | nothing: drops the working copy and its changes |
| `show_template()` | nothing: shows the saved folder in the file manager |
| `pick_model()` | path of a Word or LibreOffice document, or `null` |
| `sample_document({ lang })` | path of the example document, `lang` being `fr` or `en` |
| `quit()` | nothing: closes the application whatever is not saved |

`Schema`: `{ kind, false, flag, text, keys }`. `kind` is `any`, `text`, `line`, `names`,
`texts`, `flag`, `number`, `color`, `align`, `fonts`, `paper`, `lang`, `numbering`, `size`,
`space`, `side`, `margins`, `columns`, `rows`, `macros` or `group`. The booleans tell what
is also accepted: `false` alone, `true` and `false`, a text. `keys` is there for `group`
and `margins`, an object of the same form.

`State`:

```
{
  name, origin,      // "stored", or "folder" for a template outside of the storage folder
  path,              // real folder
  folder,            // working copy: the `template` of the preview request
  code,              // true when it has its own template.typ
  dirty,             // something is not saved
  settings,          // content of template.yaml, or null when it cannot be read
  error,             // why it cannot be read, or null
  texts,             // [{ name, text }]: template.yaml first, then .md and .typ files
  files              // names of the images and PDF files
}
```

In `settings`, a number, a date or a length is a text (`"1.15"`), as the engine reads it;
`true`, `false`, `null`, lists and groups are themselves.

Event `closing`: the user closes the window while a template is open. The interface sends
what was just typed, asks if something is not saved, then calls `quit()` or does nothing.

The preview is the one of the first screen (`preview`, `cancel`, `close_document`), with
`template: state.folder`. The engine watches the working copy: a change needs no new
request.
