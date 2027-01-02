// PD-WINDOW-RELOAD-CLOSE-01: one window of the program for the tests, without a browser. The page
// is the real `unsaved-changes-ui.js`; the host is the one of `window_close.rs`, written again
// here. Both are held together by `window-close-traces.json`, which the tests of each side replay.
const fs = require("node:fs");
const path = require("node:path");

const MODULE = fs.readFileSync(path.join(__dirname, "unsaved-changes-ui.js"), "utf8");
const load = new Function("window", "module", "setTimeout", "clearTimeout", "navigator", "Date", MODULE);

const ANSWER_TICKS = 10;
const SLOW_TICKS = 30;

/** What `CloseRequests` does for one window. An act is "", "watch n", "page", "ask n" or "close". */
class Host {
  constructor() { Object.assign(this, { last: 0, ready: false, blocked: 0, ended: false, request: null }); }
  wanted() {
    const r = this.request;
    if (!r) {
      this.request = { number: this.last += 1, stage: "asked", waited: 0 };
      return "watch " + this.last;
    }
    if (r.stage === "decided") return "close";
    if (r.stage === "busy") Object.assign(r, { stage: "again", waited: 0 });
    return "";
  }
  told(told, number) {
    if (told === "ready") this.ready = true;
    if (told === "blocked") this.blocked += 1;
    if (told === "unblocked") this.blocked = Math.max(0, this.blocked - 1);
    const r = this.request;
    if (!r) return [null, ""];
    if (/blocked/.test(told)) {
      r.waited = 0;
      return [null, this.blocked === 0 && r.stage === "asked" ? "page" : ""];
    }
    if (told !== "ready" && told !== "heard" && number !== r.number) return [null, ""];
    if (r.stage === "system") {
      r.back = told !== "failed";
      return [null, ""];
    }
    r.waited = 0;
    if (told === "busy" || (told === "heard" && /busy|again/.test(r.stage))) r.stage = "busy";
    else if (told === "go" || (told === "heard" && r.stage === "decided")) r.stage = "decided";
    else if (told === "failed") {
      Object.assign(r, { stage: "system", back: false });
      return [r.number, "ask " + r.number];
    } else if (told === "stay") this.request = null;
    else r.stage = "heard";
    return [r.number, ""];
  }
  /** null: this request is over. */
  tick(number) {
    const r = this.request;
    if (!r || r.number !== number) return null;
    if (r.stage === "decided") return this.ended ? "close" : "";
    if (r.stage === "system" || (r.stage === "busy" && !this.ended)) return "";
    r.waited += 1;
    if (r.waited < (this.ended ? 0 : this.ready && !this.blocked ? ANSWER_TICKS : SLOW_TICKS)) return "";
    Object.assign(r, { stage: "system", back: false });
    return "ask " + number;
  }
  answered(number, close) {
    const r = this.request;
    if (!r || r.number !== number || r.stage !== "system") return "";
    if (!close) {
      this.request = null;
      return "";
    }
    Object.assign(r, { waited: 0, stage: r.back ? "asked" : "decided" });
    return r.back ? "page" : "close";
  }
  loaded() {
    Object.assign(this, { ready: false, blocked: 0, ended: false });
    const r = this.request;
    if (!r) return;
    r.waited = 0;
    if (r.stage === "system") r.back = false;
    else r.stage = "asked";
  }
  crashed() {
    Object.assign(this, { ended: true, blocked: 0 });
    if (this.request && this.request.stage === "system") this.request.back = false;
  }
}

