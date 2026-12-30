// What the user chooses for a document, besides the document.

import { button, h, icon, setText } from "./dom.js";
import { has, t } from "./i18n.js";
import { fileName, shortFolder } from "./paths.js";

// Names in their own language, as people look for them.
const LANGUAGES = [
  ["de", "Deutsch"],
  ["en", "English"],
  ["es", "Español"],
  ["fr", "Français"],
  ["it", "Italiano"],
  ["nl", "Nederlands"],
  ["nb", "Norsk bokmål"],
  ["pl", "Polski"],
  ["pt", "Português"],
  ["pt-BR", "Português (Brasil)"],
  ["ro", "Română"],
  ["fi", "Suomi"],
  ["sv", "Svenska"],
  ["da", "Dansk"],
  ["cs", "Čeština"],
  ["hu", "Magyar"],
  ["tr", "Türkçe"],
  ["el", "Ελληνικά"],
  ["ru", "Русский"],
  ["uk", "Українська"],
  ["ar", "العربية"],
  ["he", "עברית"],
  ["zh", "中文"],
  ["ja", "日本語"],
  ["ko", "한국어"],
].sort(([, a], [, b]) => a.localeCompare(b));

// PDF/A and PDF/UA together need the level "a" of the archive.
const STANDARDS = { a: ["a-2b"], ua: ["ua-1"], both: ["a-2a", "ua-1"] };
const TOC = { yes: true, no: false };
const OPEN_KEY = "options-open";
const OTHER = "other";

function field(label, control, about) {
  return h(
    "div",
    { class: "field" },
    h("label", { text: label, htmlFor: control.id }),
    h("div", { class: "select" }, control),
    ...(about ? [about] : []),
  );
}

function select(id, choices, onchange) {
  const element = h("select", { id, onchange });
  for (const [value, text, lang] of choices) {
    const option = h("option", { value, text });
    if (lang) option.lang = lang;
    element.append(option);
  }
  return element;
}

/**
 * `onChange()` is called after a choice, `pick.template()` and `pick.folder()`
 * give a path or `null`. `saved` is what `save()` gave.
 */
