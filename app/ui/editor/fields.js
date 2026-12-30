// The controls of the settings. What a setting accepts comes from Rust, by its kind:
// this file only chooses how to show it.

import { button, h, setText } from "../dom.js";
import { has, t } from "../i18n.js";

const PAPERS = [
  ["a3", "A3"],
  ["a4", "A4"],
  ["a5", "A5"],
  ["a6", "A6"],
  ["letter", "Letter"],
  ["legal", "Legal"],
];
const NUMBERINGS = [
  ["true", "1, 1.1, 1.1.1"],
  ["1.1.", "1., 1.1., 1.1.1."],
  ["I.1", "I, I.1, I.1.1"],
  ["A.1", "A, A.1, A.1.1"],
  ["I.A.1", "I, I.A, I.A.1"],
];
export const SIDES = ["left", "center", "right"];
export const PLACES = [
  "top left",
  "top center",
  "top right",
  "center left",
  "center",
  "center right",
  "bottom left",
  "bottom center",
  "bottom right",
];
const LENGTHS = ["size", "space", "side", "margins"];
const HEX = /^#?([0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
// Values of the lists that are not those of a setting.
const DEFAULT = "";
const NONE = " none";
const ADD = " add";

export const isSet = (value) => value !== undefined && value !== null;

/** `true` or `false`, also written as a text, or `undefined`. */
export function flagOf(value) {
  if (typeof value === "boolean") return value;
  if (typeof value !== "string") return undefined;
  const text = value.trim().toLowerCase();
  if (["true", "yes", "on"].includes(text)) return true;
  if (["false", "no", "off"].includes(text)) return false;
  return undefined;
}

