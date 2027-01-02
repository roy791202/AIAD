// PD-P1-M01-WIZARD-CLOSE-01: nothing that was filled in is lost by accident, there is one
// wizard at a time, and the project under it is not switched.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const wizard = require("./project-wizard-ui.js");
const { Host } = require("./window-close-model.cjs");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8").replace(/\r\n/g, "\n");
const settle = async () => { for (let i = 0; i < 8; i += 1) await new Promise(setImmediate); };

function deferred() {
  const d = {};
  d.promise = new Promise((resolve, reject) => Object.assign(d, { resolve, reject }));
  return d;
}

// Minimal DOM: what the wizard touches, with dialogs that open and close like in the browser.
class El {
  constructor(tag, page) {
    Object.assign(this, { page, tagName: tag.toUpperCase(), style: {}, dataset: {}, className: "" });
    Object.assign(this, { children: [], parts: {}, listeners: {}, textContent: "", value: "", open: false });
  }
  setAttribute() {}
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  emit(type, event = {}) { for (const fn of this.listeners[type] || []) fn(event); }
  appendChild(c) { this.children.push(c); }
  focus() { this.page.focused = this; }
  contains(el) { return !!el && Object.values(this.parts).includes(el); }
  set innerHTML(html) {
    this.html = html;
    this.children = [];
    for (const m of html.matchAll(/data-(?:wiz|unsaved)="([^"]+)"/g)) this.parts[m[1]] = new El("x", this.page);
  }
  querySelector(sel) {
    const wiz = /data-(?:wiz|unsaved)="([^"]+)"/.exec(sel);
    if (wiz) return this.parts[wiz[1]];
    const all = (this.parts.fields || this).children.flatMap((r) => r.children);
    const name = /data-field="([^"]+)"/.exec(sel);
    return (name ? all.find((e) => e.dataset.field === name[1]) : all[0]) || null;
  }
  showModal() { assert.equal(this.open, false, "showModal of an open dialog"); this.open = true; this.page.top = this; }
  close() {
    if (!this.open) return;
    this.open = false;
    setImmediate(() => this.emit("close"));
  }
  remove() { this.removed = true; }
}

async function open(t, reply = {}) {
  const calls = [];
  const page = { dialogs: [], closeListeners: [], windowClosed: 0 };
  const host = new Host();
  global.document = { createElement: (tag) => new El(tag, page), body: { appendChild: (d) => page.dialogs.push(d) } };
  global.alert = (text) => calls.push("alert " + text);
  const window = {
    onCloseRequested: async (fn) => {
      page.closeListeners.push(fn);
    },
    close: async () => { await page.pressX(); },
  };
  page.pressX = async () => {
    if (host.wanted() === "close") { page.windowClosed += 1; return; }
    for (const fn of [...page.closeListeners]) {
      const event = { prevented: false, preventDefault() { this.prevented = true; } };
      const done = fn(event);
      assert.equal(event.prevented, true, "the window would be destroyed without permission");
      void done;
    }
    await settle();
  };
  global.__TAURI__ = { event: { listen: async () => {} }, window: { getCurrentWindow: () => window }, core: { invoke: async (name, payload) => {
    if (name === "window_close_told") return host.told(payload.args.state, payload.args.number)[0];
    calls.push(name);
    if (reply[name]) { const answer = await reply[name](payload && payload.args); if (answer !== undefined) return answer; }
    if (name === "wizard_begin") return { token: "t" };
    if (name === "wizard_apply_step") return { validation: { ok: true }, view: {} };
    if (name === "wizard_commit") return { projectRoot: "C:\\Demo" };
    return {};
  } } };
  t.after(async () => {
    // Leave no wizard behind: the module only has one.
    for (let i = 0; i < 5 && wizard.isOpen && wizard.isOpen(); i += 1) {
      const ask = page.dialogs.slice(1).find((d) => d.open);
      if (ask) ask.parts.discard.onclick(); else page.dialogs[0].parts.cancel.onclick();
      await settle();
    }
    delete global.document; delete global.__TAURI__; delete global.alert; delete global.UnsavedChanges;
  });
  delete require.cache[require.resolve("./unsaved-changes-ui.js")];
  page.unsaved = require("./unsaved-changes-ui.js");
  await page.unsaved.start();
  const outcome = { state: "pending" };
  wizard.run({ selection: "s", name: "Demo" }).then(
    (value) => Object.assign(outcome, { state: "resolved", value }),
    (error) => Object.assign(outcome, { state: "rejected", error })
  );
  await settle();
  const dialog = page.dialogs[0];
  const w = {
    calls, page, outcome, dialog, part: (name) => dialog.parts[name],
    field: (name) => dialog.querySelector(`[data-field="${name}"]`),
    asks: () => page.dialogs.slice(1).filter((d) => d.open),
    asked: () => page.dialogs.length - 1,
    count: (name) => calls.filter((c) => c === name).length,
    click: async (name) => { dialog.parts[name].onclick(); await settle(); },
    answer: async (name) => { w.asks()[0].parts[name].onclick(); await settle(); },
    toLast: async () => { while (!/^6/.test(dialog.parts.title.textContent)) await w.click("next"); },
    esc: async () => {
      let prevented = false;
      dialog.emit("cancel", { preventDefault() { prevented = true; } });
      if (!prevented) dialog.close();
      await settle();
    },
  };
  return w;
}

