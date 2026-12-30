// The files of the template as texts.

import { button, h, setText } from "../dom.js";
import { t } from "../i18n.js";
import { fill, fit } from "./fields.js";

/** `name()` gives the file of the working copy that is shown. */
export function textArea(ctx, name, { id, label, hint, lines, code }) {
  const { session } = ctx;
  const input = h("textarea", { id, rows: lines, className: code ? "code" : "" });
  input.spellcheck = !code;
  if (code) input.setAttribute("wrap", "off");
  const problem = h("p", { class: "about bad", id: `${id}-problem` });
  input.setAttribute("aria-describedby", problem.id);
  // The file that the field holds, which can be left while a text is on its way.
  let shown = null;
  const key = () => `text:${shown}`;

  input.addEventListener("input", () => {
    const file = shown;
    if (!code) fit(input);
    session.later(key(), () => session.write(file, input.value));
  });
  input.addEventListener("change", () => session.now(key()));
  input.addEventListener("blur", update);

  function update() {
    const file = name();
    if (file !== shown) {
      if (shown) session.now(key());
      shown = file;
      input.dataset.fresh = "yes";
    }
    const refusal = session.refusal(key());
    const { error } = session.state();
    const isBroken = file === "template.yaml" && error;
    setText(problem, refusal ? refusal.error : isBroken ? ctx.clean(error) : "");
    problem.hidden = !problem.textContent;
    if (problem.hidden) input.removeAttribute("aria-invalid");
    else input.setAttribute("aria-invalid", "true");
    if (session.busy([key()]) || session.typing(key())) return;
    const fresh = input.dataset.fresh === "yes";
    if (document.activeElement === input && !fresh) return;
    input.dataset.fresh = "";
    const found = session.text(file);
    const text = refusal ? refusal.value : found ? found.text : "";
    if (input.value !== text) input.value = text;
    if (!code) fit(input);
  }

  return {
    element: h(
      "div",
      { class: "field setting" },
      h("div", { class: "head" }, h("label", { htmlFor: id, text: label })),
      ...(hint ? [h("p", { class: "about", text: hint })] : []),
      // A long text hides what is under it.
      ...(code ? [problem, input] : [input, problem]),
    ),
    input,
    update,
  };
}

/** The section with all the files. */
export function textFiles(ctx) {
  const { session } = ctx;
  const memory = session.memory();
  const names = () => session.state().texts.map((one) => one.name);
  const current = () => {
    const all = names();
    return all.includes(memory.text) ? memory.text : all[0];
  };
  const select = h("select", {
    id: "text-file",
    onchange: () => {
      memory.text = select.value;
      update();
    },
  });
  const area = textArea(ctx, current, {
    id: "text-content",
    label: t("texts.content"),
    lines: 18,
    code: true,
  });
  const element = h(
    "div",
    { class: "texts" },
    h("p", { class: "about words", text: t("texts.about") }),
    h(
      "div",
      { class: "field setting" },
      h("div", { class: "head" }, h("label", { htmlFor: select.id, text: t("texts.file") })),
      h("div", { class: "select" }, select),
    ),
    area.element,
  );

  function update() {
    fill(select, names().map((name) => [name, name]), current());
    area.update();
  }

  return {
    element,
    update,

    /** Shows a file, at the line of a key if there is one. */
    open(name, key) {
      memory.text = name;
      update();
      const { input } = area;
      const at = key ? input.value.search(new RegExp(`^[ \\t]*["']?${key}["']?[ \\t]*:`, "m")) : 0;
      const start = Math.max(at, 0);
      input.focus({ preventScroll: true });
      input.setSelectionRange(start, start);
      const line = input.value.slice(0, start).split("\n").length - 1;
      const height = parseFloat(getComputedStyle(input).lineHeight);
      input.scrollTop = Math.max(line - 2, 0) * height;
    },
  };
}
