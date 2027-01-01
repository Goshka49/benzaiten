// The settings that can be written in several forms: margins, header and footer, cover
// and last page. The form that is in the file stays until the user chooses another one.

import { button, h } from "../dom.js";
import { t } from "../i18n.js";
import { field, flagOf, group, inserter, isSet, selector, shown, SIDES } from "./fields.js";
import { textArea } from "./texts.js";

const PICTURE = /\.(pdf|png|jpe?g|svg|webp|gif)$/i;
const isMap = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const isTypst = (value) => typeof value === "string" && /\.typ$/.test(value) && !value.includes("\n");

const BAND_FIELDS = [
  "title",
  "author",
  "date",
  "reference",
  "version",
  "organization",
  "notice",
  "logo",
  "page",
  "pages",
];
const SHEET_FIELDS = [
  "title",
  "subtitle",
  "author",
  "date",
  "reference",
  "version",
  "organization",
  "contact",
  "logo",
];

// What `make` gives when a form cannot be used.
const STAY = Symbol("stay");
// Forms that stay while they are filled in, even without a value.
const FILLED = ["same", "each", "image"];

/**
 * A setting whose form is chosen in a list. `modeOf(value)` names the form, `choices()`
 * gives those that can be chosen, `make(mode, value)` the value for one of them, or
 * `undefined` when it needs something more. `bodies` holds the controls of each form.
 */
function modes(ctx, path, { label, modeOf, choices, make, bodies }) {
  const { session } = ctx;
  const key = path.join(".");
  const get = () => session.value(path);
  const before = () => {
    const { modes: all } = session.memory();
    if (!all[key]) all[key] = {};
    return all[key];
  };
  // Chosen, but nothing is written yet.
  let wanted = null;
  let last = null;

  function mode() {
    const now = modeOf(get());
    if (now !== "default") wanted = null;
    // Its last value goes while the user is there: another one may come.
    else if (FILLED.includes(last) && holder.contains(document.activeElement)) wanted = last;
    last = now;
    return wanted || now;
  }

  async function choose(next) {
    // What was just typed in the form that goes, and may be refused.
    await session.flush();
    session.forget(path);
    const now = modeOf(get());
    if (isSet(get())) before()[now] = get();
    wanted = next === "default" ? null : next;
    if (next === "default") {
      if (isSet(get())) await session.change(path, null);
    } else if (next !== now) {
      const value = next in before() ? before()[next] : await make(next, get());
      if (value === STAY) wanted = null;
      else if (value !== undefined) await session.change(path, value);
      else if (isSet(get())) await session.change(path, null);
    }
    update();
  }

  const list = selector({
    id: `set-${key.replace(/\W+/g, "-")}`,
    label,
    choices() {
      const now = mode();
      const all = choices();
      const useful = (one) => one === now || one in before();
      // The forms that are only written by hand stay while they are of use.
      return [
        ...all,
        ...["typst", "other"]
          .filter(useful)
          .map((one) => [one, nameOf(one, one === now ? get() : before()[one])]),
      ];
    },
    value: mode,
    onChoose: choose,
  });

  function nameOf(one, value) {
    const content = isMap(value) ? value.content : value;
    return one === "typst" ? t("mode.typst", { name: content }) : t("mode.other", { value: shown(value) });
  }

  const holder = h("div", { class: "form" });
  let current = null;
  let body = null;

  function update() {
    const refusal = session.refusal(key);
    list.problem(refusal ? t("expect") : "", refusal && refusal.error);
    if (session.busy(path)) {
      if (body) body.update();
      return;
    }
    const now = mode();
    list.update();
    if (now !== current) {
      current = now;
      body = bodies[now] ? bodies[now]() : null;
      holder.textContent = "";
      if (body) holder.append(body.element);
      holder.hidden = !body;
    }
    if (body) body.update();
  }

  return { element: h("div", { class: "modes" }, list.element, holder), update };
}

/** For what is in a Typst file, or in a form that has no control. */
const inText = (ctx, path, about) => () => ({
  element: h(
    "div",
    { class: "foreign" },
    h("p", { class: "about", text: about }),
    button({ text: t("seeText"), class: "small", onclick: () => ctx.openText(path) }),
  ),
  update() {},
});