const WAYS = {
  Esc: (w) => w.esc(),
  "the cancel button": (w) => w.click("cancel"),
  "a close forced by the browser": async (w) => { w.dialog.close(); await settle(); },
  "the window": (w) => w.page.pressX(),
};

for (const [way, act] of Object.entries(WAYS)) {
  const isWindow = way === "the window";
  // The wizard goes with its window; the host then lets go of it.
  const ended = (w) => {
    assert.deepEqual(w.outcome, isWindow ? { state: "pending" } : { state: "resolved", value: null });
    assert.equal(w.count("wizard_cancel"), isWindow ? 0 : 1);
    assert.equal(w.page.windowClosed, isWindow ? 1 : 0);
    assert.equal(w.page.closeListeners.length, 1, "only one decides about the window");
  };

  test(`close: ${way} ends an untouched wizard without a question`, async (t) => {
    const w = await open(t);
    await act(w);
    assert.equal(w.asked(), 0);
    ended(w);
  });

  test(`close: ${way} asks before anything filled in is lost`, async (t) => {
    const w = await open(t);
    w.field("purpose").value = "why";
    await act(w);
    assert.equal(w.asks().length, 1);
    const html = w.asks()[0].html;
    assert.match(html, />放棄內容<\/button>/);
    assert.match(html, />繼續填寫<\/button>/);
    // The same again while it asks: still one question.
    if (isWindow) await act(w);
    assert.equal(w.asked(), 1);

    await w.answer("keep");
    assert.equal(w.outcome.state, "pending");
    assert.equal(w.dialog.open, true);
    assert.equal(w.asks().length, 0);
    assert.equal(w.count("wizard_cancel") + w.page.windowClosed, 0);
    assert.equal(w.field("purpose").value, "why");

    await act(w);
    await w.answer("discard");
    assert.equal(w.asked(), 2);
    ended(w);
  });
}

test("close: Esc in the question goes on with the wizard", async (t) => {
  const w = await open(t);
  w.field("purpose").value = "why";
  await w.esc();
  w.asks()[0].close(); // what the browser does by itself
  await settle();
  assert.equal(w.asks().length, 0);
  assert.equal(w.outcome.state, "pending");
  await w.esc();
  await w.answer("discard");
  assert.equal(w.outcome.state, "resolved");
});

test("close: every field counts, on every step; the given name and cleared fields do not", async (t) => {
  for (const f of wizard.STEPS.flatMap((s) => s.fields)) {
    const w = await open(t);
    const key = wizard.STEPS.find((s) => s.fields.includes(f)).title;
    while (w.part("title").textContent !== key) await w.click("next");
    const el = w.field(f.name);
    const before = f.type === "checkbox" ? el.checked : el.value;
    const set = (value) => { if (f.type === "checkbox") el.checked = value; else el.value = value; };
    set(f.type === "checkbox" ? true : "x");
    await w.esc();
    assert.equal(w.asked(), 1, f.name);
    await w.answer("keep");
    if (f.name !== "name") {
      await w.toLast();
      await w.esc();
      assert.equal(w.asked(), 2, f.name + " from the last step");
      await w.answer("keep");
      while (w.part("title").textContent !== key) await w.click("back");
    }
    const again = w.field(f.name);
    if (f.type === "checkbox") again.checked = before; else again.value = f.name === "name" ? " Demo " : "  ";
    const asked = w.asked();
    await w.esc();
    assert.equal(w.asked(), asked, f.name + " cleared");
    assert.equal(w.outcome.state, "resolved");
  }
});

