// PD-EDIT-UNDO-KEYS-01: Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z do what the window already can undo:
// the text in a text field, the cleared design in the editor, the selection in the main window.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, name), "utf8").replace(/\r\n/g, "\n");
const APP = read("app.js");
const RECOVERY = read("uidesign_recovery.js");
const settle = async () => { for (let i = 0; i < 40; i += 1) await new Promise(setImmediate); };
function slice(from, to) {
  const start = APP.indexOf(from), end = APP.indexOf(to, start);
  assert.ok(start >= 0 && end > start, from);
  return APP.slice(start, end);
}

const UNDO = [{ key: "z", ctrlKey: true }, { key: "Z", ctrlKey: true }, { key: "z", metaKey: true }];
const REDO = [
  { key: "y", ctrlKey: true }, { key: "Y", ctrlKey: true }, { key: "y", metaKey: true },
  { key: "z", ctrlKey: true, shiftKey: true }, { key: "Z", ctrlKey: true, shiftKey: true },
];
const BODY = { tagName: "BODY" };

/** One window: the real key handler and commands. `host` has the history of the selection. */
function open({ standalone = false, mode = "designer", embedded = false, dialog = false, host = { undo: 0, redo: 0 } } = {}) {
  const calls = [], said = [];
  let listener;
  const box = {
    console, Promise, String, Array, Object, JSON, Set, inspector: null, CMD_LABELS: {}, pendingGitWrite: null,
    isUiDesignStandalone: () => standalone,
    isUiDesignWindowOpen: () => standalone || embedded,
    uidesignChromeMode: mode,
    closeMenus() {}, showPanel() {}, selectWorkItem() {}, boardTasks: () => [], lastBoard: null,
    toast: (m) => said.push(m), setStatus: () => {},
    cachedProjectRoot: "C:\\p", activeRunId: null, UIDESIGN_DESIGN_REL: "design/main.sgendesign", DESIGN_GRID_DEFAULT: 8,
    designDoc: { nodes: ["full"], meta: {} }, designDirty: false,
    normalizeDesignFormRootSize() {}, markSceneDirty() {}, setDesignGridPx() {}, renderDesignCanvas() {}, fillDesignProps() {},
    invoke: async (name) => {
      calls.push(name);
      const project = () => ({ selected: [], can_undo: host.undo > 0, can_redo: host.redo > 0, message: name });
      if (name === "edit_undo") { if (!host.undo) throw "edit.undo：無可復原（歷史空）"; host.undo -= 1; host.redo += 1; }
      if (name === "edit_redo") { if (!host.redo) throw "edit.redo：無可重做"; host.redo -= 1; host.undo += 1; }
      return project();
    },
    document: {
      addEventListener: (type, fn) => { assert.equal(type, "keydown"); listener = fn; },
      getElementById: () => null, querySelectorAll: () => [],
      querySelector: (sel) => { assert.match(sel, /^dialog/); return dialog ? {} : null; },
    },
  };
  vm.createContext(box);
  vm.runInContext(
    RECOVERY +
      slice("  const designRecoveryHistory =", "  let designPlaceSeq") +
      slice("  function designRecoveryLive(", "  function cmdUidesignRecoveryPreview(") +
      slice("  function cmdUidesignRecoveryUndo(", "  function getDesignGridPx(") +
      slice("  function applyEditProjection(", '  document.querySelectorAll(".menu-wrap")') +
      slice('  document.addEventListener("keydown", function (ev) {\n    if (ev.key === "Escape")', '  bootGitUxMockIfPresent("dirty");') +
      `
      this.clear = () => {
        const plan = UidesignRecovery.prepare({ ...designRecoveryLive(), clearedDocument: { nodes: [], meta: {} } }).plan;
        return UidesignRecovery.confirm(plan, designRecoveryLive());
      };`,
    box
  );
  const press = async (held, target = BODY) => {
    let own = true;
    listener({ shiftKey: false, ctrlKey: false, metaKey: false, target, ...held, preventDefault: () => { own = false; } });
    await settle();
    return own;
  };
  return { box, calls, said, press, host, nodes: () => box.designDoc.nodes.length };
}