// --- Margins ---

const EDGES = ["top", "bottom", "left", "right"];
const OTHER_EDGES = ["inside", "outside", "x", "y", "rest"];

export function margins(ctx) {
  const path = ["page", "margins"];
  const { session } = ctx;

  const sides = (session) => flagOf(session.value(["sidebar"])) !== false;
  const defaults = {
    top: () => "2.4cm",
    bottom: () => "2.4cm",
    left: (session) => (sides(session) ? "2.2cm" : "2cm"),
    right: (session) => (sides(session) ? "1.3cm" : "2cm"),
  };

  function each() {
    const value = session.value(path);
    // Two of them take the place of the left and right ones, for a book.
    const others = OTHER_EDGES.filter((edge) => isMap(value) && edge in value);
    const edge = (name) =>
      field(ctx, [...path, name], {
        label: t(`edge.${name}`),
        def: others.length ? undefined : defaults[name],
      });
    return group("pairs", ...EDGES.map(edge), ...others.map(edge));
  }

  return modes(ctx, path, {
    label: t("set.page.margins"),
    modeOf: (value) => (!isSet(value) ? "default" : isMap(value) ? "each" : typeof value === "string" ? "same" : "other"),
    choices: () => [
      ["default", t("default")],
      ["same", t("mode.same")],
      ["each", t("mode.each")],
    ],
    make(mode, value) {
      if (mode === "each" && typeof value === "string") {
        return EDGES.reduce((all, edge) => ({ ...all, [edge]: value }), {});
      }
      if (mode === "same" && isMap(value)) return value.top || value.y || value.rest;
      return undefined;
    },
    bodies: {
      same: () => field(ctx, path, { label: t("mode.same.label"), hint: t("hint.length"), key: "page.margins.all" }),
      each,
      other: inText(ctx, path, t("mode.other.about")),
    },
  });
}

// --- Header and footer ---

// What the report template puts there.
const BANDS = {
  header: () => ({ left: "$logo$" }),
  footer: (session) => {
    const texts = ["$title$", "$notice$"];
    if (isSet(session.value(["organization"]))) texts.push("$organization$");
    return { center: texts.join(" | "), right: "$page$" };
  },
};

export function band(ctx, name) {
  const path = [name];
  const { session } = ctx;
  // A text alone is the one of the center.
  const zones = () => {
    const value = session.value(path);
    return isMap(value) ? value : isSet(value) ? { center: value } : {};
  };

  function areas() {
    const parts = SIDES.map((side) =>
      field(ctx, [name, side], {
        label: t(`area.${side}`),
        lines: 1,
        kept: true,
        get: () => zones()[side],
        set(value) {
          // Another area can be on its way: the form is the one that it leaves.
          const form = () => {
            const now = session.value(path);
            if (isMap(now)) return [[name, side], value];
            if (side === "center" && isSet(now)) return [path, value];
            return [path, { ...zones(), [side]: value }];
          };
          return session.change([name, side], value, `${name}.${side}`, form);
        },
      }),
    );
    let last = "center";
    const names = inserter(
      BAND_FIELDS,
      () => document.getElementById(`set-${name}-${last}`),
      () => t("insertIn", { name: t(`area.${last}`) }),
    );
    const body = group("areas", ...parts, names);
    body.element.addEventListener("focusin", ({ target }) => {
      const side = SIDES.find((one) => target.id === `set-${name}-${one}`);
      if (!side) return;
      last = side;
      names.update();
    });
    return body;
  }

  return modes(ctx, path, {
    label: t(`set.${name}`),
    modeOf(value) {
      if (!isSet(value)) return "default";
      if (value === false) return "none";
      if (isTypst(value)) return "typst";
      return isMap(value) || typeof value === "string" ? "areas" : "other";
    },
    choices: () => [
      ["default", t("default")],
      ["none", t("none")],
      ["areas", t("mode.areas")],
    ],
    make: (mode) => (mode === "none" ? false : BANDS[name](session)),
    bodies: {
      areas,
      typst: inText(ctx, path, t("mode.typst.about")),
      other: inText(ctx, path, t("mode.other.about")),
    },
  });
}