test("close: a creation is neither closed nor sent twice", async (t) => {
  for (const filled of [false, true]) {
    for (const result of ["ok", "failed"]) {
      const gate = deferred();
      const w = await open(t, { wizard_commit: () => gate.promise });
      if (filled) w.field("purpose").value = "why";
      await w.toLast();
      await w.click("next");
      for (const act of Object.values(WAYS)) {
        await act(w);
        assert.equal(w.dialog.open, true);
        assert.equal(w.asked(), 0);
        assert.match(w.part("notice").textContent, /正在建立專案/);
      }
      await w.click("next");
      await w.click("relocate");
      await w.click("back");
      assert.equal(w.count("wizard_commit"), 1);
      assert.equal(w.count("wizard_cancel") + w.page.windowClosed, 0);
      assert.equal(w.outcome.state, "pending");
      if (result === "ok") {
        gate.resolve({ projectRoot: "C:\\Demo" });
        await settle();
        assert.deepEqual(w.outcome.value, { status: "ok", path: "C:\\Demo" });
        assert.equal(w.count("wizard_cancel"), 0);
      } else {
        gate.reject({ code: "failed", message: "滿了" });
        await settle();
        if (!filled) {
          // Forced to close with nothing to lose: it ends now, and the caller says why.
          assert.equal(String(w.outcome.error), "滿了");
          assert.equal(w.count("wizard_cancel"), 1);
          continue;
        }
        assert.equal(w.outcome.state, "pending");
        assert.equal(w.part("status").textContent, "滿了");
        assert.equal(w.part("notice").textContent, "");
        await w.esc();
        assert.equal(w.asked(), 1);
        await w.answer("discard");
        assert.equal(w.outcome.state, "resolved");
      }
    }
  }
});

test("close: a creation that begins or ends while it asks is respected", async (t) => {
  // The window can ask while the host is still preparing.
  for (const finished of [false, true]) {
    const prepare = deferred();
    const gate = deferred();
    const w = await open(t, { wizard_prepare_preferences: () => prepare.promise, wizard_commit: () => gate.promise });
    w.field("purpose").value = "why";
    await w.toLast();
    await w.click("next");
    await w.page.pressX();
    assert.equal(w.asks().length, 1);
    prepare.resolve({});
    await settle();
    if (finished) {
      gate.resolve({ projectRoot: "C:\\Demo" });
      await settle();
      assert.equal(w.asks().length, 0);
    } else {
      await w.answer("discard");
      assert.match(w.part("notice").textContent, /正在建立專案/);
      gate.resolve({ projectRoot: "C:\\Demo" });
      await settle();
    }
    assert.equal(w.page.windowClosed, 0);
    assert.equal(w.outcome.value.status, "ok");
  }
});

test("close: the window goes although a step is being checked, and nothing is created", async (t) => {
  const prepare = deferred();
  const w = await open(t, { wizard_prepare_preferences: () => prepare.promise });
  w.field("purpose").value = "why";
  await w.toLast();
  await w.click("next");
  await w.page.pressX();
  await w.answer("discard");
  assert.equal(w.page.windowClosed, 1);
  prepare.resolve({});
  await settle();
  assert.equal(w.count("wizard_commit"), 0);
  assert.equal(w.outcome.state, "pending");
});

test("close: the window goes although the preference choice is open, and nothing is created", async (t) => {
  const choice = deferred();
  global.ProjectPreferencesUI = { chooseNewProject: () => choice.promise };
  t.after(() => { delete global.ProjectPreferencesUI; });
  const w = await open(t);
  w.field("purpose").value = "why";
  await w.toLast();
  await w.click("next");
  await w.page.pressX();
  await w.answer("discard");
  choice.resolve({ presetId: "p" });
  await settle();
  assert.deepEqual([w.page.windowClosed, w.count("wizard_prepare_preferences"), w.count("wizard_commit")], [1, 0, 0]);
});

