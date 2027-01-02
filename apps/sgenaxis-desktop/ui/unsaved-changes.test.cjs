// PD-UNSAVED-CLOSE-01: nothing unsaved is lost by closing a window, ending the program or
// switching the project without one question: 儲存／不儲存／取消.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => { try { return fs.readFileSync(path.join(__dirname, name), "utf8").replace(/\r\n/g, "\n"); } catch { return ""; } };
const MODULE = read("unsaved-changes-ui.js");
const APP = read("app.js");
const PREFERENCES = read("project-preferences-ui.js");
const settle = async (n = 40) => { for (let i = 0; i < n; i += 1) await new Promise(setImmediate); };
const slice = (from, to) => {
  const a = APP.indexOf(from), b = APP.indexOf(to, a + 1);
  assert.ok(a >= 0 && b > a, from);
  return APP.slice(a, b);
};

class El {
  constructor(tag, page) { Object.assign(this, { page, tagName: tag.toUpperCase(), listeners: {}, parts: {}, children: [], open: false }); this.text = ""; }
  set textContent(v) { this.text = v; if (v === "") this.children = []; }
  get textContent() { return this.text; }
  setAttribute() {}
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  emit(type, extra = {}) { const e = { prevented: false, preventDefault() { this.prevented = true; }, ...extra }; for (const fn of this.listeners[type] || []) fn(e); return e; }
  appendChild(c) { this.children.push(c); }
  set innerHTML(html) { this.html = html; for (const m of html.matchAll(/data-unsaved="([^"]+)"/g)) this.parts[m[1]] = new El("x", this.page); }
  querySelector(sel) { return this.parts[/data-unsaved="([^"]+)"/.exec(sel)[1]]; }
  focus() { this.page.focused = this; }
  showModal() { assert.equal(this.open, false); this.open = true; }
  close() { if (this.open) { this.open = false; setImmediate(() => this.emit("close")); } }
  remove() { this.removed = true; }
}

// The windows of one program: events reach all of them, a window with a close listener stays
// until that listener closes it, and one lock belongs to one holder.
function program(labels) {
  const p = { windows: {}, held: new Set(), ended: 0, emitted: [], destroyed: [], silent: new Set(), told: [], close: {}, last: 0, blocked: [] };
  for (const label of labels) p.windows[label] = makeWindow(p, label);
  return p;
}
// PD-WINDOW-RELOAD-CLOSE-01: as `window_close.rs` answers. The number of the close, or null if
// what the page says does not count (any more).
function hostHears(p, page, label, { state, number }) {
  if (/blocked/.test(state)) { p.blocked.push(label + " " + state); return null; }
  p.told.push([label, state, number ?? ""].join(" ").trim());
  const close = p.close[label];
  if (page.failTold) throw new Error("host");
  if (!close || close.dialog) return null;
  if (state === "heard" || state === "ready") return close.number;
  if (number !== close.number) return null;
  close.go = state === "go";
  if (state === "stay") delete p.close[label];
  if (state === "failed") close.dialog = true;
  return number;
}
function makeWindow(p, label) {
  const page = { dialogs: [], messages: [], closeListeners: [], eventListeners: [], sources: {}, open: true, failShutdown: false };
  const own = {
    label,
    onCloseRequested: async (fn) => { page.closeListeners.push(fn); return async () => { page.closeListeners.splice(page.closeListeners.indexOf(fn), 1); }; },
    close: async () => { if (page.failClose) throw new Error("not allowed"); void page.pressX(); await settle(2); },
  };
  const gone = () => { page.open = false; delete p.close[label]; p.destroyed.push(label); delete p.windows[label]; };
  page.pressX = async () => {
    // The host keeps every window until the page has decided, and gives each close a number.
    if (p.close[label]?.go) return gone();
    p.close[label] ||= { number: p.last += 1 };
    if (!page.closeListeners.length) return;
    for (const fn of [...page.closeListeners]) {
      const event = { prevented: false, preventDefault() { this.prevented = true; } };
      void fn(event);
      assert.ok(event.prevented, "the window would need the permission to be destroyed");
    }
    await settle();
  };
  const box = {
    console, setImmediate,
    // Only the time for an answer matters: a silent window is one that never answers.
    setTimeout: (fn) => { const t = { on: true }; let n = 200; const tick = () => { if (!t.on) return; if ((n -= 1) > 0) setImmediate(tick); else fn(); }; tick(); return t; },
    clearTimeout: (t) => { if (t) t.on = false; },
    addEventListener: (type, fn) => { (page.pageListeners ||= {})[type] = fn; },
    navigator: { locks: { request: async (name, options, fn) => {
      assert.equal(options.ifAvailable, true);
      if (p.held.has(name)) return fn(null);
      p.held.add(name);
      try { return await fn({ name }); } finally { p.held.delete(name); }
    } } },
    document: { createElement: (tag) => new El(tag, page), body: { appendChild: (d) => page.dialogs.push(d) }, activeElement: null },
    __TAURI__: {
      core: { invoke: async (name, payload) => {
        if (name === "window_close_told") {
          const answer = hostHears(p, page, label, payload.args);
          if (page.after) await page.after(payload.args);
          return answer;
        }
        assert.equal(name, "host_request_shutdown"); if (page.failShutdown) throw new Error("busy"); p.ended += 1;
      } },
      window: { getCurrentWindow: () => own, getAllWindows: async () => Object.keys(p.windows).map((l) => ({ label: l })) },
      event: {
        listen: async (name, fn) => { page.eventListeners.push([name, fn]); },
        emit: async (name, payload) => {
          p.emitted.push(payload);
          const copy = JSON.stringify(payload);
          for (const [l, w] of Object.entries(p.windows)) if (!p.silent.has(l)) for (const [n, fn] of w.eventListeners) if (n === name) setImmediate(() => fn({ payload: JSON.parse(copy) }));
        },
      },
    },
  };
  box.window = box;
  vm.createContext(box);
  vm.runInContext(MODULE, box, { filename: "unsaved-changes-ui.js" });
  page.api = box.UnsavedChanges;
  page.box = box;
  if (page.api) page.api.notify = (m) => page.messages.push(m);
  page.source = (id, over = {}) => {
    const s = { id, label: id, dirty: true, log: [], isDirty: () => s.dirty, save: async () => { s.log.push("save"); s.dirty = false; }, discard: (how) => { s.log.push("discard " + how); }, keep: () => { s.log.push("keep"); }, ...over };
    page.sources[id] = s;
    page.api.register(s);
    return s;
  };
  page.dialog = () => page.dialogs.find((d) => d.open);
  page.items = () => page.dialog().parts.items.children.map((c) => c.textContent);
  page.error = () => page.dialog().parts.error.textContent;
  page.answer = async (name) => { page.dialog().parts[name].onclick(); await settle(); };
  return page;
}
async function started(labels) {
  const p = program(labels);
  p.at = { ...p.windows };
  for (const w of Object.values(p.at)) { assert.ok(w.api, "unsaved-changes-ui.js"); await w.api.start(); }
  return p;
}

test("X: a clean window closes without a question", async () => {
  for (const label of ["main", "ui-editor", "ui-viewer"]) {
    const p = await started([label]);
    const w = p.at[label];
    w.source("design", { dirty: false });
    await w.pressX();
    assert.equal(w.dialogs.length, 0);
    assert.deepEqual(p.destroyed, [label]);
  }
});

test("X: save, do not save, cancel", async () => {
  const run = async (answer) => {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"], s = w.source("design", { label: "介面設計" });
    await w.pressX();
    assert.equal(w.open, true);
    assert.deepEqual(w.items(), ["介面設計"]);
    await w.answer(answer);
    assert.equal(w.dialogs.length, 1);
    assert.equal(w.dialog(), undefined);
    return [w.open, s.dirty, ...s.log];
  };
  assert.deepEqual(await run("save"), [false, false, "save"]);
  assert.deepEqual(await run("discard"), [false, true, "discard exit"]);
  assert.deepEqual(await run("cancel"), [true, true]);
});

test("X: after a cancel it asks again; X twice is one question", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  w.source("design");
  await w.pressX();
  await w.answer("cancel");
  await w.pressX();
  await w.pressX();
  assert.equal(w.dialogs.filter((d) => d.open).length, 1);
  assert.equal(w.dialogs.length, 2);
  await w.answer("cancel");
  await Promise.all([w.pressX(), w.pressX()]);
  assert.equal(w.dialogs.length, 3);
  assert.deepEqual(w.messages, []);
});

