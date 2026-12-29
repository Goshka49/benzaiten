// Paths as they are shown. The real ones only come from Rust, and go back as is.

const MARKDOWN = /\.(md|markdown|txt)$/i;

export const isMarkdown = (path) => MARKDOWN.test(path);

// A backslash is an ordinary character in a name, except on Windows.
const separator = (path) => (path.startsWith("/") ? "/" : /[\\/]/);

export function fileName(path) {
  const parts = path.split(separator(path)).filter(Boolean);
  return parts.length ? parts[parts.length - 1] : path;
}

/** Folder of a file. */
export function parent(path) {
  const name = fileName(path);
  return path.slice(0, path.lastIndexOf(name)).replace(/(.)[\\/]$/, "$1");
}

/** The end of a long path, which tells more than its start. */
export function shortFolder(path) {
  const parts = path.split(separator(path)).filter(Boolean);
  if (parts.length <= 3) return path;
  return ["\u2026", ...parts.slice(-2)].join(path.startsWith("/") ? "/" : "\\");
}