test("close: the question is on top although the browser closed the wizard after Esc", async (t) => {
  const w = await open(t);
  w.field("purpose").value = "why";
  for (const button of ["keep", "discard"]) {
    // Repeated Esc: the browser tells the wizard and closes it all the same.
    w.dialog.emit("cancel", { preventDefault() {} });
    w.dialog.close();
    await settle();
    assert.equal(w.asks().length, 1);
    assert.equal(w.page.top, w.asks()[0]);
    assert.equal(w.dialog.open, true);
    await w.answer(button);
    assert.equal(w.outcome.state, button === "keep" ? "pending" : "resolved");
  }
  assert.equal(w.asked(), 2);
  assert.equal(w.count("wizard_cancel"), 1);
});

test("close: the Esc key itself is handled, so the browser cannot close both dialogs with it", async (t) => {
  const w = await open(t);
  w.field("purpose").value = "why";
  const press = async (dialog, extra) => {
    const event = { key: "Escape", target: {}, prevented: false, preventDefault() { this.prevented = true; }, ...extra };
    dialog.emit("keydown", event);
    await settle();
    return event.prevented;
  };
  for (let i = 1; i <= 3; i += 1) {
    assert.equal(await press(w.dialog), true);
    assert.equal(w.asks().length, 1);
    assert.equal(w.asked(), i);
    const ask = w.asks()[0];
    // Held down, it does not answer the question it has just asked.
    assert.equal(await press(ask, { repeat: true }), true);
    assert.equal(w.asks().length, 1);
    assert.equal(await press(ask, { key: "Enter" }), false);
    assert.equal(await press(ask), true);
    assert.equal(w.asks().length, 0);
    assert.equal(await press(w.dialog, { repeat: true }), true);
    assert.equal(w.asks().length, 0);
  }
  // Esc of an input method belongs to it.
  assert.equal(await press(w.dialog, { isComposing: true }), false);
  assert.equal(w.asked(), 3);
  w.field("purpose").value = "";
  await press(w.dialog);
  assert.equal(w.outcome.state, "resolved");
});

test("close: two ways at once share one question, and the window closes once", async (t) => {
  const w = await open(t);
  w.field("purpose").value = "why";
  await w.esc();
  await w.page.pressX();
  await w.page.pressX();
  assert.equal(w.asked(), 1);
  await w.answer("discard");
  assert.equal(w.asked(), 1);
  assert.equal(w.count("wizard_cancel"), 1);
  assert.equal(w.page.windowClosed, 1);
  assert.equal(w.outcome.state, "resolved");
});

test("close: Esc does nothing while a step is being checked", async (t) => {
  const gate = deferred();
  const w = await open(t, { wizard_apply_step: () => gate.promise });
  await w.click("next");
  await w.esc();
  await w.click("cancel");
  gate.resolve();
  await settle();
  assert.equal(w.outcome.state, "pending");
  assert.match(w.part("title").textContent, /^2/);
});

test("close: a creation stays on screen however often the browser closes it", async (t) => {
  const gate = deferred();
  const w = await open(t, { wizard_commit: () => gate.promise });
  await w.toLast();
  await w.click("next");
  for (let i = 0; i < 3; i += 1) {
    w.dialog.close();
    await settle();
    assert.equal(w.dialog.open, true);
  }
  gate.resolve({ projectRoot: "C:\\Demo" });
  await settle();
  assert.equal(w.outcome.value.status, "ok");
});