// --- Cover and last page ---

const START = {
  cover: "# $title$\n\n**$organization$**\n\n$author$\n\n$date$\n",
  "last-page": "**$organization$**\n",
};

export function sheet(ctx, name) {
  const path = [name];
  const { session } = ctx;
  const get = () => session.value(path);
  const part = (key) => {
    const value = get();
    if (isMap(value)) return isSet(value[key]) ? value[key] : undefined;
    if (typeof value !== "string") return undefined;
    return (key === "background") === PICTURE.test(value) ? value : undefined;
  };
  const isText = (value) => typeof value === "string" && /\.md$/.test(value);

  /** Changes a part, and writes a shorthand form in full when it has to. */
  const setPart = (key) => (value) => {
    // Another part can be on its way: the form is the one that it leaves.
    const form = () => {
      const now = get();
      if (isMap(now)) return [[name, key], value];
      if (key === "background" && (!isSet(now) || part("background"))) return [path, value];
      const full = typeof now === "string" ? { [PICTURE.test(now) ? "background" : "content"]: now } : {};
      if (PICTURE.test(String(now))) full.content = false;
      return [path, { ...full, [key]: value }];
    };
    return session.change([name, key], value, `${name}.${key}`, form);
  };

  const background = (spec) =>
    field(ctx, [name, "background"], {
      label: t("set.sheet.background"),
      image: true,
      def: t("none").toLowerCase(),
      get: () => part("background"),
      set: setPart("background"),
      ...spec,
    });
  const align = () =>
    field(ctx, [name, "align"], {
      label: t("set.sheet.align"),
      places: true,
      def: t("align.center").toLowerCase(),
      get: () => part("align"),
      set: setPart("align"),
    });

  function text() {
    const area = textArea(ctx, () => part("content"), {
      id: `text-${name}`,
      label: t("set.sheet.text"),
      hint: t("hint.markdown"),
      lines: 7,
    });
    const names = inserter(SHEET_FIELDS, () => area.input, () => t("insert"));
    return group("sheet-text", area, names, align(), background());
  }

  /** The Markdown file of this page: the usual one, or a new one. */
  async function textFile() {
    const file = `${name}.md`;
    if (session.text(file)) return file;
    return (await session.write(file, START[name])) ? file : null;
  }

  return modes(ctx, path, {
    label: t(`set.${name}`),
    modeOf(value) {
      if (!isSet(value)) return "default";
      if (typeof value === "boolean") return value ? "standard" : "none";
      const content = isMap(value) ? value.content : value;
      if (isMap(value) && content === false) return "image";
      if (isMap(value) && (!isSet(content) || content === true)) return "standard";
      if (isTypst(content)) return "typst";
      if (isText(content)) return "text";
      return !isMap(value) && typeof content === "string" && PICTURE.test(content) ? "image" : "other";
    },
    choices: () => [
      ["default", t(name === "cover" ? "mode.default.cover" : "mode.default.last-page")],
      ["none", t("none")],
      ["standard", t("mode.standard")],
      ["image", t("mode.image")],
      ["text", t("mode.text")],
    ],
    async make(mode, value) {
      if (mode === "none") return false;
      if (mode === "image") return undefined;
      const kept = {};
      // The image of a full page is not a background for something else.
      if (isMap(value) && value.content !== false) {
        for (const key of ["background", "margins"]) if (isSet(value[key])) kept[key] = value[key];
      }
      if (mode === "standard") return Object.keys(kept).length ? { ...kept, content: true } : true;
      const file = await textFile();
      if (file) return { ...kept, content: file, align: "center" };
      session.accept(`text:${name}.md`);
      ctx.tell(t("noTextFile", { name: `${name}.md` }));
      return STAY;
    },
    bodies: {
      standard: () => background(),
      image: () => background({ label: t("set.sheet.image"), choose: true, hint: t("hint.fullPage") }),
      text,
      typst: () => {
        const about = inText(ctx, path, t("mode.typst.about"))();
        return group("sheet-text", about, align(), background());
      },
      other: inText(ctx, path, t("mode.other.about")),
    },
  });
}