/** Lines "what is done = what the host answers", the same ones every time. */
function traces(count = 120, length = 40) {
  let seed = 7;
  const random = (n) => (seed = (seed * 48271) % 2147483647) % n;
  const pick = (list) => list[random(list.length)];
  const all = [];
  for (let i = 0; i < count; i += 1) {
    const host = new Host(), lines = [];
    for (let k = 0; k < length; k += 1) {
      const number = Math.max(1, host.last - (random(5) === 0 ? 1 : 0));
      const what = pick(["wanted", "wanted", "ready", "heard", "heard", "busy", "busy", "free", "go", "stay", "failed", "blocked", "unblocked", "tick", "tick", "tick", "tick", "answered", "answered", "loaded", "crashed"]);
      let line = what, out = "";
      if (what === "wanted") out = host.wanted();
      else if (what === "loaded" || what === "crashed") host[what]();
      else if (what === "tick") {
        const n = pick([1, 9, 10, 29, 30]);
        line = `tick ${number} ${n}`;
        for (let t = 0; t < n && !out; t += 1) { out = host.tick(number); if (out === null) out = "over"; }
      } else if (what === "answered") {
        const close = random(3) > 0;
        line = `answered ${number} ${close}`;
        out = host.answered(number, close);
      } else {
        line = `told ${what} ${number}`;
        out = host.told(what, number).map((x) => x ?? "-").join(" ").trim();
      }
      lines.push(line + " = " + out);
    }
    all.push(lines);
  }
  return all;
}

const turn = async (n) => { for (let i = 0; i < n; i += 1) await null; };

/**
 * A window with an open project: `dirty` and `wizard` say what in it is unsaved. Everything that
 * reaches the page goes through `to`, which waits while the page hangs, is stopped by the
 * browser or is gone. `broken` gets what must never happen.
 */
class World {
  constructor({ label = "main", dirty = true, wizard = false, others = false } = {}) {
    Object.assign(this, { label, dirty, filled: wizard, others, host: new Host(), open: true, system: 0, now: 0 });
    Object.assign(this, { watching: [], consent: new Set(), broken: [], hung: false, crashed: false });
    this.load();
  }
  /** Loads the page. What was typed in is there again, so that there is something to lose. */
  load() {
    this.host.loaded();
    this.crashed = false;
    this.hung = false;
    const world = this;
    const page = { inbox: [], timers: [], dialogs: [], listeners: [], stopped: null, wizard: null, saving: null };
    this.page = page;
    const to = (act) => { page.inbox.push(act); world.pump(page); };
    const reply = (work) => new Promise((resolve) => { const value = work(); to(() => resolve(value)); });
    const own = {
      label: this.label,
      onCloseRequested: async (fn) => { page.listeners.push(fn); },
      close: () => reply(() => { world.x(); }),
    };
    const box = {
      __TAURI__: {
        core: { invoke: (name, payload) => reply(() => {
          if (name === "host_request_shutdown") { world.close("the program ends"); return null; }
          const [number, act] = world.host.told(payload.args.state, payload.args.number);
          world.perform(act);
          return number;
        }) },
        window: { getCurrentWindow: () => own, getAllWindows: async () => [own, ...(world.others ? [{ label: "other" }] : [])] },
        event: { listen: async (_, fn) => { page.hears = fn; }, emit: async (_, m) => {
          // The other window has nothing unsaved.
          if (m.to === "other") to(() => page.hears({ payload: { id: m.id, to: m.from, op: "answer", data: [] } }));
        } },
      },
      addEventListener: (type, fn) => { page[type] = fn; },
      document: { activeElement: null, body: { appendChild: (d) => page.dialogs.push(d) }, createElement: () => world.dialog(page) },
      alert: () => { page.stopped = "alert"; },
      ProjectWizardUI: {
        isOpen: () => world.filled, stays: () => false, isAsking: () => !!page.wizard, focus() {}, goOn() { page.given = false; },
        confirmQuit() {
          if (page.given) return Promise.resolve("discard");
          world.asks("the wizard");
          return new Promise((resolve) => { page.wizard = (yes) => { page.wizard = null; page.given = yes; resolve(yes ? "discard" : "stay"); }; });
        },
      },
    };
    load(box, undefined, (fn, ms) => { const t = { at: world.now + ms, fn }; page.timers.push(t); return t; },
      (t) => { page.timers = page.timers.filter((x) => x !== t); }, {}, { now: () => world.now });
    page.box = box;
    box.UnsavedChanges.register({
      id: "scene", label: "scene", isDirty: () => world.dirty, discard() {}, keep() {},
      save: () => new Promise((resolve) => { page.saving = () => { page.saving = null; world.dirty = false; resolve(); }; }),
    });
    to(() => box.UnsavedChanges.start());
  }
  /** As much of a dialog as the page needs. */
  dialog(page) {
    const parts = new Proxy({}, { get: (all, name) => (all[name] ||= { appendChild() {}, focus() {} }) });
    const d = { open: false, parts, setAttribute() {}, addEventListener() {}, appendChild() {}, querySelector: (q) => parts[/"(.*)"/.exec(q)[1]] };
    d.showModal = () => { d.open = true; this.asks("the page"); };
    d.close = () => { d.open = false; };
    d.remove = () => { page.dialogs = page.dialogs.filter((x) => x !== d); };
    return d;
  }
  runs() { return this.open && !this.hung && !this.crashed && !this.page.stopped; }
  pump(page = this.page) { while (page === this.page && this.runs() && page.inbox.length) page.inbox.shift()(); }
  questions() { return this.page.dialogs.filter((d) => d.open).length + (this.page.wizard ? 1 : 0); }
  asks(who) {
    if (this.system) this.broken.push(who + " asks while the system does");
    if (this.questions() > 1 || (who === "the wizard" && this.questions())) this.broken.push("two questions of the page");
  }
  perform(act) {
    if (act === "close") this.close("the host closes it");
    if (act === "page") this.event();
    if (/^watch/.test(act)) this.watching.push(Number(act.slice(6)));
    if (/^ask/.test(act)) {
      if (this.system) this.broken.push("two questions of the system");
      if (this.runs() && this.host.ready) this.broken.push("the system asks although the page is there");
      this.system = Number(act.slice(4));
    }
  }
  event() {
    for (const fn of this.page.listeners) { this.page.inbox.push(() => fn({ preventDefault() {} })); }
    this.pump();
  }
  close(how) {
    if (!this.open) return;
    for (const [is, what] of [[this.dirty, "scene"], [this.filled, "wizard"]]) {
      if (is && !this.consent.has(what)) this.broken.push(how + ", and nobody agreed to lose: " + what);
    }
    this.open = false;
  }

