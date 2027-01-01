// The template being edited. Rust keeps the working copy: here is its last state, and
// the changes on their way to it, one after the other.

// A field is sent once the user stops typing.
const QUIET = 400;

const isMap = (value) => value !== null && typeof value === "object" && !Array.isArray(value);
const starts = (path, start) => start.every((key, index) => path[index] === key);
/** Whether one of these settings holds the other, or is the same. */
const related = (a, b) => starts(a, b) || starts(b, a);
const SETTINGS = "text:template.yaml";

/** What the screen remembers of a template, besides its settings. */
const newMemory = () => ({
  section: "identity",
  level: "level-1",
  alert: "note",
  text: null,
  // Values that a choice replaced, to find them again: by field, then by choice.
  modes: {},
  // What the preview shows: the example, or the document of the user.
  example: false,
  // The document and the rights that these two come from.
  from: null,
  allow: [],
  remoteImages: false,
  notes: [],
});

export function templateSession(backend) {
  let state = null;
  let memory = newMemory();
  let queue = Promise.resolve();
  // Paths of the settings on their way.
  const moving = [];
  // By field: `{ timer, task }` for what is typed, `{ path, value, error }` for what is
  // refused.
  const typed = new Map();
  const refused = new Map();
  const listeners = new Set();

  function emit() {
    listeners.forEach((listener) => listener());
  }

  function adopt(next) {
    state = next;
    emit();
  }

  /** Runs after what was asked before. */
  function run(task) {
    const result = queue.then(task);
    queue = result.catch(() => {});
    return result;
  }

  function start(next) {
    memory = newMemory();
    typed.forEach(({ timer }) => clearTimeout(timer));
    typed.clear();
    refused.clear();
    adopt(next);
  }

  /** Drops the refused values that a change of this setting replaces. */
  function settle(path) {
    const count = refused.size;
    for (const [key, { path: other }] of [...refused]) {
      // The text of the settings holds them all, but not the other texts.
      const held = path[0] === SETTINGS && !other[0].startsWith("text:");
      if (held || related(path, other)) refused.delete(key);
    }
    return refused.size < count;
  }

  /** Sends one change. A refused one is kept, with the reason. */
  function send(key, path, value, task) {
    moving.push(path);
    emit();
    return run(async () => {
      let next = null;
      let error = null;
      try {
        next = await task();
      } catch (reason) {
        error = String(reason);
      }
      // Before the next change, which can start from this state.
      moving.splice(moving.indexOf(path), 1);
      if (error === null) {
        settle(path);
        adopt(next);
      } else {
        refused.set(key, { path, value, error });
        emit();
      }
      return error === null;
    });
  }

  const session = {
    state: () => state,
    memory: () => memory,

    /** Calls back at each change. Gives the way to stop. */
    watch(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },

    /** Setting at this path, or `undefined`. */
    value(path) {
      let value = state && state.settings;
      for (const key of path) {
        if (!isMap(value) || !(key in value)) return undefined;
        value = value[key];
      }
      return value === null ? undefined : value;
    },

    text: (name) => state.texts.find((one) => one.name === name),

    /**
     * Sends a setting. `key` is the field that shows a refusal. `form()` gives the path
     * and the value to write when they depend on the changes sent before this one.
     */
    change: (path, value, key = path.join("."), form = () => [path, value]) =>
      send(key, path, value, () => backend.changeTemplate(...form())),

    write: (name, text) =>
      send(`text:${name}`, [`text:${name}`], text, () => backend.writeTemplateText(name, text)),

    /** Whether a change of this setting has not come back. */
    busy: (path) => moving.some((other) => related(other, path)),

    refusal: (key) => refused.get(key),

    /** Forgets a refused value. */
    accept(key) {
      if (refused.delete(key)) emit();
    },

    /** Forgets those of this setting and of what it holds. */
    forget(path) {
      if (settle(path)) emit();
    },

    /** Calls `task` once the user stops typing in this field. */
    later(key, task) {
      if (typed.has(key)) clearTimeout(typed.get(key).timer);
      const first = !typed.has(key);
      typed.set(key, { task, timer: setTimeout(() => session.now(key), QUIET) });
      if (first) emit();
    },

    typing: (key) => typed.has(key),

    /** The same at once, if something was typed. */
    now(key) {
      const waiting = typed.get(key);
      if (!waiting) return;
      clearTimeout(waiting.timer);
      typed.delete(key);
      waiting.task();
      emit();
    },

    /** Drops what is typed in this field. */
    drop(key) {
      if (typed.has(key)) clearTimeout(typed.get(key).timer);
      typed.delete(key);
    },

    /** Resolves once Rust has everything. */
    async flush() {
      [...typed.keys()].forEach(session.now);
      await queue;
    },

    dirty: () => Boolean(state && (state.dirty || typed.size || moving.length)),
    refusals: () => refused.size,

    /** Finds the template that is open in Rust, after a reload of the page. */
    async sync() {
      if (!state) adopt(await run(backend.templateState));
    },

    async open(template) {
      start(await run(() => backend.openTemplate(template)));
    },

    async create(name, from) {
      const { state: next, notes } = await run(() => backend.createTemplate(name, from));
      start(next);
      memory.notes = notes || [];
      emit();
    },

    /** Name of the file added, or `null`. */
    async addFile(kind) {
      const added = await run(() => backend.addTemplateFile(kind));
      if (!added) return null;
      adopt(added.state);
      return added.name;
    },

    /** Names of the files that stop it. */
    async save(force) {
      await session.flush();
      const { state: next, conflicts } = await run(() => backend.saveTemplate(force));
      adopt(next);
      return force ? [] : conflicts;
    },

    async close() {
      await run(backend.closeTemplate);
      start(null);
    },
  };
  return session;
}