/** A value of the file, for a line of text. */
export function shown(value) {
  const inside = (one) => (one !== null && typeof one === "object" ? "…" : String(one));
  let text = String(value);
  if (Array.isArray(value)) text = value.map(inside).join(", ");
  else if (value !== null && typeof value === "object") {
    text = Object.entries(value)
      .map(([key, one]) => t("pair", { name: key, value: inside(one) }))
      .join(", ");
  }
  return text.length > 90 ? `${text.slice(0, 90)}…` : text;
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

/** "left bottom" and "bottom left" are the same place. */
function placeOf(text) {
  const words = text.toLowerCase().split(/\s+/);
  const y = words.includes("top") ? "top" : words.includes("bottom") ? "bottom" : "center";
  const x = words.includes("left") ? "left" : words.includes("right") ? "right" : "center";
  return y === "center" && x === "center" ? "center" : `${y} ${x}`;
}

const sideOf = (text) => placeOf(text).split(" ").pop();

/** Inserts a text where the caret is, as if it was typed. */
export function insert(input, text) {
  input.focus();
  input.setRangeText(text, input.selectionStart, input.selectionEnd, "end");
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Gives the height of its text to a field. */
export function fit(area) {
  if (!area.offsetParent) return;
  area.style.height = "auto";
  area.style.height = `${area.scrollHeight + 2}px`;
}

/** Changes the choices only when they differ: the list can be unfolded. */
export function fill(select, choices, value) {
  const key = JSON.stringify(choices);
  if (select.dataset.choices !== key) {
    select.dataset.choices = key;
    select.textContent = "";
    select.append(...choices.map(([one, text]) => h("option", { value: one, text })));
  }
  select.value = value;
}

// --- Controls. Each one has `element`, the `inputs` that hold the value, `show(value)`
// and `takes(value)`, which tells whether it can show a value.

/** A list of choices. `choices(value)` are `[value, text]`, `of(value)` the one chosen. */
function choice({ id, commit, choices, of, to, takes, onAdd }) {
  let last = DEFAULT;
  const select = h("select", {
    id,
    onchange: async () => {
      if (select.value !== ADD) return commit(to(select.value));
      select.value = last;
      const name = await onAdd();
      if (name) commit(name);
    },
  });
  return {
    element: h("div", { class: "select" }, select),
    inputs: [select],
    takes,
    show(value) {
      last = isSet(value) ? of(value) : DEFAULT;
      fill(select, choices(value), last);
    },
  };
}

function flagControl(given) {
  const { empty } = given;
  return choice({
    ...given,
    choices: () => [
      [DEFAULT, empty()],
      ["true", t("yes")],
      ["false", t("no")],
    ],
    of: (value) => String(flagOf(value)),
    to: (value) => (value === DEFAULT ? null : value === "true"),
    takes: (value) => flagOf(value) !== undefined,
  });
}

/** Usual values, and the one of the file if it is another one. */
function usualControl(given, usual, normal, none) {
  const { empty } = given;
  return choice({
    ...given,
    choices(value) {
      const list = [[DEFAULT, empty()], ...usual];
      if (none || value === false) list.push([NONE, none || t("none")]);
      if (isSet(value) && value !== false && !list.some(([one]) => one === normal(value))) {
        list.push([normal(value), String(value)]);
      }
      return list;
    },
    of: (value) => (value === false ? NONE : normal(value)),
    to: (value) => (value === DEFAULT ? null : value === NONE ? false : value),
    takes: (value) => typeof value === "string" || value === false,
  });
}

function numberingControl(given) {
  const normal = (value) => {
    const flag = flagOf(value);
    return flag === undefined ? value : flag ? "true" : NONE;
  };
  // "Yes" is a value of its own, and not a pattern.
  const commit = (value) => given.commit(value === "true" ? true : value);
  const control = usualControl({ ...given, commit }, NUMBERINGS, normal, t("none"));
  control.takes = (value) => ["string", "boolean"].includes(typeof value);
  return control;
}

function imageControl(given) {
  const { ctx, empty, schema, spec } = given;
  return choice({
    ...given,
    choices(value) {
      const { files } = ctx.session.state();
      const list = [[DEFAULT, spec.choose ? t("chooseFile") : empty()]];
      if (schema.false || value === false) list.push([NONE, t("none")]);
      if (typeof value === "string" && !files.includes(value)) list.push([value, value]);
      return [...list, ...files.map((name) => [name, name]), [ADD, t("addFile")]];
    },
    of: (value) => (value === false ? NONE : value),
    to: (value) => (value === DEFAULT ? null : value === NONE ? false : value),
    takes: (value) => typeof value === "string" || value === false,
    onAdd: () => ctx.addFile("image"),
  });
}

/** `read(text)` gives the value of what is typed. */
function textControl({ id, ctx, key, commit, empty, spec, kind }) {
  const { session } = ctx;
  const single = !["text", "names", "texts", "any"].includes(kind);
  const input = single
    ? h("input", { type: "text", id })
    : h("textarea", { id, rows: spec.lines || 1 });
  input.spellcheck = !single;
  input.autocomplete = "off";
  if (kind === "fonts") input.setAttribute("list", "font-names");
  const read = () => {
    let text = single ? input.value.trim() : input.value;
    // The decimal comma.
    if (kind === "number" || LENGTHS.includes(kind)) text = text.replace(/^([+-]?\d*),(\d)/, "$1.$2");
    // The sign is easy to forget.
    if (kind === "color" && /^([0-9a-f]{3}|[0-9a-f]{6})$/i.test(text)) text = `#${text}`;
    return text.trim() === "" ? (spec.kept ? "" : null) : text;
  };
  const send = () => commit(read());
  input.addEventListener("input", () => {
    if (!single) fit(input);
    session.later(key, send);
  });
  input.addEventListener("change", () => session.now(key));
  if (!single) {
    input.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.isComposing || spec.lines) return;
      if (input.value.includes("\n")) return;
      event.preventDefault();
      session.now(key);
    });
  }
  return {
    element: input,
    inputs: [input],
    typed: true,
    takes: (value) => ["string", "number"].includes(typeof value),
    show(value) {
      const text = isSet(value) && value !== false ? String(value) : "";
      if (input.value !== text) input.value = text;
      input.placeholder = value === false ? t("none") : empty();
      if (!single) fit(input);
    },
  };
}

