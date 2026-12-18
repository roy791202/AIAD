"use strict";
// S-GITUX-MOCK-FIX-01: git-ux-mock.js must compile, register its API, and keep
// the live-summary note inside changes()'s template only when state.live.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SOURCE = fs.readFileSync(path.join(__dirname, "git-ux-mock.js"), "utf8");
const LIVE_NOTE = "狀態來自 git_workbench_summary";

function makeElement() {
  const el = {
    innerHTML: "",
    textContent: "",
    value: "",
    hidden: false,
    disabled: false,
    checked: false,
    title: "",
    dataset: {},
    style: {},
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    addEventListener() {},
    removeEventListener() {},
    setAttribute() {},
    getAttribute: () => null,
    focus() {},
    close() {},
    showModal() {},
    querySelector: () => null,
    querySelectorAll: () => [],
  };
  return el;
}

function makeDocument() {
  const byId = new Map();
  const get = (key) => {
    if (!byId.has(key)) byId.set(key, makeElement());
    return byId.get(key);
  };
  // The mock resolves nodes via #git-ux-root.querySelector(...), so the root
  // double shares the same selector-keyed registry as the document.
  get("#git-ux-root").querySelector = get;
  return {
    querySelector: (sel) => get(sel),
    getElementById: (id) => get("#" + id),
    querySelectorAll: () => [],
    addEventListener() {},
    removeEventListener() {},
    activeElement: null,
    views: () => get("#git-ux-view"),
  };
}

function loadMock() {
  const document = makeDocument();
  const sandbox = { document, console, setTimeout, clearTimeout };
  sandbox.globalThis = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(SOURCE, sandbox, { filename: "git-ux-mock.js" });
  return { sandbox, document };
}

test("git_ux_mock_syntax_fix_1_compiles_without_syntaxerror", () => {
  assert.doesNotThrow(() => new vm.Script(SOURCE, { filename: "git-ux-mock.js" }));
});

test("git_ux_mock_syntax_fix_2_registers_boot_api", () => {
  const { sandbox } = loadMock();
  assert.equal(typeof sandbox.EluSlotGitUxMock.boot, "function");
});

test("git_ux_mock_syntax_fix_3_live_note_present_only_when_live", () => {
  const live = loadMock();
  live.sandbox.EluSlotGitUxMock.mountLive({});
  assert.equal(live.sandbox.EluSlotGitUxMock.isLive(), true);
  const liveHtml = live.document.views().innerHTML;
  assert.ok(liveHtml.includes(LIVE_NOTE), "live mode must include the summary note");

  const mock = loadMock();
  mock.sandbox.EluSlotGitUxMock.init("dirty");
  assert.equal(mock.sandbox.EluSlotGitUxMock.isLive(), false);
  const mockHtml = mock.document.views().innerHTML;
  assert.ok(mockHtml.length > 0, "changes view must have rendered");
  assert.ok(!mockHtml.includes(LIVE_NOTE), "non-live mode must not include the note");
});
