// Start of the interface, and the list of the screens.

import * as backend from "./backend.js";
import { button } from "./dom.js";
import { asking } from "./editor/dialog.js";
import { templateSession } from "./editor/session.js";
import { leaveTemplate, notify } from "./editor/unsaved.js";
import { language, t } from "./i18n.js";
import * as convert from "./screens/convert.js";
import * as templates from "./screens/templates.js";

// Each one exports `id`, `title`, `mount(root, context)` and `unmount()`. `release()`
// is optional: it ends what is under way, and tells whether the screen can go.
const SCREENS = [convert, templates];

const root = document.getElementById("screen");
const bar = document.getElementById("screens");
let current = null;
let moving = false;

async function show(screen, context) {
  if (current === screen || moving) return;
  if (current && current.release) {
    moving = true;
    const free = await current.release();
    moving = false;
    if (!free) return;
  }
  if (current) current.unmount();
  root.textContent = "";
  current = screen;
  for (const tab of bar.children) {
    if (tab.dataset.id === screen.id) tab.setAttribute("aria-current", "page");
    else tab.removeAttribute("aria-current");
  }
  screen.mount(root, context);
}

/** The window waits for an answer, whatever the screen. */
async function closing({ session }) {
  if (asking()) return;
  try {
    await session.sync();
    if (await leaveTemplate(session, t("unsaved.quit"))) await backend.quit();
  } catch (error) {
    await notify(String(error));
  }
}

async function start() {
  document.documentElement.lang = language;
  // What the screens share. `file` is the open document, or the one to open.
  const context = { backend, version: "", templates: [], file: null, problem: null };
  // The template being edited, whatever the screen.
  context.session = templateSession(backend);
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
  backend.onClosing(() => closing(context)).catch(() => {});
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