test("quit: the wizard says whether there is something to ask about", async (t) => {
  assert.equal(await wizard.confirmQuit(), "nothing");
  const gate = deferred();
  const w = await open(t, { wizard_commit: () => gate.promise });
  assert.equal(await wizard.confirmQuit(), "nothing");
  assert.equal(w.asked(), 0);
  w.field("purpose").value = "why";
  for (const [button, answer] of [["keep", "stay"], ["discard", "discard"]]) {
    const quit = wizard.confirmQuit();
    await settle();
    await w.answer(button);
    assert.equal(await quit, answer);
    // The app is not gone yet: if it stays, so does the wizard.
    assert.equal(w.outcome.state, "pending");
    if (answer === "discard") {
      assert.equal(await wizard.confirmQuit(), "discard", "answered already");
      wizard.goOn();
    }
  }
  await w.toLast();
  await w.click("next");
  assert.equal(await wizard.confirmQuit(), "stay");
  assert.equal(w.asked(), 2);
  assert.match(w.part("notice").textContent, /正在建立專案/);
  gate.resolve({ projectRoot: "C:\\Demo" });
  await settle();
});

test("close: the question does not say there is no project when nobody knows", async (t) => {
  const w = await open(t, { wizard_commit: () => Promise.reject(new Error("ipc closed")) });
  w.field("purpose").value = "why";
  await w.esc();
  assert.match(w.asks()[0].html, /專案還沒有建立/);
  await w.answer("keep");
  await w.toLast();
  await w.click("next");
  await w.esc();
  assert.doesNotMatch(w.asks()[0].html, /還沒有建立/);
  assert.match(w.asks()[0].html, /專案可能已經建立/);
  await w.answer("discard");
  assert.match(String(w.outcome.error), /專案可能已經建立/);
});

test("one wizard: a second run comes back to the first", async (t) => {
  const w = await open(t);
  w.page.focused = null;
  assert.equal(await wizard.run({ selection: "other", name: "Other" }), null);
  assert.equal(w.count("wizard_begin"), 1);
  assert.equal(w.page.dialogs.length, 1);
  assert.equal(w.page.focused, w.field("name"));
  assert.equal(w.outcome.state, "pending");
  wizard.notice("先完成");
  assert.equal(w.part("notice").textContent, "先完成");
  await w.click("next");
  assert.equal(w.part("notice").textContent, "");
  await w.esc();
  assert.equal(wizard.isOpen(), false);
  // And then there can be a new one.
  const again = await open(t);
  assert.equal(again.count("wizard_begin"), 1);
});

test("one wizard: a wizard that could not begin does not stay in the way", async (t) => {
  let fail = true;
  const w = await open(t, { wizard_begin: () => (fail ? Promise.reject({ code: "failed", message: "x" }) : undefined) });
  assert.equal(w.outcome.value, null);
  assert.equal(wizard.isOpen(), false);
  fail = false;
  void wizard.run({ selection: "s", name: "Demo" });
  await settle();
  assert.equal(wizard.isOpen(), true);
});

// The commands of the app: the real source with stand-ins around it.
function slice(from, to) {
  const start = APP.indexOf(from);
  assert.ok(start >= 0, from);
  const end = APP.indexOf(to, start);
  assert.ok(end > start, to);
  return APP.slice(start, end);
}

function app(over = {}) {
  const log = [];
  const keys = [];
  const wizardState = { open: false, gate: null, notices: [] };
  const box = {
    log, wizardState, console, String, Promise, Object, inspector: null, pendingGitWrite: null, CMD_LABELS: {},
    isUiDesignStandalone: () => false,
    toast: (m) => log.push("toast " + m), setStatus: () => {}, closeMenus: () => {}, showPanel: () => {},
    bindPickedProjectRoot: async (pick, label) => { log.push(`bind ${label} ${pick.path}`); },
    invoke: async (name) => { log.push(name); return over[name] ? over[name]() : { status: "ok", path: "C:\\p", selection: "s" }; },
    document: { querySelectorAll: () => [], addEventListener: (type, fn) => { if (type === "keydown") keys.push(fn); } },
    navigator: over.navigator || {},
    window: {
      prompt: () => { log.push("prompt"); return "Demo"; },
      confirm: (m) => { log.push("confirm " + m); return true; },
      ProjectWizardUI: {
        run: () => { log.push("run"); wizardState.open = true; wizardState.gate = deferred(); return wizardState.gate.promise.finally(() => { wizardState.open = false; }); },
        isOpen: () => wizardState.open,
        focus: () => log.push("focus"),
        notice: (m) => wizardState.notices.push(m),
      },
      // What is asked is tested with the real one.
      UnsavedChanges: {
        alone: (work) => work(),
        askAll: async () => { log.push("askAll"); return over.quit ?? null; },
      },
    },
  };
  vm.createContext(box);
  vm.runInContext(
    slice("  async function cmdFileQuit(", "  /** Shared bind path") +
      slice("  function runCommand(", '  document.querySelectorAll(".menu-wrap")') +
      slice('  document.addEventListener("keydown", function (ev) {\n    if (ev.key === "Escape") {\n      closeMenus();', "  bootGitUxMockIfPresent(") +
      "\nthis.runCommand = runCommand;",
    box
  );
  const press = (key) => keys.forEach((fn) => fn({ key, ctrlKey: true, preventDefault() {} }));
  const count = (text) => log.filter((l) => l.startsWith(text)).length;
  return { ...box, press, count };
}

