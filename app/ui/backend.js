// The only file that calls Rust.

const { core, event } = window.__TAURI__;

export const start = () => core.invoke("start");
export const templates = () => core.invoke("templates");
export const pickDocument = () => core.invoke("pick_document");
export const pickTemplate = () => core.invoke("pick_template");
export const pickFolder = () => core.invoke("pick_folder");
export const pickOutput = () => core.invoke("pick_output");
export const preview = (request) => core.invoke("preview", { request });
export const cancel = () => core.invoke("cancel");
export const closeDocument = () => core.invoke("close_document");
export const exportPdf = (path) => core.invoke("export_pdf", { path });
export const openFile = (path) => core.invoke("open_file", { path });
export const showFile = (path) => core.invoke("show_file", { path });
export const commandState = () => core.invoke("command_state");
export const installCommand = (prompt, replace) =>
  core.invoke("install_command", { prompt, replace });

/** Address of the image of a page, counted from 0, with a width in pixels. */
export const pageUrl = (version, page, width) =>
  core.convertFileSrc(`${version}/${page}/${width}`, "page");

/** Calls back at each step of a conversion. Gives a promise of the way to stop. */
export const onPreview = (callback) => event.listen("preview", ({ payload }) => callback(payload));

/** Calls back when files are dragged over the window, or dropped. */
export const onDrop = (callback) => event.listen("drop", ({ payload }) => callback(payload));
