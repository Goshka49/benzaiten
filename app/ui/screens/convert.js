// One document: its options, its pages, its messages and its export.

import { button, h, icon, setText } from "../dom.js";
import { asking } from "../editor/dialog.js";
import { t } from "../i18n.js";
import { optionForm } from "../options.js";
import { shortcut } from "../pages.js";
import { fileName, isMarkdown, parent, shortFolder } from "../paths.js";
import { previewArea } from "../preview.js";

export const id = "convert";
export const title = t("convert.title");

let leave = null;
let ready = null;

/** An export goes to its end, and its failure stays in sight. */
export const release = () => ready();

export function unmount() {
  if (leave) leave();
  leave = null;
}

export function mount(root, context) {
  const { backend } = context;
  let file = null;
  // One dialog of the system at a time.
  let picking = false;

  // PDF written last, and whether the document changed since.
  let exported = null;
  // Version of the last conversion that ended.
  let converted = 0;
  let exporting = false;
  let usable = false;
  // Whether the last export worked, once it is done.
  let lastExport = Promise.resolve(true);

  // What another screen left as it was.
  const { left } = context;

  // The one of the terminal: `installed`, `missing`, `other`, or `null` without one to
  // install.
  let command = null;
  let installing = false;

  // --- Without a document ---

  const openButton = button({
    text: t("open"),
    class: "primary",
    title: shortcut("O"),
    onclick: choose,
  });
  const emptyNotice = h("p", { class: "notice", role: "status" });
  // Only on macOS: the installers of the other systems add the command.
  const commandButton = button({ class: "small", text: " ", hidden: true, onclick: installCommand });
  const commandResult = h("p", { role: "status" });
  const empty = h(
    "div",
    { class: "empty" },
    h(
      "div",
      { class: "frame" },
      h("img", { class: "logo", src: "logo.png", alt: "" }),
      h("h1", { text: t("dropHere") }),
      h("p", { class: "or", text: t("or") }),
      openButton,
      h("p", { class: "about", text: t("emptyHint") }),
      emptyNotice,
    ),
    h(
      "div",
      { class: "foot" },
      commandButton,
      commandResult,
      h("p", { class: "version", text: context.version ? `Benzaiten ${context.version}` : "" }),
    ),
  );

  // --- With a document ---

  const name = h("h1", { class: "name" });
  const folder = h("p", { class: "folder" });
  const form = optionForm({
    templates: context.templates,
    pick: { template: () => ask(backend.pickTemplate), folder: pickFolder },
    onChange: () => preview.refresh(),
    saved: left && left.form,
  });
  const exportButton = button({
    text: t("export"),
    class: "primary",
    title: shortcut("S"),
    onclick: save,
  });
  const result = h("div", { class: "result", role: "status" });
  const panel = h(
    "aside",
    { class: "panel" },
    h(
      "section",
      { class: "document", "aria-label": t("document") },
      h(
        "div",
        { class: "row" },
        name,
        button({ sign: "close", class: "tool", label: t("close"), onclick: closeDocument }),
      ),
      folder,
      button({ text: t("change"), class: "small", title: shortcut("O"), onclick: choose }),
    ),
    form.element,
    h("div", { class: "export" }, exportButton, result),
  );

  const preview = previewArea({
    backend,
    request: () => ({ path: file, ...form.value() }),
    onFix: form.fix,
    onStep: outdate,
    onState: (value) => {
      usable = value;
      showExport();
    },
  });
  const opened = h("div", { class: "opened" }, panel, preview.element);

  const drop = h("div", { class: "drop", hidden: true }, h("p", { text: t("dropToOpen") }));
  const screen = h("div", { class: "convert" }, empty, opened, drop);
  root.append(screen);

  // --- Document ---

  /** One line for the user, in the part that is in sight. */
  function tell(text) {
    setText(emptyNotice, file ? "" : text);
    preview.tell(file ? text : "");
  }

  async function ask(dialog) {
    if (picking) return null;
    picking = true;
    try {
      return await dialog();
    } catch (error) {
      tell(String(error));
      return null;
    } finally {
      picking = false;
    }
  }

  /** Another document can be dropped while the dialog is open: it gets no right. */
  async function pickFolder() {
    const from = file;
    const path = await ask(backend.pickFolder);
    return from === file ? path : null;
  }

  async function choose() {
    const path = await ask(backend.pickDocument);
    if (path) openDocument(path);
  }

  /** `again`: the one that was there before another screen, with its options. */
  function openDocument(path, again = false) {
    if (path !== file) {
      if (!again) form.reset();
      exported = null;
      preview.reset();
      showResult();
    }
    const first = !file && !again;
    file = path;
    context.file = path;
    tell("");
    setText(name, fileName(path));
    name.title = path;
    setText(folder, shortFolder(parent(path)));
    folder.title = parent(path);
    document.title = `${fileName(path)} - Benzaiten`;
    showParts();
    if (first) preview.focus();
    preview.refresh();
    loadTemplates();
  }

  function closeDocument() {
    preview.forget();
    file = null;
    context.file = null;
    exported = null;
    form.reset();
    preview.reset();
    showResult();
    tell("");
    document.title = "Benzaiten";
    showParts();
    openButton.focus();
    loadCommand();
    backend.closeDocument().catch((error) => tell(String(error)));
  }

  function showParts() {
    empty.hidden = Boolean(file);
    opened.hidden = !file;
  }

  /** The templates can change outside of the application. */
  async function loadTemplates() {
    try {
      context.templates = await backend.templates();
      form.setTemplates(context.templates);
    } catch (error) {
      tell(String(error));
    }
  }

  // --- Command for the terminal ---

  /** It can change outside of the application. */
  async function loadCommand() {
    if (file || installing) return;
    try {
      command = await backend.commandState();
    } catch {
      // Nothing to offer, and nothing that the user asked for.
      command = null;
    }
    showCommand();
  }

  function showCommand() {
    const replace = command === "other";
    commandButton.hidden = !replace && command !== "missing";
    setText(commandButton.firstChild, t(replace ? "command.replace" : "command.install"));
    commandButton.title = t(replace ? "command.replace.about" : "command.install.about");
    if (command !== "installed") setText(commandResult, "");
  }

  async function installCommand() {
    if (installing) return;
    installing = true;
    tell("");
    const focused = document.activeElement === commandButton;
    try {
      if (await backend.installCommand(t("command.prompt"), command === "other")) {
        command = "installed";
        showCommand();
        setText(commandResult, t("command.installed"));
        if (focused) openButton.focus();
      }
    } catch (error) {
      tell(String(error));
    } finally {
      installing = false;
    }
  }

  // --- Export ---

  /** A new version makes the PDF written before an old one. */
  function outdate({ state, version }) {
    if (state === "working") return;
    converted = version;
    if (!exported || !exported.path || exported.version >= version) return;
    exported.old = true;
    showResult();
  }

  function showExport() {
    exportButton.disabled = exporting || !usable;
    setText(exportButton.firstChild, t(exporting ? "exporting" : "export"));
  }

  async function save() {
    if (!file || exportButton.disabled) return;
    const from = file;
    const path = await ask(backend.pickOutput);
    if (!path || from !== file) return;
    exporting = true;
    exported = null;
    showResult();
    showExport();
    lastExport = write(from, path);
  }

  async function write(from, path) {
    let done;
    try {
      // The last choices have to reach Rust before the export.
      await preview.sent();
      const version = await backend.exportPdf(path);
      // The document can change before the file is written.
      done = { path, version, old: version < converted };
    } catch (error) {
      done = { error: t("exportFailed", { error: String(error) }) };
    }
    exporting = false;
    if (from === file) exported = done;
    else if (done.error) tell(done.error);
    showResult();
    showExport();
    return !done.error;
  }

  function showResult() {
    result.textContent = "";
    if (!exported) return;
    if (exported.error) {
      result.append(h("p", { class: "bad", text: exported.error }));
      return;
    }
    const { path, old } = exported;
    const run = (command) => () => command(path).catch((error) => tell(String(error)));
    result.append(
      h(
        "p",
        { title: path },
        ...(old ? [] : [icon("check")]),
        t(old ? "exportedBefore" : "exported", { name: fileName(path) }),
      ),
      h(
        "div",
        { class: "row" },
        button({ text: t("openPdf"), class: "small", onclick: run(backend.openFile) }),
        button({ text: t("showPdf"), class: "small", onclick: run(backend.showFile) }),
      ),
    );
  }

  // --- Events ---

  function dropped({ state: step, paths }) {
    // A document does not open behind a question.
    const over = step === "over" && !asking();
    drop.hidden = !over || !file;
    empty.classList.toggle("over", over);
    if (step !== "drop" || !paths || !paths.length || asking()) return;
    const path = paths.find(isMarkdown);
    if (!path) return tell(t("notMarkdown"));
    openDocument(path);
    if (paths.length > 1) tell(t("oneAtATime", { name: fileName(path) }));
  }

  function onKey(event) {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
    const key = event.key.toLowerCase();
    if (key !== "o" && key !== "s") return;
    event.preventDefault();
    if (event.repeat) return;
    if (key === "o") choose();
    else save();
  }

  window.addEventListener("keydown", onKey);
  window.addEventListener("focus", loadTemplates);
  window.addEventListener("focus", loadCommand);
  const listening = [preview.listening, backend.onDrop(dropped)];

  ready = async () => {
    if (picking) return false;
    return exporting ? lastExport : true;
  };

  leave = () => {
    context.left = { file, form: form.save() };
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("focus", loadTemplates);
    window.removeEventListener("focus", loadCommand);
    listening[1].then((stop) => stop()).catch(() => {});
    preview.destroy();
  };

  const again = Boolean(left && context.file && left.file === context.file);
  showParts();
  // Without a flash, when the document comes back.
  empty.hidden = again;
  if (context.problem) tell(context.problem);
  context.problem = null;
  loadCommand();
  // The events are only sent once, so the listeners come first.
  Promise.all(listening).then(
    () => context.file && !file && openDocument(context.file, again),
    (error) => {
      showParts();
      tell(String(error));
    },
  );
}