export function optionForm({ templates, pick, onChange, saved }) {
  let known = templates;
  // Folders chosen in this session.
  const folders = saved ? [...saved.folders] : [];
  const there = (one) => folders.includes(one) || known.some(({ name }) => name === one);
  let template = saved && there(saved.template) ? saved.template : null;
  let allow = saved ? saved.allow : [];

  const about = h("p", { class: "about", id: "template-about" });
  const templateSelect = select("template", [], onTemplate);
  templateSelect.setAttribute("aria-describedby", about.id);

  const changed = () => {
    count();
    onChange();
  };
  const toc = select(
    "toc",
    [["", t("asDocument")], ["yes", t("yes")], ["no", t("no")]],
    changed,
  );
  const lang = select(
    "lang",
    [["", t("detected")], ...LANGUAGES.map(([code, name]) => [code, name, code])],
    changed,
  );
  const standard = select(
    "standard",
    [["", t("asDocument")], ...Object.keys(STANDARDS).map((key) => [key, t(`standard.${key}`)])],
    changed,
  );
  const remote = h("input", { type: "checkbox", id: "remote", onchange: changed });
  remote.setAttribute("aria-describedby", "remote-about");
  const allowed = h("ul", { class: "folders" });
  const add = button({ text: t("addFolder"), class: "small", onclick: addFolder });

  const badge = h("span", { class: "badge" });
  const toggle = button({ class: "fold", onclick: () => open(more.hidden) });
  toggle.append(icon("chevron"), h("span", { class: "grow", text: t("options") }), badge);
  const more = h(
    "div",
    { class: "more", id: "more" },
    field(t("toc"), toc),
    field(t("language"), lang),
    field(t("standard"), standard),
    h(
      "div",
      { class: "field check" },
      remote,
      h("label", { text: t("remoteImages"), htmlFor: remote.id }),
      h("p", { class: "about", id: "remote-about", text: t("remoteImages.about") }),
    ),
    h(
      "div",
      { class: "field", role: "group", "aria-labelledby": "allowed-label" },
      h("span", { class: "label", id: "allowed-label", text: t("allowed") }),
      h("p", { class: "about", text: t("allowed.about") }),
      allowed,
      add,
    ),
  );
  toggle.setAttribute("aria-controls", more.id);

  const element = h(
    "div",
    { class: "options" },
    field(t("template"), templateSelect, about),
    toggle,
    more,
  );

  function open(value) {
    more.hidden = !value;
    toggle.setAttribute("aria-expanded", String(value));
    localStorage.setItem(OPEN_KEY, value ? "yes" : "no");
  }

  /** Says how many options are set, as they can be folded. */
  function count() {
    const set = [toc.value, lang.value, standard.value, remote.checked].filter(Boolean);
    const n = set.length + allow.length;
    setText(badge, n ? t("options.changed", { n }) : "");
  }

  function friendly({ name, origin }) {
    const key = `template.${name}`;
    return origin === "built-in" && has(key) ? t(key) : name;
  }

  function fillTemplates() {
    templateSelect.textContent = "";
    templateSelect.append(h("option", { value: "", text: t("template.byDocument") }));
    const group = (label, choices) => {
      if (!choices.length) return;
      const options = choices.map(([value, text]) => h("option", { value, text }));
      templateSelect.append(h("optgroup", { label }, ...options));
    };
    const from = (origin) =>
      known.filter((one) => one.origin === origin).map((one) => [`name:${one.name}`, friendly(one)]);
    group(t("template.builtIn"), from("built-in"));
    group(t("template.stored"), from("stored"));
    group(t("template.folders"), folders.map((path) => [`path:${path}`, fileName(path)]));
    templateSelect.append(h("option", { value: OTHER, text: t("template.other") }));
    showTemplate();
  }

  function showTemplate() {
    const one = known.find(({ name }) => name === template);
    templateSelect.value =
      template === null ? "" : folders.includes(template) ? `path:${template}` : `name:${template}`;
    let text = "";
    if (template === null) text = t("template.byDocument.about");
    else if (!one) text = shortFolder(template);
    else if (one.origin === "stored") text = t("template.stored.about");
    else if (has(`template.${template}.about`)) text = t(`template.${template}.about`);
    setText(about, text);
    about.title = template !== null && !one ? template : "";
  }

  async function onTemplate() {
    const { value } = templateSelect;
    if (value === OTHER) {
      // The list shows the current choice while the dialog is open.
      showTemplate();
      const path = await pick.template();
      if (!path || path === template) return;
      if (!folders.includes(path)) folders.push(path);
      template = path;
      fillTemplates();
    } else {
      template = value === "" ? null : value.slice("name:".length);
      showTemplate();
    }
    onChange();
  }

  function fillFolders() {
    allowed.textContent = "";
    for (const path of allow) {
      const remove = button({
        sign: "close",
        class: "tool",
        label: t("removeFolder", { name: path }),
        onclick: () => {
          allow = allow.filter((other) => other !== path);
          fillFolders();
          add.focus();
          changed();
        },
      });
      const name = h("span", { class: "grow", text: shortFolder(path), title: path });
      allowed.append(h("li", {}, name, remove));
    }
    allowed.hidden = allow.length === 0;
    count();
  }

  async function addFolder() {
    const path = await pick.folder();
    if (path) allowFolder(path);
  }

  function allowFolder(path) {
    if (!allow.includes(path)) allow = [...allow, path];
    fillFolders();
    onChange();
  }

  if (saved) {
    toc.value = saved.toc;
    lang.value = saved.lang;
    standard.value = saved.standard;
    remote.checked = saved.remoteImages;
  }
  open(localStorage.getItem(OPEN_KEY) === "yes");
  fillTemplates();
  fillFolders();

  return {
    element,

    /** The part of the request that comes from the form. */
    value: () => ({
      template,
      lang: lang.value || null,
      toc: toc.value in TOC ? TOC[toc.value] : null,
      standards: STANDARDS[standard.value] || [],
      remoteImages: remote.checked,
      allow,
    }),

    /** The state of the form, to make the same one again. */
    save: () => ({
      folders,
      template,
      allow,
      toc: toc.value,
      lang: lang.value,
      standard: standard.value,
      remoteImages: remote.checked,
    }),

    fix(fix) {
      if (fix.kind === "allow") return allowFolder(fix.folder);
      remote.checked = true;
      changed();
    },

    setTemplates(list) {
      if (JSON.stringify(list) === JSON.stringify(known)) return;
      known = list;
      const gone = template !== null && !there(template);
      if (gone) template = null;
      fillTemplates();
      if (gone) onChange();
    },

    /**
     * For another document. The template stays, since it is in sight. What can be
     * folded does not, above all the rights given to the last document.
     */
    reset() {
      toc.value = lang.value = standard.value = "";
      remote.checked = false;
      allow = [];
      fillFolders();
    },
  };
}