test("main: the keys undo and redo the selection, and do nothing at either end", async () => {
  for (const undo of UNDO) for (const redo of REDO) {
    const w = open({ host: { undo: 1, redo: 0 } });
    assert.equal(await w.press(undo), false);
    assert.deepEqual([w.host.undo, w.host.redo, w.said.length], [0, 1, 1]);
    await w.press(undo);
    assert.deepEqual([w.host.undo, w.host.redo, w.said.length], [0, 1, 1], "nothing left to undo");
    await w.press(redo);
    assert.deepEqual([w.host.undo, w.host.redo, w.said.length], [1, 0, 2]);
    await w.press(redo);
    assert.deepEqual([w.host.undo, w.host.redo, w.said.length], [1, 0, 2], "nothing left to redo");
    assert.equal(w.nodes(), 1);
  }
});

test("main: a key that is held down ends without a message at the last step", async () => {
  const w = open({ host: { undo: 2, redo: 0 } });
  await Promise.all([1, 2, 3, 4, 5].map(() => w.press(UNDO[0])));
  assert.deepEqual([w.host.undo, w.host.redo, w.said.length], [0, 2, 2]);
});

test("main: a failure of the host is no step back, and the keys still work after it", async () => {
  const w = open({ host: { undo: 1, redo: 0 } });
  const invoke = w.box.invoke;
  w.box.invoke = async () => { throw "busy"; };
  await w.press(UNDO[0]);
  w.box.invoke = invoke;
  await w.press(UNDO[0]);
  assert.equal(w.host.undo, 0);
});

test("editor: the keys undo and redo the cleared design, and never ask the host", async () => {
  for (const how of [{ standalone: true }, { embedded: true }]) for (const undo of UNDO) for (const redo of REDO) {
    const w = open({ ...how, host: { undo: 1, redo: 1 } });
    assert.equal(await w.press(undo), false);
    await w.press(redo);
    assert.deepEqual([w.nodes(), w.said], [1, []], "nothing was cleared");
    assert.ok(w.box.clear().ok);
    assert.equal(w.nodes(), 0);
    await w.press(redo);
    assert.deepEqual([w.nodes(), w.said], [0, []], "nothing to redo");
    await w.press(undo);
    assert.deepEqual([w.nodes(), w.said], [1, ["已復原文件清空"]]);
    await w.press(undo);
    assert.equal(w.said.length, 1, "nothing left to undo");
    await w.press(redo);
    assert.deepEqual([w.nodes(), w.said[1]], [0, "已重做文件清空"]);
    assert.deepEqual(w.calls, []);
  }
});

test("editor: newer changes are not undone", async () => {
  const w = open({ standalone: true });
  w.box.clear();
  w.box.designDoc.nodes.push("new");
  await w.press(UNDO[0]);
  assert.deepEqual([...w.box.designDoc.nodes], ["new"]);
  assert.match(w.said[0], /文件或專案已變更/);
});

test("preview: the keys do nothing", async () => {
  const w = open({ standalone: true, mode: "viewer", host: { undo: 1, redo: 1 } });
  w.box.clear();
  for (const key of [...UNDO, ...REDO]) assert.equal(await w.press(key), false);
  assert.deepEqual([w.nodes(), w.calls, w.said], [0, [], []]);
});

test("in a text field the keys are left to the text, in every window", async () => {
  const fields = [
    { tagName: "TEXTAREA" }, { tagName: "DIV", isContentEditable: true },
    ...["text", "search", "number", "password"].map((type) => ({ tagName: "INPUT", type })),
  ];
  for (const how of [{}, { standalone: true }, { dialog: true }]) for (const field of fields) for (const key of [...UNDO, ...REDO]) {
    const w = open({ ...how, host: { undo: 1, redo: 1 } });
    w.box.clear();
    assert.equal(await w.press(key, field), true);
    assert.deepEqual([w.nodes(), w.calls, w.said], [0, [], []]);
  }
});

test("a control without text is no text field", async () => {
  const controls = [{ tagName: "SELECT" }, { tagName: "BUTTON" }, ...["checkbox", "radio", "range", "button", "color", "file"].map((type) => ({ tagName: "INPUT", type }))];
  for (const control of controls) {
    const w = open({ host: { undo: 1, redo: 0 } });
    assert.equal(await w.press(UNDO[0], control), false);
    assert.equal(w.host.undo, 0);
  }
});

test("nothing is undone behind an open question", async () => {
  for (const how of [{}, { standalone: true }]) {
    const w = open({ ...how, dialog: true, host: { undo: 1, redo: 1 } });
    w.box.clear();
    for (const key of [...UNDO, ...REDO]) assert.equal(await w.press(key), false);
    assert.deepEqual([w.nodes(), w.calls, w.said], [0, [], []]);
  }
});