test("a failed save keeps window and content and says why; then every answer still works", async () => {
  for (const then of ["save", "discard", "cancel"]) {
    const p = await started(["main"]);
    const w = p.at.main;
    let fail = true;
    const s = w.source("scene", { label: "場景", save: async () => { if (fail) throw new Error("磁碟空間不足"); s.dirty = false; } });
    const good = w.source("settings", { label: "設定" });
    await w.pressX();
    assert.equal(w.error(), "");
    await w.answer("save");
    assert.equal(w.open, true);
    assert.equal(s.dirty, true);
    assert.equal(good.dirty, false);
    assert.match(w.error(), /場景：磁碟空間不足/);
    assert.deepEqual(w.items(), ["場景"]);
    fail = false;
    await w.answer(then);
    assert.equal(w.open, then === "cancel");
  }
});

test("a save that never answers, or leaves something unsaved, does not close", async () => {
  for (const save of [() => new Promise(() => {}), async () => {}]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"];
    w.source("design", { save });
    await w.pressX();
    await w.answer("save");
    await settle(400);
    assert.equal(w.open, true);
    assert.match(w.error(), /design：(沒有回應|仍有未存檔)/);
  }
});

test("while it saves, nothing can be answered and Esc does not end the question", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  let done;
  const s = w.source("design", { save: () => new Promise((r) => { done = () => { s.dirty = false; r(); }; }) });
  await w.pressX();
  await w.answer("save");
  const d = w.dialog();
  assert.deepEqual(["cancel", "discard", "save"].map((n) => d.parts[n].disabled), [true, true, true]);
  d.emit("keydown", { key: "Escape" });
  d.close();
  await settle(5);
  assert.equal(d.open, true);
  done();
  await settle();
  assert.equal(w.open, false);
});

test("Esc, the cancel event and a forced close are a cancel", async () => {
  for (const act of [(d) => d.emit("keydown", { key: "Escape" }), (d) => d.emit("cancel"), (d) => d.close()]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"], s = w.source("design");
    await w.pressX();
    const e = act(w.dialog());
    if (e) assert.ok(e.prevented);
    await settle();
    assert.equal(w.dialog(), undefined);
    assert.equal(w.open, true);
    assert.deepEqual(s.log, []);
  }
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  w.source("design");
  await w.pressX();
  w.dialog().emit("keydown", { key: "Escape", repeat: true });
  w.dialog().emit("keydown", { key: "Escape", isComposing: true });
  await settle();
  assert.ok(w.dialog());
});

test("ending the program covers every window with one question", async () => {
  for (const answer of ["save", "discard", "cancel"]) {
    const p = await started(["main", "ui-editor", "ui-viewer"]);
    const { main, "ui-editor": editor, "ui-viewer": viewer } = p.at;
    const scene = main.source("scene", { label: "場景" }), design = editor.source("design", { label: "介面設計" });
    viewer.source("design", { dirty: false });
    await main.pressX();
    assert.deepEqual(main.items(), ["場景", "UI 編輯視窗：介面設計"]);
    await main.answer(answer);
    assert.equal(editor.dialogs.length + viewer.dialogs.length, 0);
    assert.equal(p.ended, answer === "cancel" ? 0 : 1);
    assert.deepEqual([scene.log, design.log], { save: [["save"], ["save"]], discard: [["discard exit"], ["discard exit"]], cancel: [[], []] }[answer]);
  }
});