const NEW = { menu: (a) => a.runCommand("file.new"), "Ctrl+N": (a) => a.press("n") };
const OPEN = { menu: (a) => a.runCommand("file.open"), switch: (a) => a.runCommand("project.switch"), "Ctrl+O": (a) => a.press("o") };

test("one wizard: every way to a new project comes back to the open one", async () => {
  const a = app();
  a.runCommand("file.new");
  await settle();
  assert.equal(a.count("run"), 1);
  let focused = 0;
  for (const [way, act] of Object.entries(NEW)) {
    act(a);
    await settle();
    assert.equal(a.count("focus"), (focused += 1), way);
    assert.equal(a.count("prompt") + a.count("run") + a.count("host_pick"), 3, way);
  }
  a.wizardState.gate.resolve({ status: "ok", path: "C:\\p\\Demo" });
  await settle();
  assert.equal(a.count("bind 新增專案 C:\\p\\Demo"), 1);
  a.runCommand("file.new");
  await settle();
  assert.equal(a.count("run"), 2);
});

test("switching: every way is stopped with a hint while there is a wizard, and works after it", async () => {
  const a = app();
  a.runCommand("file.new");
  await settle();
  let stopped = 0;
  for (const [way, act] of Object.entries(OPEN)) {
    act(a);
    await settle();
    stopped += 1;
    assert.equal(a.count("host_pick"), 1, way);
    assert.equal(a.count("bind"), 0, way);
    assert.equal(a.wizardState.notices.length, stopped, way);
    assert.match(a.wizardState.notices.at(-1), /請先完成或關閉精靈/);
    assert.equal(a.count("toast " + a.wizardState.notices.at(-1)), stopped);
  }
  a.wizardState.gate.resolve(null);
  await settle();
  for (const act of Object.values(OPEN)) { act(a); await settle(); }
  assert.equal(a.count("bind 開啟專案"), 3);
});

test("switching: also while the folder of either is being picked", async () => {
  for (const [first, others] of [["file.new", { ...NEW, ...OPEN }], ["file.open", { ...NEW, ...OPEN }]]) {
    const pick = deferred();
    const a = app({ host_pick_project_directory: () => pick.promise });
    a.runCommand(first);
    await settle();
    for (const act of Object.values(others)) { act(a); await settle(); }
    assert.equal(a.count("host_pick"), 1);
    assert.equal(a.count("prompt"), first === "file.new" ? 1 : 0);
    assert.equal(a.count("run"), 0);
    pick.resolve({ status: "ok", path: "C:\\p", selection: "s" });
    await settle();
    assert.equal(a.count("run") + a.count("bind"), 1);
  }
});

test("switching: a failure or a cancelled choice does not block the next try", async () => {
  for (const cmd of ["file.new", "file.open"]) {
    let n = 0;
    const a = app({ host_pick_project_directory: () => { n += 1; if (n === 1) throw new Error("x"); return { status: "cancelled" }; } });
    for (let i = 1; i <= 3; i += 1) {
      a.runCommand(cmd);
      await settle();
      assert.equal(a.count("host_pick"), i);
    }
  }
});

