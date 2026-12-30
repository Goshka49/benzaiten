// Texts of the interface, in English and in French. The messages of the engine
// stay in English.

const EN = {
  screens: "Screens",
  "convert.title": "Convert",
  open: "Open a Markdown file",
  dropHere: "Drop a Markdown file here",
  or: "or",
  emptyHint: "You see the pages at once, and they follow each change of the file.",
  dropToOpen: "Drop to open this file",
  oneAtATime: "One document is handled at a time: {name} is open, the other files are ignored.",
  notMarkdown: "This is not a Markdown file (.md, .markdown or .txt).",
  dismiss: "Dismiss",

  "command.install": "Install the md2pdf command",
  "command.install.about": "To use md2pdf in a terminal too. macOS can ask for your password.",
  "command.replace": "Replace the installed md2pdf command",
  "command.replace.about":
    "Another md2pdf is in /usr/local/bin. The one of this application takes its place, and then follows its updates.",
  "command.prompt": "md2pdf wants to install its command in /usr/local/bin.",
  "command.installed": "The command is installed: open a terminal and type md2pdf.",

  document: "Document",
  change: "Change…",
  close: "Close the document",
  template: "Template",
  "template.byDocument": "Chosen by the document",
  "template.byDocument.about": "The one named in the file, or else the standard one.",
  "template.builtIn": "Built-in",
  "template.stored": "Your templates",
  "template.folders": "Folders",
  "template.other": "Other folder…",
  "template.default": "Standard",
  "template.default.about": "Simple pages, without a cover.",
  "template.report": "Report",
  "template.report.about": "Cover, table of contents, header, footer and last page.",
  "template.stored.about": "From your templates.",

  options: "More options",
  "options.changed": { one: "{n} changed", other: "{n} changed" },
  toc: "Table of contents",
  asDocument: "As in the document",
  yes: "Yes",
  no: "No",
  language: "Language",
  detected: "Detected",
  standard: "PDF standard",
  "standard.a": "Archive (PDF/A-2b)",
  "standard.ua": "Accessible (PDF/UA-1)",
  "standard.both": "Archive and accessible",
  remoteImages: "Download web images",
  "remoteImages.about": "Otherwise the document uses no network.",
  allowed: "Other allowed folders",
  "allowed.about": "The document can read its own folder, and these ones.",
  addFolder: "Add a folder…",
  removeFolder: "Remove {name}",

  export: "Export PDF",
  exporting: "Exporting…",
  exported: "{name} is saved.",
  exportedBefore: "{name} was saved before the last change.",
  openPdf: "Open",
  showPdf: "Show in folder",
  exportFailed: "The PDF was not saved: {error}",

  pages: "Pages",
  page: "Page {n} of {total}",
  pageFailed: "This page could not be drawn.",
  pageCount: { one: "{n} page", other: "{n} pages" },
  preparing: "Preparing the pages…",
  updating: "Updating…",
  outdated: "Not up to date",
  "outdated.about": "The last change could not be converted: these pages are the previous ones.",
  cancel: "Cancel",
  cancelTitle: "Stop the conversion",
  cancelled: "Conversion cancelled",
  "cancelled.about": "The preview no longer follows the file. Changing an option also starts it again.",
  again: "Convert again",
  failed: "No preview",
  "failed.stopped": "See the message below. The preview no longer follows the file.",
  "failed.about": "See the messages below. The preview starts again when the file changes.",
  zoom: "Zoom",
  zoomOut: "Zoom out",
  zoomIn: "Zoom in",
  fitWidth: "Fit the width",
  actualSize: "Actual size",

  messages: "Messages",
  error: { one: "{n} error", other: "{n} errors" },
  warning: { one: "{n} warning", other: "{n} warnings" },
  note: { one: "{n} note", other: "{n} notes" },
  "level.error": "Error",
  "level.warning": "Warning",
  "level.note": "Note",
  allowFolder: "Allow this folder",
  folderOf: "Folder: {name}",
  downloadImages: "Download the images",
};