test("ending the program: only another window has something unsaved", async () => {
  const p = await started(["main", "ui-editor"]);
  const { main, "ui-editor": editor } = p.at;
  main.source("scene", { dirty: false });
  let fail = true;
  const design = editor.source("design", { label: "介面設計", save: async () => { if (fail) throw new Error("唯讀"); design.dirty = false; } });
  await main.pressX();
  await main.answer("save");
  assert.equal(p.ended, 0);
  assert.match(main.error(), /UI 編輯視窗，介面設計：唯讀/);
  assert.equal(design.dirty, true);
  fail = false;
  await main.answer("save");
  assert.equal(p.ended, 1);
});

test("the main window ends the program also when nothing is unsaved", async () => {
  const p = await started(["main", "ui-editor"]);
  await p.at.main.pressX();
  assert.equal(p.ended, 1);
  assert.equal(p.at.main.dialogs.length, 0);
});

test("a window that does not answer is not taken for a saved one", async () => {
  const p = await started(["main", "ui-editor"]);
  p.silent.add("ui-editor");
  await p.at.main.pressX();
  await settle(400);
  assert.match(p.at.main.items()[0], /UI 編輯視窗：沒有回應/);
  await p.at.main.answer("save");
  await settle(400);
  assert.equal(p.ended, 0);
  await p.at.main.answer("discard");
  await settle(400);
  assert.equal(p.ended, 1);
});

test("closing another window asks only for that window", async () => {
  const p = await started(["main", "ui-editor"]);
  const scene = p.at.main.source("scene");
  p.at["ui-editor"].source("design", { label: "介面設計" });
  await p.at["ui-editor"].pressX();
  assert.deepEqual(p.at["ui-editor"].items(), ["介面設計"]);
  await p.at["ui-editor"].answer("discard");
  assert.deepEqual(p.destroyed, ["ui-editor"]);
  assert.equal(p.ended, 0);
  assert.deepEqual(scene.log, []);
});

test("one question in the whole program", async () => {
  const p = await started(["main", "ui-editor"]);
  p.at["ui-editor"].source("design");
  p.at.main.source("scene");
  await p.at["ui-editor"].pressX();
  await p.at.main.pressX();
  assert.equal(p.at.main.dialogs.length, 0);
  assert.match(p.at.main.messages[0], /另一個視窗/);
  assert.equal(p.ended, 0);
  await p.at["ui-editor"].answer("cancel");
  await p.at.main.pressX();
  assert.equal(p.at.main.items().length, 2);
});

test("switching the project leaves settings alone and forgets nothing before the switch", async () => {
  const p = await started(["main", "ui-editor"]);
  const { main, "ui-editor": editor } = p.at;
  const all = [main.source("scene"), main.source("preferences"), editor.source("design")], settings = main.source("settings");
  const asked = main.api.confirm("switch");
  await settle();
  assert.equal(main.items().length, 3);
  await main.answer("discard");
  const result = await asked;
  assert.deepEqual(all.map((s) => s.log), [[], [], []]);
  await result.commit("memory");
  assert.deepEqual(all.map((s) => s.log), [["discard memory"], ["discard memory"], ["discard memory"]]);
  assert.deepEqual(settings.log, []);
});

test("a document asks only for itself", async () => {
  const p = await started(["main"]);
  const scene = p.at.main.source("scene", { dirty: false });
  p.at.main.source("settings");
  assert.equal((await p.at.main.api.confirm("document", ["scene"])).answer, "clean");
  scene.dirty = true;
  const asked = p.at.main.api.confirm("document", ["scene"]);
  await settle();
  assert.deepEqual(p.at.main.items(), ["scene"]);
  await p.at.main.answer("cancel");
  assert.equal((await asked).answer, "stay");
});

test("a program that does not end keeps the content and can be closed later", async () => {
  for (const [others, fail] of [[["ui-editor"], "failShutdown"], [[], "failClose"]]) {
    const p = await started(["main", ...others]);
    const w = p.at.main, s = w.source("scene");
    w[fail] = true;
    await w.pressX();
    await w.answer("discard");
    assert.deepEqual(s.log, ["discard exit", "keep"]);
    assert.match(w.messages.at(-1), /沒有關閉/);
    w[fail] = false;
    p.close = {}; // the host has asked, and the window is kept
    await w.pressX();
    await w.answer("discard");
    assert.equal(p.ended + p.destroyed.length, 1);
  }
});

test("a field that is still being typed in counts, inside a dialog it is left alone", async () => {
  for (const inside of [false, true]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"], s = w.source("design", { dirty: false }), log = [];
    w.box.document.activeElement = { tagName: "INPUT", closest: () => (inside ? {} : null), blur() { log.push("blur"); s.dirty = true; }, focus() { log.push("focus"); } };
    await w.pressX();
    assert.deepEqual(log, inside ? [] : ["blur", "focus"]);
    assert.equal(!!w.dialog(), !inside);
  }
});

/** A wizard with content in window `w`. */
function wizardIn(w) {
  const z = { open: true, creating: false, asks: 0, answer: null, given: false };
  w.box.ProjectWizardUI = {
    isOpen: () => z.open, stays: () => z.creating, isAsking: () => !!z.answer, focus() {}, goOn() { z.given = false; },
    confirmQuit: () => (z.given ? Promise.resolve("discard") : new Promise((resolve) => {
      z.asks += 1;
      z.answer = async (how) => { z.answer = null; z.given = how !== "stay"; resolve(how); await settle(); };
    })),
  };
  return z;
}

test("wizard: unsaved changes first, then the wizard, and nothing is decided before both are answered", async () => {
  for (const [first, second] of [["cancel"], ["discard", "stay"], ["save", "stay"], ["discard", "discard"], ["save", "discard"]]) {
    const p = await started(["main"]);
    const w = p.at.main, scene = w.source("scene"), z = wizardIn(w);
    await w.pressX();
    assert.equal(z.asks, 0);
    await w.answer(first);
    assert.equal(z.asks, second ? 1 : 0);
    if (second) {
      assert.deepEqual([w.open, scene.log.includes("discard exit"), w.dialog()], [true, false, undefined]);
      await z.answer(second);
    }
    assert.deepEqual([w.open, z.given], [second !== "discard", second === "discard"]);
    // An answer that came to nothing does not count later.
    if (w.open) { scene.dirty = true; await w.pressX(); assert.ok(w.dialog()); }
  }
});