test("switching: another window of the app counts too", async () => {
  let held = true;
  const locks = { request: async (name, options, fn) => { assert.equal(options.ifAvailable, true); return fn(held ? null : { name }); } };
  const a = app({ navigator: { locks } });
  for (const act of [...Object.values(NEW), ...Object.values(OPEN)]) { act(a); await settle(); }
  assert.equal(a.count("host_pick") + a.count("prompt"), 0);
  assert.equal(a.count("toast"), 5);
  held = false;
  a.runCommand("file.open");
  await settle();
  assert.equal(a.count("bind"), 1);
});

test("quit: its own question only if nothing else was asked", async () => {
  const quit = async (answer) => {
    const a = app({ quit: answer && { ...answer, commit: async () => {}, undo() {} } });
    a.runCommand("file.quit");
    await settle();
    return [a.count("askAll"), a.count("confirm "), a.count("host_request_shutdown")];
  };
  assert.deepEqual(await quit({ asked: false }), [1, 1, 1]);
  assert.deepEqual(await quit({ asked: true }), [1, 0, 1]);
  assert.deepEqual(await quit(null), [1, 0, 0]);
});

/** Something unsaved beside the wizard. */
function scene(w) {
  const s = { id: "scene", label: "scene", dirty: true, log: [], isDirty: () => s.dirty, save: async () => { s.dirty = false; }, discard: () => s.log.push("discard"), keep: () => s.log.push("keep") };
  w.page.unsaved.register(s);
  s.asks = () => w.page.dialogs.filter((d) => d.open && d.id === "unsaved-ask");
  s.answer = async (name) => { s.asks()[0].parts[name].onclick(); await settle(); await settle(); };
  return s;
}

test("the window: unsaved changes are asked about first, and staying for either keeps the wizard", async (t) => {
  const w = await open(t), s = scene(w);
  const wizardAsks = () => w.asks().filter((d) => d.id !== "unsaved-ask");
  w.field("purpose").value = "mine";
  const all = () => [s.asks().length, wizardAsks().length, w.page.windowClosed, w.dialog.open];
  await w.page.pressX();
  assert.deepEqual(all(), [1, 0, 0, true]);
  await s.answer("cancel");
  assert.deepEqual(all(), [0, 0, 0, true]);
  for (const button of ["keep", "discard"]) {
    await w.page.pressX();
    // Closing it again and again decides nothing.
    await w.page.pressX();
    await s.answer("discard");
    assert.deepEqual(all(), [0, 1, 0, true], button);
    await w.page.pressX();
    await w.page.pressX();
    await settle();
    assert.deepEqual([all(), s.log], [[0, 1, 0, true], []], button);
    wizardAsks()[0].parts[button].onclick();
    await settle(); await settle();
  }
  assert.deepEqual([w.page.windowClosed, s.log], [1, ["discard"]]);
});

test("the window: a question that the wizard has open already is the first one", async (t) => {
  const w = await open(t), s = scene(w);
  w.field("purpose").value = "mine";
  await w.esc();
  await w.page.pressX();
  assert.deepEqual([s.asks().length, w.asks().length], [0, 1]);
  await w.answer("discard");
  await settle();
  assert.deepEqual([s.asks().length, w.outcome.state, w.page.windowClosed], [1, "resolved", 0]);
  await s.answer("save");
  assert.equal(w.page.windowClosed, 1);
});

test("the window: if it does not close after all, the wizard is there and can create", async (t) => {
  const w = await open(t);
  w.field("purpose").value = "mine";
  const close = global.__TAURI__.window.getCurrentWindow();
  close.close = async () => { throw new Error("no"); };
  await w.page.pressX();
  await w.answer("discard");
  await settle();
  assert.deepEqual([w.page.windowClosed, w.dialog.open, w.outcome.state], [0, true, "pending"]);
  await w.toLast();
  await w.click("next");
  await settle();
  assert.equal(w.outcome.value.status, "ok");
});

test("the window: while the project is created, unsaved changes are no question", async (t) => {
  const gate = deferred();
  const w = await open(t, { wizard_commit: () => gate.promise }), s = scene(w);
  await w.toLast();
  await w.click("next");
  await w.page.pressX();
  assert.deepEqual([s.asks().length, w.page.windowClosed], [0, 0]);
  gate.resolve({ projectRoot: "C:\\Demo" });
  await settle();
  assert.equal(w.outcome.state, "resolved");
});