function colorControl(given) {
  const { ctx, key, commit, label, defaultValue } = given;
  const { session } = ctx;
  const text = textControl(given);
  const [input] = text.inputs;
  input.classList.add("hex");
  const palette = h("input", { type: "color", "aria-label": t("palette", { name: label }) });
  palette.title = t("palette", { name: label });
  palette.addEventListener("input", () => {
    input.value = palette.value;
    palette.classList.remove("unset");
    session.later(key, () => commit(palette.value));
  });
  palette.addEventListener("change", () => session.now(key));

  function paint(value) {
    const found = HEX.exec(String(value).trim());
    if (!found) return;
    let digits = found[1].toLowerCase();
    if (digits.length < 6) digits = [...digits].map((digit) => digit + digit).join("");
    palette.value = `#${digits.slice(0, 6)}`;
  }
  input.addEventListener("input", () => {
    paint(input.value);
    palette.classList.toggle("unset", !HEX.test(input.value.trim()));
  });

  return {
    element: h("div", { class: "color" }, palette, input),
    inputs: [input, palette],
    typed: true,
    takes: text.takes,
    show(value) {
      text.show(value);
      const color = isSet(value) && value !== false;
      const given = color ? value : defaultValue();
      paint(color || HEX.test(given) ? given : "#ffffff");
      palette.classList.toggle("unset", !color);
    },
  };
}

function controlOf(given) {
  const { kind, spec } = given;
  if (spec.image) return imageControl(given);
  if (kind === "flag") return flagControl(given);
  if (kind === "color") return colorControl(given);
  if (kind === "numbering") return numberingControl(given);
  if (kind === "paper") return usualControl(given, PAPERS, (value) => value.toLowerCase());
  if (kind === "align") {
    const values = spec.places ? PLACES : SIDES;
    const usual = values.map((one) => [one, t(`align.${one}`)]);
    return usualControl(given, usual, spec.places ? placeOf : sideOf);
  }
  return textControl(given);
}

const nothing = () => ({ element: document.createComment(""), update() {}, focus() {} });

/**
 * One setting, with its label. `spec` holds, all optional:
 * - `label`: its name; `hint`: a line under it;
 * - `def`: what is used without a value, or a function of the session that gives it;
 * - `none`: `false` removes what the template puts there;
 * - `lines`: height of a text of several lines; `places`: the alignment also goes from
 *   top to bottom; `image`: the value is a file; `choose`: such a file has no default;
 * - `kept`: an empty text is a value too, so there is no way back to the default one;
 * - `get`, `set` and `key`, for a setting that can be written in another form.
 */