test("wizard: an answer that comes too late throws nothing away", async () => {
  const p = await started(["main"]);
  const w = p.at.main, scene = w.source("scene"), z = wizardIn(w);
  await w.pressX();
  await w.answer("discard");
  // The system asked meanwhile, and the window was to be kept.
  delete p.close.main;
  await z.answer("discard");
  assert.deepEqual([w.open, scene.log, z.given], [true, [], false]);
  assert.deepEqual(w.messages, ["已選擇保留視窗，沒有關閉。"]);
});

test("wizard: what another window gets while the wizard asks is asked about too", async () => {
  const p = await started(["main", "ui-editor"]);
  const w = p.at.main, scene = w.source("scene"), design = p.at["ui-editor"].source("design", { dirty: false }), z = wizardIn(w);
  await w.pressX();
  await w.answer("discard");
  design.dirty = true;
  await z.answer("discard");
  assert.deepEqual([p.ended, scene.log, w.items()], [0, [], ["scene", "UI 編輯視窗：design"]]);
  await w.answer("discard");
  assert.deepEqual([p.ended, z.asks, scene.log, design.log], [1, 1, ["discard exit"], ["discard exit"]]);
});

test("a save may ask its own question: no time limit while it is open, and both questions end properly", async () => {
  for (const pick of ["yes", "Esc"]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"], given = [];
    const s = w.source("design", { save: async () => {
      given.push(await w.api.choose({ title: "T", text: "t", items: ["file"], buttons: [{ id: "cancel", label: "c" }, { id: "yes", label: "y" }], focus: "cancel" }));
      if (given.at(-1) === "yes") s.dirty = false; else throw new Error("nein");
    } });
    await w.pressX();
    await w.answer("save");
    await settle(500);
    const [below, above] = w.dialogs;
    assert.deepEqual([below.open, above.open, above.id], [true, true, "unsaved-choice"]);
    assert.equal(w.focused, above.parts.cancel);
    assert.deepEqual(above.parts.items.children.map((c) => c.textContent), ["file"]);
    if (pick === "yes") above.parts.yes.onclick(); else above.emit("keydown", { key: "Escape" });
    await settle();
    assert.equal(above.open, false);
    assert.deepEqual(given, [pick === "yes" ? "yes" : "cancel"]);
    assert.equal(w.open, pick !== "yes");
    if (pick === "yes") continue;
    assert.match(w.error(), /nein/);
    await w.pressX();
    assert.equal(w.dialogs.length, 2, "still the same question");
    // The limit counts again afterwards.
    s.save = () => new Promise(() => {});
    await w.answer("save");
    await settle(500);
    assert.match(w.error(), /沒有回應/);
  }
});

// ── app.js ─────────────────────────────────────────────────────────────────

// The part of the page that keeps the architecture between two starts, on a fake document.
function page(storage, standalone = false) {
  const chrome = {};
  const box = {
    console, localStorage: {
      getItem: (k) => storage[k] ?? null, setItem: (k, v) => { storage[k] = String(v); }, removeItem: (k) => { delete storage[k]; },
    },
    document: { getElementById: (id) => (id === "status-scene-dirty" ? chrome : null), body: { classList: { toggle() {} } } },
    isUiDesignStandalone: () => standalone, rememberArchViewport() {}, archViewportKey: () => "", ensureArchDocUuids() {},
    archDocToXml: (d) => "<" + d.nodes.join(","), archDocFromXml: (x) => ({ nodes: x.slice(1).split(",").filter(Boolean), edges: [], meta: {} }),
    ensureDefaultArchSeed() { if (!box.nodes().length) box.set(["seed"]); }, renderArchDag() {}, designDoc: { d: 1 }, archXmlPathHint: "",
    ARCH_XML_DEFAULT_NAME: "x", sceneFiles: { origin: () => null },
  };
  vm.createContext(box);
  const key = (name) => (APP.match(new RegExp("  const " + name + " = .*;")) || [""])[0];
  const flags = (APP.match(/  let sceneDirty = false;[\s\S]*?let designDirty = false;/) || [""])[0];
  const more = APP.includes("function readArchRecord(") ? slice("  function readArchRecord(", "  function persistArchDraft(") : "";
  const discard = APP.includes("function discardSceneChanges(") ? slice("  function discardSceneChanges(", "  /** PD-UNSAVED-CLOSE-01") : "";
  vm.runInContext(
    flags + key("ARCH_LS_KEY") + key("ARCH_RECORD_LS_KEY") +
      "let archDoc = { nodes: [], edges: [], meta: {} }; function blankArchDoc() { return { nodes: [], edges: [], meta: {} }; }" +
      "function applyArchDoc(d) { archDoc = d; }" +
      slice("  function markSceneDirty(", "  async function invokeSceneSaveText(") + discard + more +
      slice("  function persistArchDraft(", "  function downloadArchXml(") +
      ";this.nodes = () => archDoc.nodes; this.set = (n) => { archDoc.nodes = n; };" +
      "this.start = () => { loadArchDraft(); ensureDefaultArchSeed(); };" +
      "this.edit = (n) => { archDoc.nodes = n; persistArchDraft(); };" +
      "this.saved = () => { persistArchDraft(); clearSceneDirty(); };" +
      "this.isDirty = () => sceneDirty;" +
      "this.forget = () => forgetArchDraft(); this.keep = () => keepArchDraft(); this.back = () => discardSceneChanges();",
    box
  );
  box.start();
  return { nodes: () => [...box.nodes()], edit: box.edit, saved: box.saved, isDirty: box.isDirty, forget: box.forget, keep: box.keep, back: box.back, shown: () => chrome.textContent };
}

