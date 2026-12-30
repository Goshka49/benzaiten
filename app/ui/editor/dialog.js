// A question over the window. The rest waits for the answer.

import { button, h } from "../dom.js";

let open = false;
let count = 0;

/** Whether a question waits for its answer. */
export const asking = () => open;

/**
 * Gives the `id` of the button chosen, or `null` for Escape. `buttons` are
 * `{ id, text, primary }`: the first one has the focus. `list` holds names to show.
 */
export function ask({ title, text, list = [], buttons }) {
  if (open) return Promise.resolve(null);
  open = true;
  count += 1;
  const before = document.activeElement;
  const others = [...document.body.children];

  return new Promise((resolve) => {
    const heading = h("h2", { id: `dialog-title-${count}`, text: title });
    const about = h("p", { id: `dialog-text-${count}`, text: text || "" });
    const row = h("div", { class: "answers" });
    const actions = buttons.map(({ id, text: label, primary }) =>
      button({ text: label, class: primary ? "primary" : "", onclick: () => close(id) }),
    );
    row.append(...actions);
    const box = h(
      "div",
      {
        class: "dialog",
        role: "alertdialog",
        "aria-modal": "true",
        "aria-labelledby": heading.id,
        "aria-describedby": about.id,
      },
      heading,
      about,
    );
    if (list.length) box.append(h("ul", {}, ...list.map((name) => h("li", { text: name }))));
    box.append(row);
    const veil = h("div", { class: "veil" }, box);

    function close(answer) {
      window.removeEventListener("keydown", onKey, true);
      document.removeEventListener("focusin", keep);
      veil.remove();
      others.forEach((other) => other.removeAttribute("aria-hidden"));
      open = false;
      if (before && before.isConnected) before.focus({ preventScroll: true });
      resolve(answer);
    }

    // Before the shortcuts of the screens, which wait too.
    function onKey(event) {
      event.stopPropagation();
      if (event.key === "Escape") {
        event.preventDefault();
        close(null);
      } else if (event.key === "Tab") {
        event.preventDefault();
        const at = actions.indexOf(document.activeElement);
        const next = at < 0 ? 0 : at + (event.shiftKey ? -1 : 1);
        actions[(next + actions.length) % actions.length].focus();
      } else if (event.ctrlKey || event.metaKey || event.key === "F5") {
        if (event.key.toLowerCase() !== "c") event.preventDefault();
      }
    }

    function keep(event) {
      if (!box.contains(event.target)) actions[0].focus();
    }

    others.forEach((other) => other.setAttribute("aria-hidden", "true"));
    document.body.append(veil);
    window.addEventListener("keydown", onKey, true);
    document.addEventListener("focusin", keep);
    actions[0].focus();
  });
}
