// Messages of a conversion: errors at once, the rest in one line that unfolds.

import { button, h, icon, setText } from "./dom.js";
import { t } from "./i18n.js";

const LEVELS = ["error", "warning", "note"];

/** "1 error, 2 warnings" */
export function summary(messages) {
  return LEVELS.map((level) => [level, messages.filter((m) => m.level === level).length])
    .filter(([, n]) => n > 0)
    .map(([level, n]) => t(level, { n }))
    .join(", ");
}

/** `onFix(fix)` changes the request. */
export function messagePanel(onFix) {
  // What the user asked for. Errors do not wait for it.
  let unfolded = false;
  let shown = "[]";

  const sign = h("span", { class: "sign" });
  const title = h("span", { class: "grow" });
  const toggle = button({ class: "fold", onclick: () => open(list.hidden, true) });
  toggle.append(sign, title, icon("chevron"));
  const list = h("ul", { id: "messages" });
  toggle.setAttribute("aria-controls", list.id);
  const element = h("section", { class: "messages", "aria-label": t("messages") }, toggle, list);

  function open(value, asked) {
    if (asked) unfolded = value;
    list.hidden = !value;
    toggle.setAttribute("aria-expanded", String(value));
  }

  function item({ level, text, fix }) {
    const row = h(
      "li",
      { class: level },
      icon(level),
      h("span", { class: "spoken", text: `${t(`level.${level}`)}: ` }),
      // The user has to see the folder that the button allows.
      h("p", { text }),
    );
    // Apart from the text, which can quote the document.
    if (fix && fix.folder) {
      const name = fix.folder.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, "\ufffd");
      row.querySelector("p").append(h("strong", { class: "folder", text: t("folderOf", { name }) }));
    }
    if (fix) {
      const allow = fix.kind === "allow";
      const action = button({
        text: t(allow ? "allowFolder" : "downloadImages"),
        class: "small",
        onclick: () => {
          // The next conversion tells whether it was enough.
          list.querySelectorAll("button").forEach((other) => (other.disabled = true));
          toggle.focus();
          onFix(fix);
        },
      });
      row.append(action);
    }
    return row;
  }

  return {
    element,

    show(messages) {
      const key = JSON.stringify(messages);
      const disabled = list.querySelector("button:disabled");
      element.hidden = messages.length === 0;
      // Nothing moves under the hand of the user when nothing changed.
      if (key === shown && !disabled) return;
      shown = key;
      const sorted = LEVELS.flatMap((level) => messages.filter((m) => m.level === level));
      list.textContent = "";
      list.append(...sorted.map(item));
      sign.textContent = "";
      if (sorted.length) sign.append(icon(sorted[0].level));
      element.dataset.level = sorted.length ? sorted[0].level : "";
      setText(title, summary(messages));
      open(unfolded || messages.some((m) => m.level === "error"), false);
    },

    /** Forgets what was unfolded, for another document. */
    clear() {
      unfolded = false;
      this.show([]);
    },
  };
}
