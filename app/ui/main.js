// Start of the interface, and the list of the screens.

import * as backend from "./backend.js";
import { button } from "./dom.js";
import { language, t } from "./i18n.js";
import * as convert from "./screens/convert.js";

// Each one exports `id`, `title`, `mount(root, context)` and `unmount()`.
const SCREENS = [convert];

const root = document.getElementById("screen");
const bar = document.getElementById("screens");
let current = null;

function show(screen, context) {
  if (current === screen) return;
  if (current) current.unmount();
  root.textContent = "";
  current = screen;
  for (const tab of bar.children) {
    if (tab.dataset.id === screen.id) tab.setAttribute("aria-current", "page");
    else tab.removeAttribute("aria-current");
  }
  screen.mount(root, context);
}

async function start() {
  document.documentElement.lang = language;
  // What the screens share. `file` is the open document, or the one to open.
  const context = { backend, version: "", templates: [], file: null, problem: null };
  try {
    Object.assign(context, await backend.start());
  } catch (error) {
    context.problem = String(error);
  }
  bar.setAttribute("aria-label", t("screens"));
  bar.hidden = SCREENS.length < 2;
  for (const screen of SCREENS) {
    const tab = button({ text: screen.title, onclick: () => show(screen, context) });
    tab.dataset.id = screen.id;
    bar.append(tab);
  }
  show(SCREENS[0], context);
}

// A file dropped on a web page would replace the interface. The drops that count
// come from Rust, with the paths of the files.
for (const name of ["dragover", "drop"]) {
  window.addEventListener(name, (event) => event.preventDefault());
}
// The menu of a web page has "Reload", which would close the document. It stays
// for a selected text, to copy it.
window.addEventListener("contextmenu", (event) => {
  if (String(window.getSelection()) === "") event.preventDefault();
});
// The keys of a browser that reload the page.
window.addEventListener("keydown", (event) => {
  const reload = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "r";
  if (event.key === "F5" || reload) event.preventDefault();
});

start();