test("restart: content that was not saved comes back as unsaved, saved content as saved", () => {
  const disk = {};
  let a = page(disk);
  assert.equal(a.isDirty(), false);
  a.edit(["seed", "n1"]);
  for (let i = 0; i < 2; i += 1) {
    a = page(disk);
    assert.deepEqual(a.nodes(), ["seed", "n1"]);
    assert.equal(a.isDirty(), true);
    assert.equal(a.shown(), "場景：未存檔");
  }
  a.saved();
  a = page(disk);
  assert.deepEqual(a.nodes(), ["seed", "n1"]);
  assert.equal(a.isDirty(), false);
});

test("restart: after 不儲存 the last saved content is back; if the program stays, all is as before", () => {
  const disk = {};
  let a = page(disk);
  a.edit(["n1"]);
  a.saved();
  a.edit(["n1", "n2"]);
  a.forget();
  a.keep();
  a = page(disk);
  assert.deepEqual([a.nodes(), a.isDirty()], [["n1", "n2"], true]);
  a.forget();
  a = page(disk);
  assert.deepEqual([a.nodes(), a.isDirty()], [["n1"], false]);
  const fresh = {};
  a = page(fresh);
  a.edit(["seed", "x"]);
  a.forget();
  a = page(fresh);
  assert.deepEqual([a.nodes(), a.isDirty()], [["seed"], false]);
});

test("switching with 不儲存 puts the last saved content back", () => {
  const a = page({});
  a.edit(["n1"]);
  a.saved();
  a.edit(["n1", "n2"]);
  a.back();
  assert.deepEqual([a.nodes(), a.isDirty(), a.shown()], [["n1"], false, ""]);
});

test("a draft of an earlier version is kept and marked, also after 不儲存", () => {
  const disk = { "sgenaxis.arch.draft.v1": "<old" };
  let a = page(disk);
  assert.deepEqual([a.nodes(), a.isDirty()], [["old"], true]);
  a.forget();
  a = page(disk);
  assert.deepEqual([a.nodes(), a.isDirty()], [["old"], false]);
});

test("the editor window does not touch what the main window keeps", () => {
  const disk = {};
  page(disk).edit(["n1"]);
  const before = { ...disk };
  assert.equal(page(disk, true).isDirty(), false);
  assert.deepEqual(disk, before);
  assert.equal(page(disk).isDirty(), true);
  const old = { "sgenaxis.arch.draft.v1": "<old" };
  page(old, true).saved();
  assert.equal(page(old).isDirty(), true);
  const json = JSON.stringify({ nodes: ["n1"], edges: [] });
  const older = { "sgenaxis.arch.draft.v1": json };
  page(older, true);
  assert.deepEqual(older, { "sgenaxis.arch.draft.v1": json });
});

// The command of the menu with the real questions.
async function quitPage({ answer, wizard, fail }) {
  const p = await started(["main"]);
  const w = p.at.main, log = [], z = wizard && wizardIn(w);
  const scene = w.source("scene", { dirty: !!answer, discard: (how) => log.push("commit " + how), keep: () => log.push("undo") });
  scene.save = async () => { log.push("save"); scene.dirty = false; };
  const box = {
    toast() {}, setStatus() {}, invoke: async (n) => { log.push(n); if (fail) throw new Error("x"); },
    window: { confirm: () => { log.push("confirm"); return true; }, UnsavedChanges: w.api },
  };
  vm.createContext(box);
  vm.runInContext(slice("  async function cmdFileQuit(", "  /**\n   * New and open") + ";this.run = cmdFileQuit;", box);
  const run = box.run();
  await settle();
  // To close the window meanwhile adds no question and decides nothing.
  const before = log.length;
  await w.pressX();
  assert.equal(log.length, before);
  if (answer) { log.push("ask"); await w.answer(answer); }
  if (z && z.answer) { log.push("wizard"); await w.pressX(); await z.answer(wizard); }
  await run;
  await settle();
  assert.equal(w.dialog(), undefined);
  if (log.at(-1) !== "host_request_shutdown") assert.deepEqual(p.close, {}, "the close is over as well");
  return log;
}

test("menu 結束: unsaved changes, then the wizard, and no third question", async () => {
  const end = "host_request_shutdown";
  assert.deepEqual(await quitPage({ answer: "save" }), ["ask", "save", end]);
  assert.deepEqual(await quitPage({ answer: "discard" }), ["ask", "commit exit", end]);
  assert.deepEqual(await quitPage({ answer: "cancel" }), ["ask"]);
  assert.deepEqual(await quitPage({ answer: "cancel", wizard: "discard" }), ["ask"]);
  assert.deepEqual(await quitPage({ answer: "discard", wizard: "stay" }), ["ask", "wizard"]);
  assert.deepEqual(await quitPage({ wizard: "discard" }), ["wizard", end]);
  assert.deepEqual(await quitPage({ wizard: "nothing" }), ["wizard", "confirm", end]);
  assert.deepEqual(await quitPage({ answer: "discard", wizard: "nothing" }), ["ask", "wizard", "commit exit", end]);
  assert.deepEqual(await quitPage({ answer: "discard", fail: true }), ["ask", "commit exit", end, "undo"]);
});

async function switchPage({ answer = "clean", prev = "C:/a", fail } = {}) {
  const log = [];
  const box = {
    toast: (m) => log.push("toast " + m), setStatus() {}, isForbiddenDemoRoot: () => false, cachedProjectRoot: prev, sceneDirty: true,
    invoke: async (n) => { log.push(n); if (fail === n) throw new Error("x"); return {}; },
    applyProjectBindingFromDto() {}, applySettingsDto() {}, onProjectBound: async () => { log.push("bound"); },
    inHostSettingsTurn: (change) => change(),
    window: {
      confirm: () => { log.push("confirm"); return true; },
      ProjectPreferencesUI: { hasUnsaved: () => true, refresh: () => log.push("refresh") },
      UnsavedChanges: { confirm: async (a) => { log.push("ask " + a); return { answer, commit: async (how) => { log.push("commit " + how); } }; } },
    },
  };
  vm.createContext(box);
  vm.runInContext(slice("  async function confirmLeaveSceneIfDirty(", "  function sceneFromBundleTexts(") +
    slice("  async function bindPickedProjectRoot(", "  function applyProjectBindingFromDto(") + ";this.run = bindPickedProjectRoot;", box);
  await box.run({ status: "ok", path: "C:/b" }, "開啟專案").catch(() => log.push("failed"));
  return log;
}