  // ── What the user and the world do. Each gives false if it is not possible now. ──
  x() {
    if (!this.open) return false;
    const { listeners } = this.page;
    const act = this.host.wanted();
    // The page hears of it by itself, unless the window is gone.
    if (act !== "close" && listeners.length) this.event();
    this.perform(act);
    return true;
  }
  answer(name) {
    const d = this.page.dialogs.find((one) => one.open);
    if (!this.runs() || this.system || this.questions() === 0 || this.page.saving) return false;
    if (this.page.wizard) {
      if (name === "save") return false;
      if (name === "discard") this.consent.add("wizard"); else this.consent.clear();
      this.page.wizard(name === "discard");
      return true;
    }
    if (d.parts[name].disabled) return false;
    if (name === "discard") this.consent.add("scene");
    if (name === "cancel") this.consent.clear();
    d.parts[name].onclick();
    return true;
  }
  keep() { return this.systemAnswers(false); }
  lose() { return this.systemAnswers(true); }
  systemAnswers(close) {
    if (!this.system) return false;
    const number = this.system;
    this.system = 0;
    const before = new Set(this.consent);
    // 否 says that what is unsaved is lost; but a page that is back asks by itself.
    if (close) this.consent = new Set(["scene", "wizard"]); else this.consent.clear();
    const act = this.host.answered(number, close);
    if (close && act !== "close") this.consent = before;
    this.perform(act);
    return true;
  }
  saved() { if (!this.runs() || !this.page.saving) return false; this.page.saving(); return true; }
  hang() { if (!this.runs()) return false; this.hung = true; return true; }
  recover() { if (!this.hung) return false; this.hung = false; this.pump(); return true; }
  crash() { if (this.crashed || !this.open) return false; this.crashed = true; this.hung = false; this.system || this.consent.clear(); this.host.crashed(); return true; }
  alert() { if (!this.runs()) return false; this.page.box.alert(); return true; }
  reload() {
    if (!this.runs()) return false;
    let asked = false;
    this.page.beforeunload?.({ preventDefault() { asked = true; } });
    if (asked) this.page.stopped = "leave"; else this.load();
    return true;
  }
  /** Of the browser: the message is read, or the page is left or not. */
  dismiss(leave = false) {
    const { stopped } = this.page;
    if (!stopped || this.crashed || this.hung || (leave && stopped !== "leave")) return false;
    this.page.stopped = null;
    if (leave) { this.consent.clear(); this.load(); } else this.pump();
    return true;
  }
  leave() { return this.dismiss(true); }
  async time(ms) {
    for (const end = this.now + ms; this.now < end && this.open; ) {
      this.now += 500;
      for (const number of [...this.watching]) {
        const act = this.host.tick(number);
        if (act === null) this.watching = this.watching.filter((n) => n !== number);
        else this.perform(act);
      }
      const { page } = this;
      for (const t of page.timers.filter((one) => one.at <= this.now)) {
        page.timers = page.timers.filter((one) => one !== t);
        page.inbox.push(t.fn);
      }
      this.pump();
      await this.settle();
    }
    return true;
  }
  async settle() {
    await turn(60);
    // Nothing is asked and nothing goes on: whatever was agreed to has led to nothing.
    if (this.open && this.runs() && !this.questions() && !this.system && !this.page.inbox.length) this.consent.clear();
  }
  /** A patient user who wants it closed, and agrees to everything. */
  async closes() {
    for (let i = 0; i < 12 && this.open; i += 1) {
      if (!(this.lose() || this.dismiss() || this.saved() || this.answer("discard"))) this.x();
      await this.time(1000);
      if (this.open && !this.system && !(this.runs() && this.questions())) await this.time(16000);
    }
    return !this.open;
  }
}

