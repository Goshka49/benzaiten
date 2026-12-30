// The forms, by subject. Rust tells which settings exist and what they accept: here are
// only their order and their texts.

import { t } from "../i18n.js";
import { field, flagOf, group, isSet, selector, words } from "./fields.js";
import { band, margins, sheet } from "./groups.js";

const NAVY = "#1a365d";
// Sizes of the headings of the report template.
const SIZES = ["1.7em", "1.4em", "1.25em", "1.1em", "1em", "1em"];
const ALERTS = {
  note: "#1f5fa8",
  tip: "#1f7a46",
  important: "#6d3fb3",
  warning: "#96640a",
  caution: "#b3261e",
};

const mainColor = (session) => session.value(["color"]) || NAVY;
// In brackets, after "Default".
const small = (key) => t(key).toLowerCase();
const yesNo = (value) => small(value ? "yes" : "no");

/** Look of a heading. `def` holds what is used without a value. */
function look(ctx, path, def = {}) {
  const at = (key, spec) => field(ctx, [...path, key], { label: t(`look.${key}`), ...spec });
  return group(
    "look",
    group("pairs", at("size", { def: def.size }), at("align")),
    at("color", { def: def.color }),
    group(
      "pairs",
      at("bold", { def: yesNo(def.bold) }),
      at("italic", { def: yesNo(false) }),
      at("uppercase", { def: yesNo(false) }),
      at("underline", { def: def.underline }),
    ),
    group("pairs", at("above", { def: def.above }), at("below", { def: def.below })),
    words(t("hint.lengths")),
  );
}

/** A part made again when another one is chosen in a list. */
function chosen(choice, make) {
  const parts = {};
  const holder = document.createElement("div");
  let current = null;
  return {
    element: group("chosen", choice, { element: holder, update() {} }).element,
    update() {
      choice.update();
      const { key } = choice;
      if (current !== key()) {
        current = key();
        if (!parts[current]) parts[current] = make(current);
        holder.textContent = "";
        holder.append(parts[current].element);
      }
      parts[current].update();
    },
  };
}

function levels(ctx) {
  const { session } = ctx;
  const memory = session.memory();
  const names = SIZES.map((_, index) => `level-${index + 1}`);
  const choice = selector({
    id: "heading-level",
    label: t("level"),
    choices: () => names.map((name, index) => [name, t("levelN", { n: index + 1 })]),
    value: () => memory.level,
    onChoose(value) {
      memory.level = value;
      part.update();
    },
  });
  choice.key = () => memory.level;
  const part = chosen(choice, (name) =>
    look(ctx, ["headings", name], {
      size: SIZES[names.indexOf(name)],
      color: (one) => one.value(["headings", "color"]) || one.value(["text-color"]) || "#000000",
      bold: true,
      // The setting of all the levels is for the first two.
      underline: (one) =>
        yesNo(/[12]$/.test(name) && flagOf(one.value(["headings", "underline"])) !== false),
      above: "1.6em",
      below: "1em",
    }),
  );
  return part;
}

function alerts(ctx) {
  const { session } = ctx;
  const memory = session.memory();
  const choice = selector({
    id: "alert-kind",
    label: t("alertKind"),
    choices: () => Object.keys(ALERTS).map((kind) => [kind, t(`alert.${kind}`)]),
    value: () => memory.alert,
    onChoose(value) {
      memory.alert = value;
      part.update();
    },
  });
  choice.key = () => memory.alert;
  const part = chosen(choice, (kind) => {
    const at = (key, spec) => field(ctx, ["alerts", kind, key], { label: t(`set.alerts.${key}`), ...spec });
    return group(
      "look",
      at("color", {
        def: (one) => one.value(["alerts", "color"]) || (kind === "note" ? mainColor(one) : ALERTS[kind]),
      }),
      at("background", { hint: t("hint.alertBackground") }),
      at("icon", {
        def: (one) => yesNo(flagOf(one.value(["alerts", "icon"])) !== false),
      }),
      at("title", { none: true, def: t(`alert.${kind}`) }),
    );
  });
  return part;
}

/** `[{ id, make }]`: `make()` gives the forms, once they are needed. */
export function sections(ctx) {
  const at = (path, spec) => field(ctx, path.split("."), spec);
  return [
    {
      id: "identity",
      make: () =>
        group(
          "forms",
          at("organization"),
          at("contact", { lines: 2 }),
          at("notice", { none: true, def: t("def.notice") }),
          at("logo", { image: true, def: small("none") }),
          at("color", { def: NAVY }),
          at("sidebar", { def: yesNo(true) }),
          at("watermark", { def: small("none"), hint: t("hint.watermark") }),
        ),
    },
    {
      id: "text",
      make: () =>
        group(
          "forms",
          at("font", { def: "IBM Plex Sans" }),
          ctx.fontButton(),
          group("pairs", at("font-size", { def: "10pt" }), at("justify", { def: yesNo(false) })),
          at("text-color", { def: "#000000" }),
          group("pairs", at("line-spacing", { def: "1.1" }), at("paragraph-spacing")),
          words(t("hint.spacing")),
        ),
    },
    {
      id: "headings",
      make: () =>
        group(
          "forms",
          group("pairs", at("numbering", { def: small("none") }), at("headings.underline", { def: yesNo(true) })),
          at("headings.color", { def: (session) => session.value(["text-color"]) || "#000000" }),
          at("headings.font", { def: (session) => fontOf(session.value(["font"])) }),
          levels(ctx),
        ),
    },
    {
      id: "page",
      make: () =>
        group(
          "forms",
          at("page.format", { def: "A4" }),
          margins(ctx),
          at("page.background", { image: true, def: small("none"), hint: t("hint.background") }),
          at("page.background-landscape", { image: true, def: small("none") }),
        ),
    },
    { id: "bands", make: () => group("forms", band(ctx, "header"), band(ctx, "footer")) },
    { id: "sheets", make: () => group("forms", sheet(ctx, "cover"), sheet(ctx, "last-page")) },
    {
      id: "toc",
      make: () =>
        group(
          "forms",
          at("toc", { def: yesNo(true) }),
          at("toc-title", { def: t("def.translated") }),
          look(ctx, ["toc-style"], { color: mainColor }),
        ),
    },
    {
      id: "table",
      make: () =>
        group(
          "forms",
          at("table.header-color", { def: small("none") }),
          at("table.header-text-color", { def: (session) => session.value(["text-color"]) || "#000000" }),
          at("table.border", { def: "#000000" }),
          at("table.border-width", { def: "0.75pt" }),
        ),
    },
    {
      id: "alerts",
      make: () => group("forms", at("alerts.icon", { def: yesNo(true) }), alerts(ctx)),
    },
  ];
}

const fontOf = (value) => (typeof value === "string" ? value : isSet(value) ? undefined : "IBM Plex Sans");