export function field(ctx, path, spec = {}) {
  const schema = ctx.schemaOf(path);
  // Another version of Rust.
  if (!schema) return nothing();
  const { session } = ctx;
  const key = spec.key || path.join(".");
  const id = `set-${key.replace(/\W+/g, "-")}`;
  const label = spec.label || t(`set.${path.join(".")}`);
  const get = spec.get || (() => session.value(path));
  const set = spec.set || ((value) => session.change(path, value, key));
  // The user asked to replace a value that has no control.
  let replacing = false;

  const defaultValue = () => {
    if (session.state().code) return undefined;
    return typeof spec.def === "function" ? spec.def(session) : spec.def;
  };
  const empty = () => {
    if (spec.kept) return t("empty");
    const value = defaultValue();
    return value === undefined ? t("default") : t("defaultIs", { value });
  };

  function commit(value) {
    const now = get();
    const idle = !session.busy(path);
    if (idle && (value === null ? !isSet(now) : same(value, now))) return session.accept(key);
    set(value);
  }

  const control = controlOf({ ctx, id, key, commit, empty, defaultValue, spec, schema, label, kind: schema.kind });
  const [main] = control.inputs;

  const reset = button({
    text: t("reset"),
    class: "reset",
    onclick: () => {
      session.drop(key);
      replacing = false;
      control.show(undefined);
      commit(null);
      update();
      main.focus();
    },
  });
  reset.setAttribute("aria-label", t("resetOf", { name: label }));
  reset.title = t("reset.about");

  // For the values that a list already offers, there is no box.
  const canBeNone = !spec.image && (schema.kind === "color" || control.typed);
  const none = h("input", { type: "checkbox", id: `${id}-none` });
  none.addEventListener("change", () => {
    session.drop(key);
    if (none.checked) commit(false);
    else commit(null);
    update();
  });
  const noneBox = h(
    "div",
    { class: "none" },
    none,
    h("label", { htmlFor: none.id, text: t("none") }),
  );
  none.setAttribute("aria-label", t("noneOf", { name: label }));

  const line = h("div", { class: "value" }, control.element);
  if (canBeNone) line.append(noneBox);

  // A form that the control cannot show.
  const foreignText = h("p", { class: "about" });
  const foreign = h(
    "div",
    { class: "foreign" },
    foreignText,
    h(
      "div",
      { class: "row" },
      button({ text: t("seeText"), class: "small", onclick: () => ctx.openText(path) }),
      button({
        text: t("replace"),
        class: "small",
        onclick: () => {
          replacing = true;
          update();
          main.focus();
        },
      }),
    ),
  );

  const problem = h("p", { class: "about bad", id: `${id}-problem` });
  const hint = h("p", { class: "about", id: `${id}-hint`, text: spec.hint || "" });
  main.setAttribute("aria-describedby", `${hint.id} ${problem.id}`);
  const element = h(
    "div",
    { class: "field setting" },
    h("div", { class: "head" }, h("label", { htmlFor: id, text: label }), reset),
    line,
    foreign,
    problem,
    hint,
  );

  /** Follows the state, without a change under the hand of the user. */
  function update() {
    const stored = get();
    const refusal = session.refusal(key);
    const known = !isSet(stored) || stored === false || control.takes(stored);
    if (known) replacing = false;
    const isForeign = !known && !replacing && !refusal;
    line.hidden = isForeign;
    foreign.hidden = !isForeign;
    hint.hidden = !spec.hint || isForeign;
    if (isForeign) setText(foreignText, t("foreign", { value: shown(stored) }));
    reset.hidden =
      isForeign || spec.kept || (!isSet(stored) && !refusal && !session.typing(key));

    problem.hidden = !refusal;
    const about = has(`expect.${schema.kind}`) ? t(`expect.${schema.kind}`) : t("expect");
    setText(problem, refusal ? about : "");
    problem.title = main.title = refusal ? refusal.error : "";
    if (refusal) main.setAttribute("aria-invalid", "true");
    else main.removeAttribute("aria-invalid");

    if (session.busy(path) || session.typing(key)) return;
    const value = refusal ? refusal.value : known ? stored : undefined;
    if (canBeNone) {
      noneBox.hidden = !(schema.false || spec.none || stored === false);
      none.checked = value === false;
      control.inputs.forEach((input) => (input.disabled = value === false));
    }
    if (control.typed && document.activeElement === main) return;
    control.show(value);
  }
  // What was typed can differ from what was kept, by a space for example.
  main.addEventListener("blur", update);

  return { element, update, focus: () => main.focus() };
}

/** A list of choices that is not a setting, or not only one. */
export function selector({ id, label, choices, value, onChoose }) {
  const select = h("select", { id, onchange: () => onChoose(select.value) });
  const problem = h("p", { class: "about bad" });
  return {
    element: h(
      "div",
      { class: "field setting" },
      h("div", { class: "head" }, h("label", { htmlFor: id, text: label })),
      h("div", { class: "select" }, select),
      problem,
    ),
    problem(text, detail) {
      setText(problem, text);
      problem.hidden = !text;
      problem.title = detail || "";
    },
    update: () => fill(select, choices(), value()),
    focus: () => select.focus(),
  };
}

/** Parts side by side, or one under the other. */
export function group(className, ...parts) {
  return {
    element: h("div", { class: className }, ...parts.map((part) => part.element)),
    update: () => parts.forEach((part) => part.update()),
  };
}

/** A line of text between the settings. */
export const words = (text) => ({ element: h("p", { class: "about words", text }), update() {} });

/**
 * Buttons that put a field such as `$title$` in a text. `target()` gives the text field,
 * and `where()` tells the user which one it is.
 */
export function inserter(names, target, where) {
  const label = h("p", { class: "about" });
  const buttons = names.map((name) =>
    button({
      text: t(`field.${name}`),
      class: "chip",
      title: `$${name}$`,
      // The text field keeps its caret.
      onmousedown: (event) => event.preventDefault(),
      onclick: () => insert(target(), `$${name}$`),
    }),
  );
  return {
    element: h("div", { class: "inserter" }, label, h("div", { class: "chips" }, ...buttons)),
    update: () => setText(label, where()),
  };
}