test("switching: one question, and the old content goes only after the new project is bound", async () => {
  const ok = ["host_get_settings", "host_set_settings"];
  assert.deepEqual(await switchPage({ answer: "discard" }), ["ask switch", ...ok, "commit memory", "refresh", "toast 已綁定專案：C:/b", "bound"]);
  const stay = await switchPage({ answer: "stay" });
  assert.equal(stay.length, 2);
  assert.match(stay[1], /保留目前專案/);
  assert.deepEqual(await switchPage({ answer: "discard", fail: "host_set_settings" }), ["ask switch", ...ok, "failed"]);
  assert.equal((await switchPage({ prev: "" }))[0], "host_get_settings");
});

test("opening a project for the first time does not replace a scene that was never saved", async () => {
  for (const dirty of [true, false]) {
    const log = [];
    const box = { invoke() {}, cachedProjectRoot: "C:/a", sceneDirty: dirty, SCENE_SGS_REL: "s", toast: (m) => log.push(m), setStatus() {}, sceneFiles: { keep() {} }, announceDesignNotes() {}, restoreProjectScene: async () => { log.push("load"); } };
    vm.createContext(box);
    vm.runInContext(slice("  async function tryLoadProjectSceneQuiet(", "  /**\n   * PD-REMAIN-FILE-SAVE-01") + ";this.run = tryLoadProjectSceneQuiet;", box);
    await box.run();
    assert.equal(log.includes("load"), !dirty);
    assert.equal(log.length, 1);
  }
});

test("opening another document asks before it replaces the present one", async () => {
  for (const [from, to, name] of [
    ["  async function openSceneSgbPicker(", "  ", "openSceneSgbPicker"],
    ["  async function openSceneSgsPicker(", "  ", "openSceneSgsPicker"],
    ["  async function cmdUidesignLoad(", "  ", "cmdUidesignLoad"],
  ]) {
    const start = APP.indexOf(from), body = APP.slice(start, APP.indexOf("\n  }\n", start) + 5);
    const loads = [];
    const box = {
      designDirty: true, cachedProjectRoot: "", UIDESIGN_DESIGN_REL: "d", isUiDesignStandalone: () => true, sceneFiles: { isReady: () => true }, mayReplaceDocument: async (id) => { loads.push("ask " + id); return false; },
      invoke: async (n) => { loads.push(n); throw new Error("x"); }, loadSceneBundleFromProject: async () => loads.push("load"), loadSceneSgsFromProject: async () => loads.push("load"),
      toast() {}, setStatus() {}, setUidesignStatus() {},
    };
    vm.createContext(box);
    vm.runInContext(body + ";this.run = " + name + ";", box);
    await box.run();
    assert.deepEqual(loads, ["ask " + (name === "cmdUidesignLoad" ? "design" : "scene")], name);
    assert.ok(to);
  }
});

test("saving the design: a failure is a failure, and only what was written counts as saved", async () => {
  const run = async (invoke) => {
    const box = {
      designDoc: { selection: "a" }, designDirty: true, savedDesign: null, cachedProjectRoot: "C:/a", UIDESIGN_DESIGN_REL: "d", invoke: async (n, a) => { if (n === "uidesign_load_design") throw "read .sgendesign: not found: x"; return invoke(box, a); },
      setUidesignPathDisplay() {}, setUidesignStatus() {}, setUidesignStatusBadge() {}, renderDesignCanvas() {}, toast() {},
    };
    vm.createContext(box);
    box.window = box;
    box.confirmSceneOverwrite = async () => false;
    vm.runInContext(read("scene-files-ui.js") + read("design-files-ui.js") + 'let designLeftOut = { rel: "", items: [] };' + slice("  async function askAboutLosses(", "  /**\n   * Puts a loaded scene") + slice("  async function readDesignFile(", "  async function cmdUidesignLoad(") + slice("  function backupNote(", "  /** Puts back") + ";this.run = saveUidesign;", box);
    const error = await box.run().then(() => null, (e) => String(e));
    return [box.designDirty, !!error];
  };
  assert.deepEqual(await run(() => ({})), [false, false]);
  assert.deepEqual(await run(() => { throw new Error("full"); }), [true, true]);
  assert.deepEqual(await run(() => ({ product_pass: true })), [true, true]);
  assert.deepEqual(await run((box) => { box.designDoc.selection = "b"; return {}; }), [true, false]);
});

test("leaving a field of the form without a change is no change", () => {
  const run = (width) => {
    const fields = { desName: "Form", desX: "0", desY: "0", desW: String(width), desH: "600", desZ: "0", desBehavior: "", desBdd: "", desTdd: "" };
    const node = { id: "r", type: "Form", props: { name: "Form", x: 0, y: 0, w: 800, h: 600, zIndex: 0 } };
    let dirty = 0;
    const box = {
      document: { getElementById: (id) => (id in fields ? { value: fields[id] } : null), querySelectorAll: () => [] },
      designDoc: { meta: { title: "Form", formSize: "800x600" }, nodes: [node], product_pass: false }, selectedDesignNode: () => node, ensureUiKindProperties: (n) => { n.properties ||= {}; },
      clampDesignFormDim: (v) => Number(v), DESIGN_FORM_MAX_W: 1, DESIGN_FORM_MAX_H: 1, applyValidatedKindProps() {}, designFormSizeToken: (w, h) => w + "x" + h,
      childDesignNodes: () => [], applyDesignSnap() {}, touchDesignDirty: () => { dirty += 1; }, renderDesignCanvas() {}, fillDesignProps() {},
    };
    vm.createContext(box);
    vm.runInContext(slice("  function applyPropsFromInputs(", "  function addPaletteNode(") + ";applyPropsFromInputs();", box);
    return dirty;
  };
  assert.equal(run(800), 0);
  assert.equal(run(900), 1);
});

