// Small helpers to build the page. Texts are always set as texts, never as HTML.

const SVG = "http://www.w3.org/2000/svg";

// Drawn with lines, on a square of 16.
const ICONS = {
  document: ["M4 1.75h5L12.5 5.25v9H4z", "M9 1.75v3.5h3.5"],
  close: ["M4 4l8 8", "M12 4l-8 8"],
  minus: ["M3.5 8h9"],
  plus: ["M3.5 8h9", "M8 3.5v9"],
  width: ["M2 3v10", "M14 3v10", "M4.5 8h7", "M6.5 6l-2 2 2 2", "M9.5 6l2 2-2 2"],
  chevron: ["M6 4l4 4-4 4"],
  check: ["M3 8.5l3.25 3.25L13 4.75"],
  error: ["M8 1.75a6.25 6.25 0 1 0 0 12.5a6.25 6.25 0 1 0 0-12.5", "M8 4.75v4", "M8 11v.25"],
  warning: ["M8 2.25L14.5 13.5h-13z", "M8 6.5v3.25", "M8 11.5v.25"],
  note: ["M8 1.75a6.25 6.25 0 1 0 0 12.5a6.25 6.25 0 1 0 0-12.5", "M8 7.25v4", "M8 4.75v.25"],
};

/** New element. `props` are its properties, or attributes when there is a dash. */
export function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name === "class") element.className = value;
    else if (name === "text") element.textContent = value;
    else if (name === "role" || name.includes("-")) element.setAttribute(name, value);
    else element[name] = value;
  }
  element.append(...children);
  return element;
}

export function icon(name) {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("class", `icon icon-${name}`);
  svg.setAttribute("aria-hidden", "true");
  for (const line of ICONS[name]) {
    const path = document.createElementNS(SVG, "path");
    path.setAttribute("d", line);
    svg.append(path);
  }
  return svg;
}

/** New button. The Tab key of WebKit skips those without an explicit `tabIndex`. */
export function button({ text, sign, label, ...props }) {
  const element = h("button", { type: "button", tabIndex: 0, ...props });
  if (sign) element.append(icon(sign));
  if (text) element.append(h("span", { text }));
  if (label) {
    element.setAttribute("aria-label", label);
    if (!element.title) element.title = label;
  }
  return element;
}

/** Changes a text only when it differs: a screen reader reads each change. */
export function setText(element, text) {
  if (element.textContent !== text) element.textContent = text;
}
