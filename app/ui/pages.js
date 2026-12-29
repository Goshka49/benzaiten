// The pages of the preview: layout, zoom, and images loaded near the screen.

import { button, h, setText } from "./dom.js";
import { percent, t } from "./i18n.js";

// Pixels of the page in a point, at the actual size.
const POINT = 96 / 72;
const STEPS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4];
// A page as wide as a large screen is not comfortable to read.
const WIDEST_FIT = 1.5;
const MARGIN = 28;
const MAX_PIXELS = 4000;
const ZOOM_KEY = "zoom";
const RETRY = 600;

const mac = /mac/i.test(navigator.platform);
export const shortcut = (key) => (mac ? `\u2318${key}` : `Ctrl+${key}`);

const clamp = (value) => Math.min(Math.max(value, STEPS[0]), STEPS[STEPS.length - 1]);

function savedZoom() {
  const zoom = Number(localStorage.getItem(ZOOM_KEY));
  return zoom > 0 ? clamp(zoom) : null;
}

/** `pageUrl(version, page, width)` gives the address of an image. */
export function pageView(pageUrl) {
  // `null` follows the width of the window.
  let zoom = savedZoom();
  let scale = 1;
  let version = null;
  // `{ element, size, width, height, top, near, wanted, loading, tries }`
  let pages = [];
  let frame = 0;
  let timer = 0;

  const list = h("div", { class: "pages" });
  const scroller = h(
    "div",
    { class: "scroller", tabIndex: 0, role: "region", "aria-label": t("pages") },
    list,
  );
  const counter = h("span", { class: "counter" });
  const fit = button({
    sign: "width",
    class: "tool",
    label: t("fitWidth"),
    title: `${t("fitWidth")} (${shortcut("0")})`,
    onclick: () => setZoom(null),
  });
  const minus = button({
    sign: "minus",
    class: "tool",
    label: t("zoomOut"),
    title: `${t("zoomOut")} (${shortcut("-")})`,
    onclick: () => step(-1),
  });
  const level = button({
    text: percent(1),
    class: "tool level",
    title: t("actualSize"),
    onclick: () => setZoom(1),
  });
  const plus = button({
    sign: "plus",
    class: "tool",
    label: t("zoomIn"),
    title: `${t("zoomIn")} (${shortcut("+")})`,
    onclick: () => step(1),
  });
  const zoomBar = h(
    "div",
    { class: "zoom", role: "group", "aria-label": t("zoom") },
    fit,
    minus,
    level,
    plus,
  );

  const near = new IntersectionObserver(
    (entries) => {
      for (const { target, isIntersecting } of entries) {
        const page = pages[Number(target.dataset.page)];
        if (!page || page.element !== target) continue;
        page.near = isIntersecting;
        if (isIntersecting) load(page);
        else unload(page);
      }
    },
    { root: scroller, rootMargin: "100% 0px" },
  );

  function load(page) {
    const index = pages.indexOf(page);
    const width = Math.min(
      MAX_PIXELS,
      Math.max(1, Math.round(page.width * window.devicePixelRatio)),
    );
    const key = `${version}/${index}/${width}`;
    if (page.wanted === key) return;
    if (page.loading) page.loading.src = "";
    page.wanted = key;
    const image = new Image();
    page.loading = image;
    image.alt = "";
    image.draggable = false;
    image.decoding = "sync";
    image.src = pageUrl(version, index, width);
    // The old image stays until the new one can be drawn at once.
    const done = () => {
      if (page.wanted !== key) return;
      page.loading = null;
      if (image.naturalWidth > 0) {
        page.tries = 0;
        page.element.textContent = "";
        page.element.append(image);
      } else if (page.tries < 1) {
        page.tries += 1;
        page.wanted = null;
        setTimeout(() => page.near && load(page), RETRY);
      } else if (!page.element.firstChild) {
        page.element.append(h("p", { text: t("pageFailed") }));
      }
    };
    image.decode().then(done, done);
  }

  /** Images are large: only those near the screen are kept. */
  function unload(page) {
    if (page.loading) page.loading.src = "";
    page.loading = null;
    page.wanted = null;
    page.tries = 0;
    page.element.textContent = "";
  }

  /** Asks for the images at their new size, once the size is stable. */
  function reloadSoon() {
    clearTimeout(timer);
    timer = setTimeout(() => pages.forEach((page) => page.near && load(page)), 150);
  }

  /** Fits the ordinary pages: one in landscape does not make the others small. */
  function fitScale(room) {
    const widths = pages.map((page) => page.size.width).sort((a, b) => a - b);
    const usual = widths[Math.floor(widths.length / 2)];
    return clamp(Math.min(room / (usual * POINT), WIDEST_FIT));
  }

  /** First page that ends below the top of the screen, and what is above of it. */
  function anchor() {
    const y = scroller.scrollTop;
    const index = pages.findIndex((page) => page.top + page.height > y);
    if (index < 0 || y <= pages[index].top) return { index, before: index < 0 ? 0 : pages[index].top - y };
    return { index, part: (y - pages[index].top) / pages[index].height };
  }

  /** Runs a change of the pages or of their size, and stays at the same place. */
  function keepPlace(change) {
    const place = anchor();
    const middle = (scroller.scrollLeft + scroller.clientWidth / 2) / scroller.scrollWidth;
    change();
    layout();
    const page = pages[Math.min(place.index, pages.length - 1)];
    if (page) {
      scroller.scrollTop =
        place.part === undefined ? page.top - place.before : page.top + place.part * page.height;
    }
    scroller.scrollLeft = middle * scroller.scrollWidth - scroller.clientWidth / 2;
    count();
  }

  function layout() {
    if (!pages.length) return;
    // Read before the first change: after one, the browser lays out all the pages.
    const room = scroller.clientWidth - 2 * MARGIN;
    scale = zoom === null ? fitScale(room) : zoom;
    for (const page of pages) {
      const full = page.size.width * POINT * scale;
      page.width = Math.round(zoom === null ? Math.min(full, Math.max(room, 1)) : full);
      page.element.style.width = `${page.width}px`;
      page.element.style.height = `${Math.round((page.width * page.size.height) / page.size.width)}px`;
    }
    for (const page of pages) {
      page.top = page.element.offsetTop;
      page.height = page.element.offsetHeight;
    }
    setText(level.firstChild, percent(scale));
    level.setAttribute("aria-label", `${percent(scale)}, ${t("actualSize")}`);
    fit.setAttribute("aria-pressed", String(zoom === null));
    minus.disabled = scale <= STEPS[0];
    plus.disabled = scale >= STEPS[STEPS.length - 1];
  }

  function count() {
    if (!pages.length) return setText(counter, "");
    const { scrollTop, clientHeight, scrollHeight } = scroller;
    const middle = scrollTop + clientHeight / 2;
    let index = pages.findIndex((page) => page.top + page.height > middle);
    const atEnd = scrollTop > 0 && scrollTop + clientHeight >= scrollHeight - 2;
    if (index < 0 || atEnd) index = pages.length - 1;
    else if (scrollTop <= 0) index = 0;
    setText(counter, `${index + 1} / ${pages.length}`);
  }

  function setZoom(value) {
    if (!pages.length) return;
    zoom = value === null ? null : clamp(value);
    localStorage.setItem(ZOOM_KEY, zoom === null ? "fit" : String(zoom));
    keepPlace(() => {});
    reloadSoon();
  }

  /** To the next step of the list, from any size. */
  function step(way) {
    const next =
      way > 0
        ? STEPS.find((value) => value > scale + 0.005)
        : [...STEPS].reverse().find((value) => value < scale - 0.005);
    if (next) setZoom(next);
  }

  function onKey(event) {
    if (!(mac ? event.metaKey : event.ctrlKey) || event.altKey) return;
    // The digits need Shift on some keyboards.
    if (event.key === "+" || event.key === "=") step(1);
    else if (event.key === "-") step(-1);
    else if (event.key === "0" || event.code === "Digit0") setZoom(null);
    else return;
    event.preventDefault();
  }

  // A pinch on a touchpad arrives as a wheel with Ctrl.
  function onWheel(event) {
    if (!event.ctrlKey) return;
    event.preventDefault();
    const delta = Math.max(-40, Math.min(40, event.deltaY));
    setZoom(scale * Math.exp(-delta / 200));
  }

  function onScroll() {
    if (!frame) {
      frame = requestAnimationFrame(() => {
        frame = 0;
        count();
      });
    }
  }

  const resized = new ResizeObserver(() => {
    if (!pages.length || !scroller.clientWidth) return;
    keepPlace(() => {});
    reloadSoon();
  });

  scroller.addEventListener("scroll", onScroll, { passive: true });
  scroller.addEventListener("wheel", onWheel, { passive: false });
  window.addEventListener("keydown", onKey);
  // Another screen can have another density.
  window.addEventListener("resize", reloadSoon);
  resized.observe(scroller);

  return {
    scroller,
    counter,
    zoomBar,

    /** Shows a new version. The images of the old one stay until theirs come. */
    show(newVersion, sizes) {
      version = newVersion;
      keepPlace(() => {
        while (pages.length > sizes.length) {
          const page = pages.pop();
          near.unobserve(page.element);
          unload(page);
          page.element.remove();
        }
        sizes.forEach((size, index) => {
          if (pages[index]) {
            pages[index].size = size;
            pages[index].tries = 0;
          } else {
            const element = h("div", { class: "page", role: "img" });
            element.dataset.page = index;
            pages.push({ element, size, width: 0, height: 0, top: 0, near: false, wanted: null, loading: null, tries: 0 });
            list.append(element);
          }
          const label = t("page", { n: index + 1, total: sizes.length });
          pages[index].element.setAttribute("aria-label", label);
        });
      });
      for (const page of pages) {
        if (page.near) load(page);
        else near.observe(page.element);
      }
    },

    clear() {
      near.disconnect();
      pages.forEach(unload);
      pages = [];
      list.textContent = "";
      scroller.scrollTop = 0;
      count();
    },

    destroy() {
      this.clear();
      clearTimeout(timer);
      resized.disconnect();
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", reloadSoon);
    },
  };
}
