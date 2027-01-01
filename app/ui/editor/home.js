// Without an open template: those of the user, and how to make a new one.

import { button, h, icon, setText } from "../dom.js";
import { t } from "../i18n.js";
import { fileName } from "../paths.js";
import { fill } from "./fields.js";

const BUILT_IN = ["default", "report"];

// Names that Windows keeps, with any extension.
const KEPT = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])\s*(\.|$)/i;
const bytes = (text) => new TextEncoder().encode(text).length;

/**
 * What is wrong with the name of a new template, or an empty text. The rule is the one
 * of `check_name` in `src/template/draft.rs`, which has the last word.
 */
function nameProblem(name, templates) {
  if (!name) return t("name.empty");
  if (/[\\/<>:"|?*]/.test(name)) return t("name.signs");
  if (/^[.-]/.test(name)) return t("name.first");
  if (name.endsWith(".")) return t("name.last");
  if (KEPT.test(name)) return t("name.kept", { name });
  if (bytes(name) > 100) return t("name.long");
  if (/\p{Cc}/u.test(name)) return t("name.other");
  // Some systems do not tell the capitals from the others.
  const same = (other) => other.toLowerCase() === name.toLowerCase();
  const known = templates.find((one) => same(one.name));
  if (known && known.origin === "stored") return t("name.used", { name: known.name });
  if (known || BUILT_IN.some(same)) return t("name.builtIn", { name });
  return "";
}

/**
 * `open(template)` and `create(name, from)` do the work and reject with a text.
 * `pick(dialog)` opens one dialog at a time.
 */
export function homeView({ context, pick, open, create }) {
  const { backend } = context;
  let busy = false;
  let model = null;
  // The name is checked once there is something to say about it.
  let asked = false;

  const notice = h("p", { class: "notice", role: "alert" });
  const list = h("ul", { class: "choices" });
  const none = h("p", { class: "about", text: t("noTemplates") });
  const otherButton = button({ text: t("openFolder"), class: "small", onclick: openFolder });

  const name = h("input", { type: "text", id: "new-name", autocomplete: "off", spellcheck: false });
  const problem = h("p", { class: "about bad", id: "new-name-problem", role: "status" });
  name.setAttribute("aria-describedby", problem.id);
  name.addEventListener("input", () => showProblem());

  const start = (value, checked) =>
    h("input", { type: "radio", name: "start", id: `start-${value}`, value, checked: Boolean(checked), onchange: showStart });
  const blank = start("blank", true);
  const copy = start("template");
  const office = start("office");
  const source = h("select", {
    id: "start-source",
    "aria-label": t("start.template"),
    onchange: showStart,
  });
  const modelButton = button({ text: t("chooseModel"), class: "small", onclick: chooseModel });
  const modelName = h("span", { class: "model" });
  const createButton = button({ text: t("create"), class: "primary" });
  createButton.type = "submit";

  const line = (radio, text, about, ...more) =>
    h(
      "div",
      { class: "start" },
      radio,
      h(
        "div",
        { class: "grow" },
        h("label", { htmlFor: radio.id, text }),
        h("p", { class: "about", text: about }),
        ...more,
      ),
    );
  const copyMore = h("div", { class: "select" }, source);
  const officeMore = h("div", { class: "row" }, modelButton, modelName);
  const form = h(
    "form",
    { class: "new", noValidate: true, onsubmit: submit },
    h("h2", { text: t("newTemplate") }),
    h(
      "div",
      { class: "field" },
      h("label", { htmlFor: name.id, text: t("name") }),
      name,
      problem,
    ),
    h(
      "div",
      { class: "field", role: "radiogroup", "aria-labelledby": "start-label" },
      h("span", { class: "label", id: "start-label", text: t("start") }),
      line(blank, t("start.blank"), t("start.blank.about")),
      line(copy, t("start.template"), t("start.template.about"), copyMore),
      line(office, t("start.office"), t("start.office.about"), officeMore),
    ),
    createButton,
  );

  const element = h(
    "main",
    { class: "home" },
    h(
      "div",
      { class: "column" },
      notice,
      h("h1", { text: t("template.stored") }),
      list,
      none,
      otherButton,
      h("p", { class: "about", text: t("builtIn.about") }),
      form,
    ),
  );

  const stored = () => context.templates.filter((one) => one.origin === "stored");

  function showTemplates() {
    list.textContent = "";
    list.append(
      ...stored().map((one) => {
        const item = button({ class: "item", onclick: () => run(() => open(one.name)) });
        item.append(icon("document"), h("span", { class: "grow", text: one.name }), icon("chevron"));
        return h("li", {}, item);
      }),
    );
    const isEmpty = stored().length === 0;
    list.hidden = isEmpty;
    none.hidden = !isEmpty;
    copy.disabled = isEmpty;
    if (isEmpty && copy.checked) blank.checked = true;
    const value = source.value;
    fill(source, stored().map((one) => [one.name, one.name]), value);
    if (source.selectedIndex < 0) source.selectedIndex = 0;
    showStart();
    if (asked || name.value) showProblem();
  }

  async function loadTemplates() {
    try {
      const templates = await backend.templates();
      if (JSON.stringify(templates) === JSON.stringify(context.templates)) return;
      context.templates = templates;
      showTemplates();
    } catch (error) {
      setText(notice, String(error));
    }
  }

  function showStart() {
    copyMore.hidden = !copy.checked;
    officeMore.hidden = !office.checked;
  }

  function showProblem() {
    const text = nameProblem(name.value.trim(), context.templates);
    // An empty field says nothing before the first try.
    setText(problem, asked || name.value.trim() ? text : "");
    if (problem.textContent) name.setAttribute("aria-invalid", "true");
    else name.removeAttribute("aria-invalid");
    return text;
  }

  async function chooseModel() {
    const path = await pick(backend.pickModel);
    if (!path) return;
    model = path;
    setText(modelName, fileName(path));
    modelName.title = path;
    setText(notice, "");
    if (!name.value.trim()) {
      name.value = fileName(path).replace(/\.\w+$/, "");
      showProblem();
    }
  }

  async function openFolder() {
    const path = await pick(backend.pickTemplate);
    if (path) run(() => open(path));
  }

  function submit(event) {
    event.preventDefault();
    asked = true;
    if (showProblem()) return name.focus();
    let from = null;
    if (copy.checked) from = { kind: "template", name: source.value };
    if (office.checked) {
      if (!model) {
        setText(notice, t("noModel"));
        return modelButton.focus();
      }
      from = { kind: "office", path: model };
    }
    run(() => create(name.value.trim(), from));
  }

  /** One thing at a time. The import of a document can take a while. */
  async function run(task) {
    if (busy) return;
    busy = true;
    setText(notice, "");
    element.classList.add("busy");
    element.setAttribute("aria-busy", "true");
    createButton.disabled = true;
    try {
      await task();
    } catch (error) {
      setText(notice, String(error));
      element.scrollTop = 0;
    } finally {
      busy = false;
      element.classList.remove("busy");
      element.removeAttribute("aria-busy");
      createButton.disabled = false;
    }
  }

  showTemplates();
  loadTemplates();

  return {
    element,
    loadTemplates,
    busy: () => busy,
    tell: (text) => setText(notice, text),
    focus: () => (list.querySelector("button") || otherButton).focus({ preventScroll: true }),
  };
}