const FR = {
  screens: "Écrans",
  "convert.title": "Convertir",
  open: "Ouvrir un fichier Markdown",
  dropHere: "Déposez un fichier Markdown ici",
  or: "ou",
  emptyHint: "Les pages s’affichent aussitôt et suivent chaque modification du fichier.",
  dropToOpen: "Déposez pour ouvrir ce fichier",
  oneAtATime:
    "Un seul document à la fois\u00a0: {name} est ouvert, les autres fichiers sont ignorés.",
  notMarkdown: "Ce n’est pas un fichier Markdown (.md, .markdown ou .txt).",
  dismiss: "Masquer",

  "command.install": "Installer la commande md2pdf",
  "command.install.about":
    "Pour utiliser aussi md2pdf dans un terminal. macOS peut demander votre mot de passe.",
  "command.replace": "Remplacer la commande md2pdf installée",
  "command.replace.about":
    "Un autre md2pdf se trouve dans /usr/local/bin. Celui de cette application prend sa place, puis suit ses mises à jour.",
  "command.prompt": "md2pdf souhaite installer sa commande dans /usr/local/bin.",
  "command.installed": "La commande est installée\u00a0: ouvrez un terminal et tapez md2pdf.",

  document: "Document",
  change: "Changer…",
  close: "Fermer le document",
  template: "Modèle",
  "template.byDocument": "Choisi par le document",
  "template.byDocument.about": "Celui indiqué dans le fichier, sinon le modèle standard.",
  "template.builtIn": "Fournis",
  "template.stored": "Vos modèles",
  "template.folders": "Dossiers",
  "template.other": "Autre dossier…",
  "template.default": "Standard",
  "template.default.about": "Pages simples, sans page de garde.",
  "template.report": "Rapport",
  "template.report.about": "Page de garde, table des matières, en-tête, pied de page et dernière page.",
  "template.stored.about": "Parmi vos modèles.",

  options: "Plus d’options",
  "options.changed": { one: "{n} modifiée", other: "{n} modifiées" },
  toc: "Table des matières",
  asDocument: "Comme dans le document",
  yes: "Oui",
  no: "Non",
  language: "Langue",
  detected: "Détectée",
  standard: "Norme PDF",
  "standard.a": "Archivage (PDF/A-2b)",
  "standard.ua": "Accessible (PDF/UA-1)",
  "standard.both": "Archivage et accessible",
  remoteImages: "Télécharger les images du web",
  "remoteImages.about": "Sinon, le document n’utilise pas le réseau.",
  allowed: "Autres dossiers autorisés",
  "allowed.about": "Le document peut lire son propre dossier, et ceux-ci.",
  addFolder: "Ajouter un dossier…",
  removeFolder: "Retirer {name}",

  export: "Exporter en PDF",
  exporting: "Export en cours…",
  exported: "{name} est enregistré.",
  exportedBefore: "{name} a été enregistré avant la dernière modification.",
  openPdf: "Ouvrir",
  showPdf: "Voir le dossier",
  exportFailed: "Le PDF n’a pas été enregistré\u00a0: {error}",

  pages: "Pages",
  page: "Page {n} sur {total}",
  pageFailed: "Cette page n’a pas pu être affichée.",
  pageCount: { one: "{n} page", other: "{n} pages" },
  preparing: "Préparation des pages…",
  updating: "Mise à jour…",
  outdated: "Aperçu pas à jour",
  "outdated.about":
    "La dernière modification n’a pas pu être convertie\u00a0: ces pages sont les précédentes.",
  cancel: "Annuler",
  cancelTitle: "Arrêter la conversion",
  cancelled: "Conversion annulée",
  "cancelled.about":
    "L’aperçu ne suit plus le fichier. Changer une option relance aussi la conversion.",
  again: "Relancer la conversion",
  failed: "Pas d’aperçu",
  "failed.stopped": "Consultez le message ci-dessous. L’aperçu ne suit plus le fichier.",
  "failed.about":
    "Consultez les messages ci-dessous. L’aperçu reprend dès que le fichier change.",
  zoom: "Zoom",
  zoomOut: "Réduire",
  zoomIn: "Agrandir",
  fitWidth: "Ajuster à la largeur",
  actualSize: "Taille réelle",

  messages: "Messages",
  error: { one: "{n} erreur", other: "{n} erreurs" },
  warning: { one: "{n} avertissement", other: "{n} avertissements" },
  note: { one: "{n} remarque", other: "{n} remarques" },
  "level.error": "Erreur",
  "level.warning": "Avertissement",
  "level.note": "Remarque",
  allowFolder: "Autoriser ce dossier",
  folderOf: "Dossier : {name}",
  downloadImages: "Télécharger les images",
};

export const language = /^fr\b/i.test(navigator.language) ? "fr" : "en";
const TEXTS = language === "fr" ? FR : EN;

/** Text in the language of the user. `n` chooses between the singular and the plural. */
export function t(key, values = {}) {
  let text = TEXTS[key];
  if (typeof text === "object") {
    const single = language === "fr" ? values.n < 2 : values.n === 1;
    text = single ? text.one : text.other;
  }
  return text.replace(/\{(\w+)\}/g, (_, name) => values[name]);
}

export const has = (key) => key in TEXTS;

/** Number as a percentage: French has a space before the sign. */
export const percent = (value) =>
  `${Math.round(value * 100)}${language === "fr" ? "\u00a0" : ""}%`;
