// The templates of the user: a list, then the editor of the one that is open, with its
// pages. Rust keeps what is not saved: this screen can go and come back.

import { h } from "../dom.js";
import { asking } from "../editor/dialog.js";
import { homeView } from "../editor/home.js";
import { editorPanel } from "../editor/panel.js";
import { leaveTemplate, notify, saveTemplate } from "../editor/unsaved.js";
import { language, t } from "../i18n.js";
import { fileName, isMarkdown } from "../paths.js";
import { previewArea } from "../preview.js";

export const id = "templates";
export const title = t("templates.title");

let current = null;

export const release = () => current.release();

export function unmount() {
  if (current) current.leave();
  current = null;
}

export function mount(root, context) {
  const { backend, session } = context;
  let gone = false;
  // One dialog of the system at a time.
  let picking = false;
  let saving = false;
  let schema = null;
  // Path of the example document.
  let sample = null;

  let home = null;
  let panel = null;
  let preview = null;
  let shown = null;

  const drop = h("div", { class: "drop", hidden: true }, h("p", { text: t("dropToPreview") }));
  const holder = h("div", { class: "holder" });
  root.append(h("div", { class: "templates" }, holder, drop));

  async function pick(dialog) {
    if (picking) return null;
    picking = true;
    try {
      return await dialog();
    } catch (error) {
      tell(String(error));
      return null;
    } finally {
      picking = false;
    }
  }

  function tell(text) {
    if (preview) preview.tell(text);
    else if (home) home.tell(text);
  }

  // --- Home ---

  function showHome(focused) {
    clear();
    document.title = "Benzaiten";
    home = homeView({
      context,
      pick,
      open: async (template) => {
        await session.open(template);
        await showEditor(true);
      },
      create: async (name, from) => {
        await session.create(name, from);
        await showEditor(true);
      },
    });
    holder.append(home.element);
    if (focused) home.focus();
  }

  function clear() {
    if (preview) preview.destroy();
    home = panel = preview = shown = null;
    holder.textContent = "";
  }

  // --- Editor ---

  async function showEditor(focused) {
    if (!schema) schema = await backend.templateSchema();
    if (gone) return;
    clear();
    const { name, folder } = session.state();
    shown = session.state();
    document.title = `${name} - Benzaiten`;
    // The working copy is not a place that the user knows.
    const clean = (text) => text.split(`${folder}/`).join("").split(`${folder}\\`).join("");
    preview = previewArea({
      backend,
      request,
      onFix,
      clean,
      texts: { cancelled: "editor.cancelled", failed: "editor.failed", stopped: "editor.stopped" },
    });
    panel = editorPanel({
      context,
      schema,
      pick,
      tell,
      clean,
      on: {
        close,
        save,
        show: () => backend.showTemplate().catch((error) => tell(String(error))),
        example(value) {
          session.memory().example = value;
          showDocument();
        },
        async document() {
          const path = await pick(backend.pickDocument);
          if (path) openDocument(path);
        },
      },
    });
    holder.append(h("div", { class: "opened" }, panel.element, preview.element));
    panel.update();
    if (focused) panel.focus();
    // The events are only sent once, so the listener comes first.
    await preview.listening;
    await showDocument();
  }

  const withDocument = () => context.file && !session.memory().example;

  function request() {
    const { allow, remoteImages } = session.memory();
    return {
      path: withDocument() ? context.file : sample,
      template: session.state().folder,
      lang: null,
      toc: null,
      standards: [],
      remoteImages,
      allow,
    };
  }

  /**
   * The rights given to a document are for this one only. Those of the other screen
   * count again when they change there: one can be taken back.
   */
  function takeRights() {
    const memory = session.memory();
    const path = withDocument() ? context.file : null;
    const { left } = context;
    const given = path !== null && left && left.file === path ? left.form : null;
    const from = JSON.stringify([path, given && given.allow, given && given.remoteImages]);
    if (memory.from === from) return;
    memory.from = from;
    // Its messages have buttons that would give rights to the next one.
    preview.forget();
    preview.reset();
    memory.allow = given ? given.allow : [];
    memory.remoteImages = given ? given.remoteImages : false;
  }

  /** The engine then follows the changes of the template by itself. */
  async function showDocument() {
    const mine = preview;
    takeRights();
    panel.update();
    tell("");
    if (!withDocument() && !sample) {
      try {
        sample = await backend.sampleDocument(language);
      } catch (error) {
        return tell(String(error));
      }
    }
    if (preview === mine && session.state()) preview.refresh();
  }

  function openDocument(path) {
    context.file = path;
    session.memory().example = false;
    showDocument();
  }

  function onFix(fix) {
    const memory = session.memory();
    if (fix.kind === "allow") {
      if (!memory.allow.includes(fix.folder)) memory.allow = [...memory.allow, fix.folder];
    } else {
      memory.remoteImages = true;
    }
    preview.refresh();
  }

  function changed() {
    const state = session.state();
    if (!panel || !state) return;
    panel.update();
    const isNew = state !== shown;
    shown = state;
    // The engine no longer follows the template.
    if (isNew && preview.stopped()) preview.refresh();
  }

  async function save() {
    if (saving || !session.dirty() || asking()) return;
    saving = true;
    panel.saving(true);
    try {
      if (await saveTemplate(session)) tell("");
    } catch (error) {
      tell(t("saveFailed", { error: String(error) }));
    }
    saving = false;
    if (panel) panel.saving(false);
  }

  async function close() {
    if (saving || picking || asking()) return;
    if (!(await leaveTemplate(session, t("unsaved.close")))) return;
    try {
      // The engine first: it reads the files of the working copy.
      preview.forget();
      await backend.closeDocument();
      await session.close();
    } catch (error) {
      return notify(String(error));
    }
    showHome(true);
  }

  // --- Events ---

  function dropped({ state: step, paths }) {
    drop.hidden = step !== "over" || !panel || asking();
    if (step !== "drop" || !paths || !paths.length || asking()) return;
    const path = paths.find(isMarkdown);
    if (!path) return tell(t("notMarkdown"));
    if (!panel) return tell(t("openFirst"));
    openDocument(path);
    if (paths.length > 1) tell(t("oneAtATime", { name: fileName(path) }));
  }

  function onKey(event) {
    if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey) return;
    if (event.key.toLowerCase() !== "s") return;
    event.preventDefault();
    if (panel && !event.repeat) save();
  }

  function onFocus() {
    if (home) home.loadTemplates();
  }

  window.addEventListener("keydown", onKey);
  window.addEventListener("focus", onFocus);
  const unwatch = session.watch(changed);
  const dropping = backend.onDrop(dropped);
  dropping.catch((error) => tell(String(error)));

  current = {
    /** What was typed reaches Rust, and nothing is converted for no one. */
    async release() {
      if (picking || saving || (home && home.busy())) return false;
      if (!panel) return true;
      await session.flush();
      preview.forget();
      // The other screen asks for its own document.
      await backend.closeDocument().catch(() => {});
      return true;
    },

    leave() {
      gone = true;
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("focus", onFocus);
      unwatch();
      dropping.then((stop) => stop()).catch(() => {});
      clear();
    },
  };

  async function start() {
    try {
      await session.sync();
      if (gone) return;
      if (session.state()) await showEditor(false);
      else showHome(false);
    } catch (error) {
      if (gone) return;
      showHome(false);
      tell(String(error));
    }
  }
  start();
}