test("what the page asks about: the editor its design, the main window scene, preferences and settings", async () => {
  const registered = (standalone, root, designError, designBlocked = null) => {
    const list = [], saved = [];
    const box = {
      isUiDesignStandalone: () => standalone, designDirty: true, sceneDirty: true, cachedProjectRoot: root, toast() {}, setStatus() {}, saveUidesign: async () => { if (designError) throw designError; saved.push("design"); },
      designBlocked, saveSceneBundleToProject: async () => saved.push("bundle"), saveSceneSgsToProject: async () => saved.push("scene"), keepArchDraft() {}, forgetArchDraft() {}, discardSceneChanges() {}, discardDesignChanges() {},
      window: {
        UnsavedChanges: { register: (s) => list.push(s), start: async () => {} },
        ProjectPreferencesUI: { hasUnsaved: () => true, save: async () => saved.push("preferences") },
        EluSlotSettingsUxMock: { hasUnsaved: () => true, saveAll: async () => ({ ok: false, message: "唯讀" }) },
      },
    };
    vm.createContext(box);
    vm.runInContext(slice("  function registerUnsavedSources(", "  /**\n   * 切換專案前") + ";registerUnsavedSources();", box);
    return { list, saved };
  };
  const editor = registered(true, "C:/a");
  assert.deepEqual(editor.list.map((s) => s.id), ["design", "preferences", "settings"]);
  await editor.list[0].save();
  assert.deepEqual(editor.saved, ["design"]);
  await assert.rejects(registered(true, "", "project_root not bound").list[0].save(), /還沒有開啟專案/);
  await assert.rejects(registered(true, "", "disk full").list[0].save(), (err) => err === "disk full");
  for (const kind of ["bundle", "ess"]) {
    const scene = registered(false, "C:/a", null, { kind });
    await scene.list[0].save();
    assert.deepEqual(scene.saved, [kind === "bundle" ? "bundle" : "scene"], "a scene with a design that is not loaded goes back where it came from");
  }
  const main = registered(false, "C:/a");
  assert.deepEqual(main.list.map((s) => [s.id, s.isDirty()]), [["scene", true], ["preferences", true], ["settings", true]]);
  await main.list[0].save();
  await main.list[1].save();
  assert.deepEqual(main.saved, ["scene", "preferences"]);
  await assert.rejects(main.list[2].save(), /唯讀/);
  const unbound = registered(false, "");
  await assert.rejects(unbound.list[0].save(), /還沒有開啟專案/);
  assert.deepEqual(unbound.saved, []);
  assert.match(APP, /\n  registerUnsavedSources\(\);\n/);
  assert.ok(read("index.html").indexOf("unsaved-changes-ui.js") < read("index.html").indexOf('src="app.js"') && read("index.html").includes("unsaved-changes-ui.js"));
});

test("preferences: save says why it did not work", async () => {
  const box = { console };
  box.window = box;
  vm.createContext(box);
  vm.runInContext(PREFERENCES, box);
  await assert.rejects(async () => box.ProjectPreferencesUI.save(), /尚未開啟專案/);
});

// ── PD-WINDOW-RELOAD-CLOSE-01: a window can be closed after its page was loaded again ──

// The page is new; the close listeners of the one before are still known, and nobody is behind them.
async function reload(p, label) {
  const w = makeWindow(p, label);
  w.closeListeners.push((event) => event.preventDefault());
  p.windows[label] = p.at[label] = w;
  await w.api.start();
  return w;
}

test("X after the page was loaded again: closes, or asks and then closes", async () => {
  for (const label of ["main", "ui-editor", "ui-viewer"]) for (const answer of [null, "save", "discard"]) {
    const p = await started([label]);
    await reload(p, label);
    const w = await reload(p, label);
    w.source("design", { dirty: !!answer });
    await w.pressX();
    assert.equal(w.open, !!answer);
    if (answer) await w.answer(answer);
    assert.deepEqual(p.destroyed, [label]);
  }
});

test("X after the page was loaded again: a cancel keeps the window, and the next X asks again", async () => {
  const p = await started(["ui-editor"]);
  const w = await reload(p, "ui-editor");
  w.source("design");
  for (let i = 1; i < 3; i += 1) {
    await w.pressX();
    await w.answer("cancel");
    assert.deepEqual([w.open, w.dialogs.length, p.close], [true, i, {}]);
  }
});

const told = (p, from = 0) => p.told.slice(from).map((x) => x.replace("ui-editor ", ""));

test("the host hears how far the page is: heard, a question on screen, the end of it", async () => {
  for (const [answer, end] of [["discard", "go"], ["save", "go"], ["cancel", "stay"]]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"];
    w.source("design");
    await w.pressX();
    assert.deepEqual(told(p), ["ready", "heard", "busy 1"]);
    await w.pressX();
    assert.deepEqual(told(p, 3), ["heard", "busy 1"], "the same question");
    await w.answer(answer);
    assert.deepEqual(told(p, 5), ["free 1", end + " 1"]);
    assert.equal(w.open, end === "stay");
  }
});

test("a close from before the page was ready is done when it is", async () => {
  for (const dirty of [false, true]) {
    const p = await started(["ui-editor"]);
    const w = makeWindow(p, "ui-editor");
    p.windows["ui-editor"] = w;
    await w.pressX();
    w.source("design", { dirty });
    await w.api.start();
    await settle();
    assert.deepEqual([w.open, w.dialogs.length], [dirty, dirty ? 1 : 0]);
  }
});

