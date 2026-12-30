// One document: its options, its pages, its messages and its export.

import { button, h, icon, setText } from "../dom.js";
import { t } from "../i18n.js";
import { messagePanel, summary } from "../messages.js";
import { optionForm } from "../options.js";
import { pageView, shortcut } from "../pages.js";
import { fileName, isMarkdown, parent, shortFolder } from "../paths.js";

export const id = "convert";
export const title = t("convert.title");

// Below this time, a sign of work is only a flash.
const PATIENCE = 200;
// The same for the button that stops it.
const LONG = 1000;

let leave = null;

export function unmount() {
  if (leave) leave();
  leave = null;
}

export function mount(root, context) {
  const { backend } = context;
  let file = null;
  // One dialog of the system at a time.
  let picking = false;

  // The conversion in progress: `null` as long as Rust has not given its id.
  let conversion = null;
  let version = null;
  let state = "";
  let hasPages = false;
  let sent = Promise.resolve();
  let sequence = 0;
  let pending = false;
  // Steps that arrive before the id that they belong to.
  let early = [];
  let slow = 0;
  let long = 0;

  // PDF written last, and whether the document changed since.
  let exported = null;
  let exporting = false;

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
      icon("document"),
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
      h("p", { class: "version", text: context.version ? `md2pdf ${context.version}` : "" }),
    ),
  );

  // --- With a document ---

  const name = h("h1", { class: "name" });
  const folder = h("p", { class: "folder" });
  const form = optionForm({
    templates: context.templates,
    pick: { template: () => ask(backend.pickTemplate), folder: () => ask(backend.pickFolder) },
    onChange: refresh,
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

  const view = pageView(backend.pageUrl);
  const messages = messagePanel(form.fix);
  const status = h("span", { class: "state" });
  const spoken = h("p", { class: "spoken", role: "status" });
  const alarm = h("p", { class: "spoken", role: "alert" });
  const working = h("div", { class: "working", hidden: true });
  const cancelButton = button({
    text: t("cancel"),
    class: "small cancel",
    title: t("cancelTitle"),
    onclick: cancel,
  });
  const placeholder = h(
    "div",
    { class: "placeholder" },
    h("div", { class: "sheet" }, h("p", { text: t("preparing") })),
  );
  const failureTitle = h("h2");
  const failureText = h("p");
  const againButton = button({ text: t("again"), onclick: runAgain });
  const failure = h(
    "div",
    { class: "failure" },
    icon("document"),
    failureTitle,
    failureText,
    againButton,
  );
  // It has the focus when the button that had it goes away.
  const stage = h("div", { class: "stage", tabIndex: -1 }, view.scroller, placeholder, failure);
  const noticeText = h("span", { class: "grow" });
  const notice = h(
    "div",
    { class: "strip", role: "status" },
    noticeText,
    button({ sign: "close", class: "tool", label: t("dismiss"), onclick: () => tell("") }),
  );
  const area = h(
    "main",
    { class: "area" },
    h("div", { class: "toolbar" }, view.counter, status, cancelButton, view.zoomBar),
    working,
    notice,
    stage,
    messages.element,
    spoken,
    alarm,
  );
  const opened = h("div", { class: "opened" }, panel, area);

  const drop = h("div", { class: "drop", hidden: true }, h("p", { text: t("dropToOpen") }));
  const screen = h("div", { class: "convert" }, empty, opened, drop);
  root.append(screen);

  // --- Document ---

  /** One line for the user, in the part that is in sight. */
  function tell(text) {
    setText(emptyNotice, file ? "" : text);
    setText(noticeText, file ? text : "");
    notice.hidden = !file || !text;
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

  async function choose() {
    const path = await ask(backend.pickDocument);
    if (path) openDocument(path);
  }

  function openDocument(path) {
    if (path !== file) {
      form.reset();
      messages.clear();
      view.clear();
      hasPages = false;
      exported = null;
      setState("");
      showResult();
    }
    const first = !file;
    file = path;
    context.file = path;
    tell("");
    setText(name, fileName(path));
    name.title = path;
    setText(folder, shortFolder(parent(path)));
    folder.title = parent(path);
    document.title = `${fileName(path)} - md2pdf`;
    showParts();
    if (first) view.scroller.focus({ preventScroll: true });
    refresh();
    loadTemplates();
  }

  function closeDocument() {
    forget();
    file = null;
    context.file = null;
    hasPages = false;
    exported = null;
    form.reset();
    messages.clear();
    view.clear();
    setState("");
    showResult();
    tell("");
    document.title = "md2pdf";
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

  // --- Conversion ---

  function refresh() {
    sent = send();
  }

  /** Steps of the conversions before this point no longer count. */
  function forget() {
    sequence += 1;
    conversion = null;
    version = null;
    pending = false;
    early = [];
  }

  async function send() {
    forget();
    pending = true;
    const mine = sequence;
    setState("working");
    try {
      const given = await backend.preview({ path: file, ...form.value() });
      if (mine !== sequence) return;
      conversion = given;
    } catch (error) {
      if (mine !== sequence) return;
      pending = false;
      fail([{ level: "error", text: String(error), fix: null }], true);
      return;
    }
    pending = false;
    const steps = early;
    early = [];
    steps.forEach(receive);
  }

  function receive(step) {
    if (pending) {
      early.push(step);
      return;
    }
    if (conversion === null || step.id !== conversion) return;
    if (version !== null && step.version < version) return;
    version = step.version;
    if (step.lost) {
      view.clear();
      hasPages = false;
    }
    if (step.state !== "working" && exported && exported.path && exported.version !== version) {
      exported.old = true;
      showResult();
    }
    if (step.state === "working") {
      setState("working");
    } else if (step.state === "ready") {
      hasPages = true;
      setState("ready");
      view.show(step.version, step.pages);
      messages.show(step.messages);
      setText(alarm, "");
      setText(spoken, t("pageCount", { n: step.pages.length }));
    } else if (step.state === "failed") {
      fail(step.messages, step.lost);
    } else if (step.state === "cancelled") {
      const focused = document.activeElement === cancelButton;
      setState("cancelled");
      messages.show([]);
      setText(alarm, "");
      setText(spoken, t("cancelled"));
      if (focused) againButton.focus();
    }
  }

  /** The end comes back as a step, unless the conversion has just ended. */
  async function cancel() {
    const mine = sequence;
    // The request has to reach Rust before.
    await sent;
    if (mine !== sequence || state !== "working") return;
    backend.cancel().catch((error) => tell(String(error)));
  }

  function runAgain() {
    refresh();
    stage.focus({ preventScroll: true });
  }

  /** `stopped`: the file is no longer watched. */
  function fail(list, stopped) {
    setText(failureText, t(stopped ? "failed.stopped" : "failed.about"));
    againButton.hidden = !stopped;
    setState("failed");
    messages.show(list);
    const first = list.find((message) => message.level === "error");
    setText(alarm, first ? `${summary(list)}. ${first.text}` : t("failed"));
  }

  function setState(value) {
    // The time counts from the start, not from each step.
    if (value !== "working") {
      clearTimeout(long);
      long = 0;
      showCancel(false);
    } else if (!long) {
      long = setTimeout(showCancel, LONG, true);
    }
    state = value;
    clearTimeout(slow);
    if (value === "working" && hasPages) slow = setTimeout(showProgress, PATIENCE);
    else showProgress();
    placeholder.hidden = hasPages || value !== "working";
    failure.hidden = hasPages || (value !== "failed" && value !== "cancelled");
    if (value === "failed") setText(failureTitle, t("failed"));
    if (value === "cancelled") {
      setText(failureTitle, t("cancelled"));
      setText(failureText, t("cancelled.about"));
      againButton.hidden = false;
    }
    view.scroller.hidden = !hasPages;
    view.zoomBar.hidden = !hasPages;
    showExport();
  }

  function showCancel(visible) {
    // The keyboard does not lose its place.
    if (!visible && document.activeElement === cancelButton) stage.focus({ preventScroll: true });
    cancelButton.hidden = !visible;
  }

  function showProgress() {
    const busy = state === "working";
    const outdated = state === "failed" && hasPages;
    working.hidden = !busy;
    setText(status, busy && hasPages ? t("updating") : outdated ? t("outdated") : "");
    status.classList.toggle("bad", outdated);
    status.title = outdated ? t("outdated.about") : "";
    if (busy) setText(spoken, t(hasPages ? "updating" : "preparing"));
  }

  // --- Export ---

  function showExport() {
    exportButton.disabled = exporting || !hasPages || state === "failed";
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
    let done;
    try {
      // The last choices have to reach Rust before the export.
      await sent;
      await backend.exportPdf(path);
      done = { path, version, old: false };
    } catch (error) {
      done = { error: t("exportFailed", { error: String(error) }) };
    }
    exporting = false;
    if (from === file) exported = done;
    showResult();
    showExport();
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
    drop.hidden = step !== "over" || !file;
    empty.classList.toggle("over", step === "over");
    if (step !== "drop" || !paths || !paths.length) return;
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
  const listening = [backend.onPreview(receive), backend.onDrop(dropped)];

  leave = () => {
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("focus", loadTemplates);
    window.removeEventListener("focus", loadCommand);
    listening.forEach((one) => one.then((stop) => stop()));
    clearTimeout(slow);
    clearTimeout(long);
    forget();
    view.destroy();
  };

  showParts();
  setState("");
  messages.show([]);
  notice.hidden = true;
  if (context.problem) tell(context.problem);
  loadCommand();
  // The events are only sent once, so the listeners come first.
  Promise.all(listening).then(
    () => context.file && !file && openDocument(context.file),
    (error) => tell(String(error)),
  );
}
