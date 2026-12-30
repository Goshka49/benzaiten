// The preview of a document, whatever the screen: steps of the conversion, pages,
// messages and notices.

import { button, h, icon, setText } from "./dom.js";
import { t } from "./i18n.js";
import { messagePanel, summary } from "./messages.js";
import { pageView } from "./pages.js";

// Below this time, a sign of work is only a flash.
const PATIENCE = 200;
// The same for the button that stops it.
const LONG = 1000;

const TEXTS = { cancelled: "cancelled.about", failed: "failed.about", stopped: "failed.stopped" };

/**
 * `request()` gives what to convert, and `onFix(fix)` changes it. `onStep(step)` is
 * called when a step arrives, before it is shown. `onState(usable)` tells whether the
 * pages are those of the last request that worked. `clean(text)` prepares a message.
 * `texts` replaces some of the texts.
 */
export function previewArea({ backend, request, onFix, onStep, onState, clean, texts }) {
  const words = { ...TEXTS, ...texts };
  // The conversion in progress: `null` as long as Rust has not given its id.
  let conversion = null;
  let version = null;
  let state = "";
  let hasPages = false;
  // The file is no longer watched.
  let stopped = false;
  let sent = Promise.resolve();
  let sequence = 0;
  let pending = false;
  // Steps that arrive before the id that they belong to.
  let early = [];
  let slow = 0;
  let long = 0;

  const view = pageView(backend.pageUrl);
  const messages = messagePanel(onFix);
  const status = h("span", { class: "state" });
  const spoken = h("p", { class: "spoken", role: "status" });
  const alarm = h("p", { class: "spoken", role: "alert" });
  const working = h("div", { class: "working", hidden: true });
  const cancelButton = button({
    text: t("cancel"),
    class: "small cancel",
    title: t("cancelTitle"),
    onclick: cancel,
  });
  const placeholder = h(
    "div",
    { class: "placeholder" },
    h("div", { class: "sheet" }, h("p", { text: t("preparing") })),
  );
  const failureTitle = h("h2");
  const failureText = h("p");
  const againButton = button({ text: t("again"), onclick: runAgain });
  const failure = h(
    "div",
    { class: "failure" },
    icon("document"),
    failureTitle,
    failureText,
    againButton,
  );
  // It has the focus when the button that had it goes away.
  const stage = h("div", { class: "stage", tabIndex: -1 }, view.scroller, placeholder, failure);
  const noticeText = h("span", { class: "grow" });
  const notice = h(
    "div",
    { class: "strip", role: "status", hidden: true },
    noticeText,
    button({ sign: "close", class: "tool", label: t("dismiss"), onclick: () => tell("") }),
  );
  const element = h(
    "main",
    { class: "area" },
    h("div", { class: "toolbar" }, view.counter, status, cancelButton, view.zoomBar),
    working,
    notice,
    stage,
    messages.element,
    spoken,
    alarm,
  );

  /** One line for the user. */
  function tell(text) {
    setText(noticeText, text);
    notice.hidden = !text;
  }

  function refresh() {
    sent = send();
  }

  /** Steps of the conversions before this point no longer count. */
  function forget() {
    sequence += 1;
    conversion = null;
    version = null;
    pending = false;
    early = [];
  }

  async function send() {
    forget();
    pending = true;
    const mine = sequence;
    setState("working");
    try {
      const given = await backend.preview(request());
      if (mine !== sequence) return;
      conversion = given;
    } catch (error) {
      if (mine !== sequence) return;
      pending = false;
      fail([{ level: "error", text: String(error), fix: null }], true);
      return;
    }
    pending = false;
    const steps = early;
    early = [];
    steps.forEach(receive);
  }

  function receive(step) {
    if (pending) {
      early.push(step);
      return;
    }
    if (conversion === null || step.id !== conversion) return;
    if (version !== null && step.version < version) return;
    version = step.version;
    if (step.lost) {
      view.clear();
      hasPages = false;
    }
    if (onStep) onStep(step);
    if (step.state === "working") {
      setState("working");
    } else if (step.state === "ready") {
      hasPages = true;
      setState("ready");
      view.show(step.version, step.pages);
      showMessages(step.messages);
      setText(alarm, "");
      setText(spoken, t("pageCount", { n: step.pages.length }));
    } else if (step.state === "failed") {
      fail(step.messages, step.lost);
    } else if (step.state === "cancelled") {
      const focused = document.activeElement === cancelButton;
      setState("cancelled");
      messages.show([]);
      setText(alarm, "");
      setText(spoken, t("cancelled"));
      if (focused) againButton.focus();
    }
  }

  function showMessages(list) {
    const shown = clean ? list.map((one) => ({ ...one, text: clean(one.text) })) : list;
    messages.show(shown);
    return shown;
  }

  /** The end comes back as a step, unless the conversion has just ended. */
  async function cancel() {
    const mine = sequence;
    // The request has to reach Rust before.
    await sent;
    if (mine !== sequence || state !== "working") return;
    backend.cancel().catch((error) => tell(String(error)));
  }

  function runAgain() {
    refresh();
    stage.focus({ preventScroll: true });
  }

  /** `lost`: the file is no longer watched. */
  function fail(list, lost) {
    setText(failureText, t(lost ? words.stopped : words.failed));
    againButton.hidden = !lost;
    setState("failed");
    stopped = Boolean(lost);
    const shown = showMessages(list);
    const first = shown.find((message) => message.level === "error");
    setText(alarm, first ? `${summary(shown)}. ${first.text}` : t("failed"));
  }

  function setState(value) {
    // The time counts from the start, not from each step.
    if (value !== "working") {
      clearTimeout(long);
      long = 0;
      showCancel(false);
    } else if (!long) {
      long = setTimeout(showCancel, LONG, true);
    }
    state = value;
    stopped = value === "cancelled";
    clearTimeout(slow);
    if (value === "working" && hasPages) slow = setTimeout(showProgress, PATIENCE);
    else showProgress();
    placeholder.hidden = hasPages || value !== "working";
    failure.hidden = hasPages || (value !== "failed" && value !== "cancelled");
    if (value === "failed") setText(failureTitle, t("failed"));
    if (value === "cancelled") {
      setText(failureTitle, t("cancelled"));
      setText(failureText, t(words.cancelled));
      againButton.hidden = false;
    }
    view.scroller.hidden = !hasPages;
    view.zoomBar.hidden = !hasPages;
    if (onState) onState(hasPages && value !== "failed");
  }

  function showCancel(visible) {
    // The keyboard does not lose its place.
    if (!visible && document.activeElement === cancelButton) stage.focus({ preventScroll: true });
    cancelButton.hidden = !visible;
  }

  function showProgress() {
    const busy = state === "working";
    const outdated = state === "failed" && hasPages;
    working.hidden = !busy;
    setText(status, busy && hasPages ? t("updating") : outdated ? t("outdated") : "");
    status.classList.toggle("bad", outdated);
    status.title = outdated ? t("outdated.about") : "";
    if (busy) setText(spoken, t(hasPages ? "updating" : "preparing"));
  }

  const listening = backend.onPreview(receive);

  /** Nothing on the screen, for another document. */
  function reset() {
    messages.clear();
    view.clear();
    hasPages = false;
    setState("");
  }

  setState("");
  messages.show([]);

  return {
    element,
    /** The events are only sent once: to wait for before the first request. */
    listening,
    refresh,
    forget,
    reset,
    tell,

    focus: () => view.scroller.focus({ preventScroll: true }),
    /** Resolves when Rust knows the last request. */
    sent: () => sent,
    version: () => version,
    /** Rust waits for a new request. */
    stopped: () => stopped,

    destroy() {
      listening.then((stop) => stop()).catch(() => {});
      clearTimeout(slow);
      clearTimeout(long);
      forget();
      view.destroy();
    },
  };
}