const EVENTS = {
  X: (w) => w.x(),
  "X, X": (w) => w.x() && w.x(),
  discard: (w) => w.answer("discard"),
  cancel: (w) => w.answer("cancel"),
  save: (w) => w.answer("save"),
  saved: (w) => w.saved(),
  keep: (w) => w.keep(),
  lose: (w) => w.lose(),
  hang: (w) => w.hang(),
  recover: (w) => w.recover(),
  crash: (w) => w.crash(),
  alert: (w) => w.alert(),
  reload: (w) => w.reload(),
  dismiss: (w) => w.dismiss(),
  leave: (w) => w.leave(),
  "6 s": (w) => w.time(6000),
  "16 s": (w) => w.time(16000),
};

/** Does `steps`, with `pause` turns of the page after each. Null if one is not possible. */
async function run(of, steps, pause) {
  const w = new World(of);
  await w.settle();
  for (const step of steps) {
    if (!(await EVENTS[step](w))) return null;
    if (pause === null) await w.settle(); else await turn(pause);
  }
  return w;
}

/** What is gone on from: each of these takes too many steps to come about by itself. */
const BEFORE = [
  [],
  ["X", "hang", "X", "6 s", "keep"],
  ["X", "hang", "X", "6 s", "recover"],
  ["X", "discard"],
  ["X", "save", "X"],
  ["reload", "X", "6 s"],
  ["alert", "X", "16 s"],
  ["hang", "X", "6 s", "keep", "recover"],
];

/** Every possible order of events; gives the number of them and what went wrong. */
async function explore({ label, others, depth }) {
  const bad = [];
  let runs = 0;
  for (const dirty of [true, false]) for (const wizard of label === "main" ? [true, false] : [false]) {
    for (const pause of [null, 0, 4]) {
      const of = { label, others, dirty, wizard };
      let level = [];
      for (const steps of BEFORE) if (await run(of, steps, pause)) level.push(steps);
      for (let n = 0; n < (pause === null ? depth : depth - 1); n += 1) {
        const next = [];
        for (const before of level) for (const step of Object.keys(EVENTS)) {
          const steps = [...before, step];
          const w = await run(of, steps, pause);
          if (!w) continue;
          runs += 1;
          if (w.open) next.push(steps);
          await w.settle();
          if (!(await w.closes())) w.broken.push("cannot be closed");
          if (w.broken.length && bad.length < 5) bad.push([steps.join(" > "), { dirty, wizard, pause }, ...w.broken]);
        }
        level = next;
      }
    }
  }
  return { runs, bad };
}

module.exports = { Host, World, traces, turn };
// Another process: the promises of this one are followed by the test runner, which takes long.
if (require.main === module && process.argv[2]) explore(JSON.parse(process.argv[2])).then((r) => console.log(JSON.stringify(r)));
else if (require.main === module) fs.writeFileSync(path.join(__dirname, "window-close-traces.json"), "[\n" + traces().map((t) => JSON.stringify(t)).join(",\n") + "\n]\n");
