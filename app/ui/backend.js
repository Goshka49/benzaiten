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
/** Gives the version of the pages that are in the PDF. */
export const exportPdf = (path) => core.invoke("export_pdf", { path });
export const openFile = (path) => core.invoke("open_file", { path });
export const showFile = (path) => core.invoke("show_file", { path });
export const commandState = () => core.invoke("command_state");
export const installCommand = (prompt, replace) =>
  core.invoke("install_command", { prompt, replace });

export const templateSchema = () => core.invoke("template_schema");
export const templateFonts = () => core.invoke("template_fonts");
export const openTemplate = (template) => core.invoke("open_template", { template });
export const createTemplate = (name, from) => core.invoke("create_template", { name, from });
export const templateState = () => core.invoke("template_state");
export const changeTemplate = (path, value) => core.invoke("change_template", { path, value });
export const writeTemplateText = (name, text) =>
  core.invoke("write_template_text", { name, text });
export const addTemplateFile = (kind) => core.invoke("add_template_file", { kind });
export const saveTemplate = (force) => core.invoke("save_template", { force });
export const closeTemplate = () => core.invoke("close_template");
export const showTemplate = () => core.invoke("show_template");
export const pickModel = () => core.invoke("pick_model");
export const sampleDocument = (lang) => core.invoke("sample_document", { lang });
export const quit = () => core.invoke("quit");

/** Address of the image of a page, counted from 0, with a width in pixels. */
export const pageUrl = (version, page, width) =>
  core.convertFileSrc(`${version}/${page}/${width}`, "page");

/** Calls back at each step of a conversion. Gives a promise of the way to stop. */
export const onPreview = (callback) => event.listen("preview", ({ payload }) => callback(payload));

/** Calls back when files are dragged over the window, or dropped. */
export const onDrop = (callback) => event.listen("drop", ({ payload }) => callback(payload));

/** Calls back when the user closes the window and something is not saved. */
export const onClosing = (callback) => event.listen("closing", () => callback());
