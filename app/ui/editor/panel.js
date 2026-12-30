// The panel of an open template: its name, its forms and its texts, and "Save".

import { button, h, icon, setText } from "../dom.js";
import { t } from "../i18n.js";
import { shortcut } from "../pages.js";
import { fileName, shortFolder } from "../paths.js";
import { fill } from "./fields.js";
import { sections } from "./sections.js";
import { textFiles } from "./texts.js";

const EXAMPLE = "example";
const DOCUMENT = "document";
const OTHER = "other";
const TEXTS = "texts";

/**
 * `on` holds what the buttons do: `close()`, `save()`, `show()`, `example(value)` and
 * `document()`, which chooses one. `pick(dialog)` opens one dialog at a time, and
 * `tell(text)` shows a line.
 */
export function editorPanel({ context, schema, on, pick, tell, clean }) {
  const { backend, session } = context;
  const memory = session.memory();
  let saving = false;

  const ctx = {
    session,
    tell,
    clean,
    schemaOf: (path) =>
      path.reduce((found, key) => found && found.keys && found.keys[key], { keys: schema }),
    addFile: (kind) => pick(() => session.addFile(kind)),
    openText(path) {
      open(TEXTS);
      files.open("template.yaml", path[path.length - 1]);
    },
    fontButton() {
      const add = button({
        text: t("addFont"),
        class: "small under",
        onclick: async () => {
          const name = await ctx.addFile("font");
          if (!name) return;
          loadFonts();
          session.change(["font"], name);
        },
      });
      return { element: add, update() {} };
    },
  };

  // --- Top ---

  const name = h("h1", { class: "name", tabIndex: -1 });
  const folder = h("p", { class: "folder" });
  const example = h("select", {
    id: "preview-with",
    onchange: () => {
      const { value } = example;
      // The list shows the current choice while the dialog is open.
      showDocuments();
      if (value === OTHER) on.document();
      else on.example(value === EXAMPLE);
    },
  });
  const code = h("p", { class: "remark", text: t("code.about") });
  const notes = h("ul");
  const noteBox = h(
    "section",
    { class: "remark", "aria-label": t("notes") },
    h(
      "div",
      { class: "row" },
      h("h2", { class: "grow", text: t("notes") }),
      button({
        sign: "close",
        class: "tool",
        label: t("dismiss"),
        onclick: () => {
          memory.notes = [];
          showNotes();
          name.focus();
        },
      }),
    ),
    notes,
  );
  const broken = h("p", { class: "about" });
  const brokenBox = h(
    "div",
    { class: "remark bad-yaml", role: "alert" },
    h("h2", { text: t("broken.title") }),
    h("p", { text: t("broken.about") }),
    broken,
    button({
      text: t("seeText"),
      class: "small",
      onclick: () => {
        open(TEXTS);
        files.open("template.yaml");
      },
    }),
  );

  // --- Sections ---

  const files = textFiles(ctx);
  const parts = [...sections(ctx), { id: TEXTS, make: () => files }].map((section) => {
    const toggle = button({
      class: "fold",
      onclick: () => open(memory.section === section.id ? null : section.id),
    });
    toggle.append(icon("chevron"), h("span", { class: "grow", text: t(`section.${section.id}`) }));
    const body = h("div", { class: "body", id: `section-${section.id}`, hidden: true });
    toggle.setAttribute("aria-controls", body.id);
    const element = h("section", { class: "part" }, h("h2", {}, toggle), body);
    return { ...section, toggle, body, element, form: null };
  });
  const forms = h("div", { class: "options" }, code, noteBox, brokenBox, ...parts.map((one) => one.element));

  function open(id) {
    const changed = memory.section !== id;
    memory.section = id;
    showSections();
    const part = parts.find((one) => one.id === id);
    // The section above, when it folds, moves this one.
    if (changed && part) {
      const { top } = part.element.getBoundingClientRect();
      const frame = forms.getBoundingClientRect();
      if (top < frame.top || top > frame.top + frame.height / 2) {
        forms.scrollTop += top - frame.top;
      }
    }
  }

  /** Only the open section follows the state. */
  function showSections() {
    const isBroken = !session.state().settings;
    for (const part of parts) {
      const isOpen = memory.section === part.id;
      part.element.hidden = isBroken && part.id !== TEXTS;
      part.toggle.setAttribute("aria-expanded", String(isOpen));
      part.body.hidden = !isOpen;
      if (!isOpen || part.element.hidden) continue;
      if (!part.form) {
        part.form = part.make();
        part.body.append(part.form.element);
      }
      part.form.update();
    }
  }

  // --- Bottom ---

  const saveButton = button({
    text: t("save"),
    class: "primary",
    title: shortcut("S"),
    onclick: () => saveButton.getAttribute("aria-disabled") === "true" || on.save(),
  });
  const saved = h("p", { class: "saved", role: "status" });
  const foot = h(
    "div",
    { class: "export" },
    saveButton,
    h(
      "div",
      { class: "row" },
      saved,
      button({ text: t("showFolder"), class: "small", onclick: on.show }),
    ),
  );

  const fonts = h("datalist", { id: "font-names" });
  const element = h(
    "aside",
    { class: "panel editor", "aria-label": t("template") },
    h(
      "section",
      { class: "document" },
      h(
        "div",
        { class: "row" },
        name,
        button({ sign: "close", class: "tool", label: t("closeTemplate"), onclick: on.close }),
      ),
      folder,
      h(
        "div",
        { class: "with" },
        h("label", { htmlFor: example.id, text: t("previewWith") }),
        h("div", { class: "select grow" }, example),
      ),
    ),
    forms,
    foot,
    fonts,
  );

  async function loadFonts() {
    try {
      const names = await backend.templateFonts();
      fonts.textContent = "";
      fonts.append(...names.map((value) => h("option", { value })));
    } catch (error) {
      tell(String(error));
    }
  }

  function showDocuments() {
    const choices = [[EXAMPLE, t("example")]];
    if (context.file) choices.push([DOCUMENT, fileName(context.file)]);
    choices.push([OTHER, t("otherDocument")]);
    fill(example, choices, context.file && !memory.example ? DOCUMENT : EXAMPLE);
    example.title = context.file && !memory.example ? context.file : "";
  }

  function showNotes() {
    notes.textContent = "";
    notes.append(...memory.notes.map((text) => h("li", { text, lang: "en" })));
    noteBox.hidden = !memory.notes.length;
  }

  function showSaved() {
    const dirty = session.dirty();
    const refusals = session.refusals();
    // Not `disabled`, which would take the focus away once it is done.
    saveButton.setAttribute("aria-disabled", String(saving || !dirty));
    setText(saveButton.firstChild, t(saving ? "saving" : "save"));
    const text = refusals ? t("refusals", { n: refusals }) : t(dirty ? "notSaved" : "allSaved");
    setText(saved, text);
    saved.classList.toggle("bad", refusals > 0);
    saved.classList.toggle("changed", dirty && !refusals);
  }

  function update() {
    const state = session.state();
    if (!state) return;
    setText(name, state.name);
    name.title = state.name;
    setText(folder, shortFolder(state.path));
    folder.title = state.path;
    code.hidden = !state.code;
    brokenBox.hidden = Boolean(state.settings);
    setText(broken, state.error ? clean(state.error) : "");
    showDocuments();
    showSaved();
    showSections();
  }

  showNotes();
  loadFonts();

  return {
    element,
    update,
    focus: () => name.focus({ preventScroll: true }),

    /** While the files are written. */
    saving(value) {
      saving = value;
      showSaved();
    },
  };
}