test("a close that is over is not asked about and closes nothing", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"], s = w.source("design");
  // The page looks after it only now; meanwhile the window was to be kept, or the host asks.
  for (const state of [undefined, { number: 1, dialog: true }]) {
    const press = w.pressX();
    p.close["ui-editor"] = state;
    await press;
    assert.deepEqual([w.open, w.dialogs.length], [true, 0]);
    delete p.close["ui-editor"];
  }
  // Over while the page looks what it has.
  s.isDirty = () => { p.close["ui-editor"] = undefined; return true; };
  await w.pressX();
  assert.deepEqual([w.open, w.dialogs.length], [true, 0]);
  s.isDirty = () => s.dirty;
  // The same while the page asks: the answer changes nothing, and the page says why.
  for (const answer of ["discard", "save"]) {
    s.dirty = true;
    await w.pressX();
    p.close["ui-editor"] = undefined;
    await w.answer(answer);
    assert.deepEqual([w.open, w.dialog()], [true, undefined]);
    assert.match(w.messages.pop(), /保留/);
    assert.ok(!s.log.includes("discard exit"));
  }
  // At the last moment.
  s.dirty = true;
  s.discard = () => { s.log.push("discard"); delete p.close["ui-editor"]; };
  await w.pressX();
  await w.answer("discard");
  assert.equal(w.open, true);
  assert.deepEqual(s.log.slice(-2), ["discard", "keep"]);
  s.dirty = false;
  await w.pressX();
  assert.equal(w.open, false);
});

test("a question that breaks and a close that fails are told to the host, which then asks itself", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  w.source("design", { isDirty: () => { throw new Error("broken"); } });
  await w.pressX();
  assert.deepEqual([w.open, told(p, 1)], [true, ["heard", "failed 1"]]);
  p.close = {};
  w.source("design", { dirty: false });
  w.failClose = true;
  await w.pressX();
  assert.deepEqual([w.open, told(p, 3)], [true, ["heard", "go 2", "failed 2"]]);
  p.close = {};
  w.failClose = false;
  await w.pressX();
  assert.equal(w.open, false);
});

test("the host cannot be told: nothing closes, and the next close works", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  w.failTold = true;
  await w.pressX();
  assert.equal(w.open, true);
  w.failTold = false;
  await w.pressX();
  assert.equal(w.open, false);
});

test("the question of a wizard is one on screen, until the wizard stays or goes", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"], z = wizardIn(w);
  await w.pressX();
  assert.deepEqual(told(p, 1), ["heard", "busy 1"]);
  await z.answer("stay");
  assert.deepEqual([told(p, 3), p.close], [["free 1", "stay 1"], {}]);
  z.creating = true;
  await w.pressX();
  assert.deepEqual([told(p, 5), p.close, z.asks], [["heard", "stay 2"], {}, 1]);
});

test("an answer goes to the newest close: a question that outlives its own is the one of the next", async () => {
  for (const [answer, open] of [["discard", false], ["cancel", true]]) {
    const p = await started(["ui-editor"]);
    const w = p.at["ui-editor"];
    w.source("design");
    await w.pressX();
    // The system asked meanwhile, and the window was to be kept.
    delete p.close["ui-editor"];
    await w.pressX();
    assert.deepEqual([w.dialogs.length, told(p, 3)], [1, ["heard", "busy 2"]]);
    await w.answer(answer);
    assert.deepEqual([w.open, w.messages], [open, []]);
    assert.ok(!told(p).some((x) => /^(free|go|stay) 1/.test(x)));
  }
});

test("a close that comes while the answer is on its way is asked about, or gets it", async () => {
  // The first close is over for the host, and the page is about to say that it stays.
  let p = await started(["ui-editor"]);
  let w = p.at["ui-editor"];
  w.source("design");
  await w.pressX();
  w.after = async ({ state }) => {
    if (state === "heard") await settle(3);
    if (state !== "free" || p.last > 1) return;
    delete p.close["ui-editor"];
    void w.pressX();
    await settle(3);
  };
  await w.answer("cancel");
  await settle();
  assert.deepEqual([w.open, !!w.dialog(), w.dialogs.length, p.close["ui-editor"].number], [true, true, 2, 2]);
  // The system has ended the first close; the page is just hearing of the next one.
  p = await started(["ui-editor"]);
  w = p.at["ui-editor"];
  w.source("design");
  await w.pressX();
  delete p.close["ui-editor"];
  w.after = async ({ state }) => { if (state === "heard") { w.after = null; w.dialog().parts.discard.onclick(); await settle(5); } };
  await w.pressX();
  await settle();
  assert.deepEqual([w.open, w.messages], [false, []]);
});

test("another close comes back to the question that is open", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  w.source("design");
  await w.pressX();
  w.focused = null;
  await w.pressX();
  assert.equal(w.focused, w.dialog().parts.save);
});

test("while the browser asks, or the page is stopped by a message, the host knows it", async () => {
  const p = program(["ui-editor"]);
  const w = p.windows["ui-editor"], log = p.blocked;
  for (const name of ["alert", "confirm", "prompt"]) w.box[name] = function (...a) { log.push(name + a); return this.UnsavedChanges ? "answer" : ""; };
  await w.api.start();
  w.source("design");
  const both = ["ui-editor blocked", "ui-editor unblocked"];
  w.pageListeners.beforeunload({ preventDefault() {} });
  assert.deepEqual(log, both.slice(0, 1), "before the browser asks");
  await settle(250);
  assert.deepEqual(log.splice(0), both);
  for (const name of ["alert", "confirm", "prompt"]) {
    assert.equal(w.box[name]("a", "b"), "answer");
    assert.deepEqual(log, [both[0], name + "a,b"]);
    await settle(250);
    assert.deepEqual(log.splice(0), [both[0], name + "a,b", both[1]]);
  }
});

test("loading the page again asks when something is unsaved, and only then", async () => {
  const p = await started(["ui-editor"]);
  const w = p.at["ui-editor"];
  const leave = () => {
    const e = { preventDefault() { this.asked = true; } };
    assert.ok(w.pageListeners && w.pageListeners.beforeunload, "no listener");
    w.pageListeners.beforeunload(e);
    return e.asked === true;
  };
  const s = w.source("design");
  assert.equal(leave(), true);
  s.dirty = false;
  assert.equal(leave(), false);
  let open = true;
  w.box.ProjectWizardUI = { isOpen: () => open };
  assert.equal(leave(), true);
  open = false;
  assert.equal(leave(), false);
  s.isDirty = () => { throw new Error("broken"); };
  assert.equal(leave(), true);
});
