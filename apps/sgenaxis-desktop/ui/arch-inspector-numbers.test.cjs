// S-UIPARAM-FIX-B3-NUM-1..9 — 架構 DAG Inspector 數值欄位驗證（PD-UIPARAM-FIX-B3-NUM-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B3-arch-inspector.json UIP-B3-06、UIP-B3-11、UIP-B3-12（modify），
//       ui-parameters.md R-UI-33、R-UI-37、R-UI-38。
// 範圍（PM 決定）：只驗 Inspector 套用路徑；讀 esml 的同一套規則另開卡（需要 DOMParser，不在本卡）。
// 「reject」＝不採用這次的輸入，欄位值維持原值。
// 做法：從 app.js 切出真正的 readArchCommonInspector、applyArchInspectorInputs、ensureWorkItemFields、
//       normalizeDeploymentType、ensureDeploymentFields、isArchDeploymentNode、isArchWorkItemNode，
//       在 vm 裡用替身的 DOM 執行。實作若要新增 helper，必須放在這些切片範圍內。
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8");

function slice(startMarker, endMarker) {
  const start = APP.indexOf(startMarker);
  assert.ok(start >= 0, "app.js 找不到 " + startMarker);
  const end = APP.indexOf(endMarker, start + startMarker.length);
  assert.ok(end > start, "app.js 找不到 " + endMarker);
  return APP.slice(start, end);
}

function fnSlice(name) {
  const start = APP.indexOf("  function " + name + "(");
  assert.ok(start >= 0, "app.js 找不到 function " + name);
  const m = /\n  (async )?function [A-Za-z0-9_]+\(/g;
  m.lastIndex = start + 10;
  const next = m.exec(APP);
  assert.ok(next, "找不到 " + name + " 的下一個函式");
  return APP.slice(start, next.index + 1);
}

const SRC = [
  fnSlice("isArchDeploymentNode"),
  fnSlice("isArchWorkItemNode"),
  fnSlice("ensureWorkItemFields"),
  fnSlice("normalizeDeploymentType"),
  fnSlice("ensureDeploymentFields"),
  fnSlice("normalizeArchInt"),
  fnSlice("readArchCommonInspector"),
  slice("  function applyArchInspectorInputs(", "  function setArchInspectorTab("),
].join("\n");

function makeEnv(node, values) {
  const noop = () => {};
  const vals = Object.assign({}, values);
  const ctx = {
    archEditMode: true,
    archSelectedId: node.id,
    archSelectedModuleSlotId: null,
    WORKITEM_WORKFLOW_STATUSES: ["NotStarted", "InProgress", "Done"],
    WORKITEM_TEST_STATUSES: ["NotRun", "Pass", "Fail"],
    DEPLOYMENT_TYPES: ["local", "desktop", "server", "web", "container", "cloud"],
    DEPLOYMENT_NODE_REGISTRY: { desktop: { strategies: ["replace"] } },
    document: {
      getElementById(id) {
        if (!Object.prototype.hasOwnProperty.call(vals, id)) return null;
        return { value: vals[id], checked: false, disabled: false };
      },
      querySelectorAll() { return []; },
    },
    currentArchFocusLayer: () => null,
    findArchNode: (id) => (id === node.id ? node : null),
    isArchUiLayerNode: () => false,
    normalizeArchKind: (k) => k,
    computeDisplayLamp: () => "gray",
    ensureArchCommonAttrs: noop,
    parseArchLineList: (t) => String(t).split("\n").map((s) => s.trim()).filter(Boolean),
    normalizeArchDependency: (d) => d,
    applyArchPortLine: noop,
    touchArchNodeUpdatedAt: noop,
    ensureUiLayerFields: noop,
    syncLayerIdentityFromMembers: noop,
    appendArchEvent: noop,
    ensureNodeSpec: (n) => { if (!n.spec) n.spec = {}; },
    readArchExtraKindPanel: noop,
    persistArchDraft: noop,
    renderArchDag: noop,
    selectArchNode: noop,
  };
  vm.createContext(ctx);
  vm.runInContext(SRC + "\nglobalThis.__apply = applyArchInspectorInputs;", ctx);
  return ctx;
}

function applyWidth(input) {
  const node = { id: "n1", kind: "Service", name: "Svc", width: 120, height: 40 };
  makeEnv(node, { archNodeWidth: input, archNodeHeight: input }).__apply();
  return [node.width, node.height];
}

function applyTokens(input) {
  const node = { id: "w1", kind: "WorkItem", name: "WI", inputTokens: 100, outputTokens: 200 };
  makeEnv(node, { archWiInTok: input, archWiOutTok: input }).__apply();
  return [node.inputTokens, node.outputTokens];
}

function applyTimeout(input) {
  const node = { id: "d1", kind: "Deployment", name: "Dep", deploymentType: "desktop", timeoutSeconds: 300 };
  makeEnv(node, { archDepTimeout: input }).__apply();
  return node.timeoutSeconds;
}

test("S-UIPARAM-FIX-B3-NUM-1 寬高輸入負數時變成自動", () => {
  assert.deepEqual(applyWidth("-5"), ["", ""]);
});

test("S-UIPARAM-FIX-B3-NUM-2 寬高輸入小數時變成自動", () => {
  assert.deepEqual(applyWidth("1.5"), ["", ""]);
});

test("S-UIPARAM-FIX-B3-NUM-3 寬高輸入 0 或空白時變成自動，正整數照存", () => {
  assert.deepEqual(applyWidth("0"), ["", ""]);
  assert.deepEqual(applyWidth(""), ["", ""]);
  assert.deepEqual(applyWidth("1"), [1, 1]);
  assert.deepEqual(applyWidth("200"), [200, 200]);
});

test("S-UIPARAM-FIX-B3-NUM-4 WorkItem tokens 輸入負數時拒絕，維持原值", () => {
  assert.deepEqual(applyTokens("-1"), [100, 200]);
});

test("S-UIPARAM-FIX-B3-NUM-5 WorkItem tokens 輸入小數時拒絕，維持原值", () => {
  assert.deepEqual(applyTokens("1.5"), [100, 200]);
});

test("S-UIPARAM-FIX-B3-NUM-6 WorkItem tokens 清成空白時不改，0 與正整數照存", () => {
  assert.deepEqual(applyTokens(""), [100, 200]);
  assert.deepEqual(applyTokens("0"), [0, 0]);
  assert.deepEqual(applyTokens("250"), [250, 250]);
});

test("S-UIPARAM-FIX-B3-NUM-7 逾時秒數輸入 0 時拒絕，維持原值", () => {
  assert.equal(applyTimeout("0"), 300);
});

test("S-UIPARAM-FIX-B3-NUM-8 逾時秒數輸入負數或小數時拒絕，維持原值", () => {
  assert.equal(applyTimeout("-5"), 300);
  assert.equal(applyTimeout("2.5"), 300);
});

test("S-UIPARAM-FIX-B3-NUM-9 逾時秒數清成空白時回到 600，1 與正整數照存", () => {
  assert.equal(applyTimeout(""), 600);
  assert.equal(applyTimeout("1"), 1);
  assert.equal(applyTimeout("900"), 900);
});

// S-UIPARAM-FIX-B3-NUM2-1..5 — 整數等值寫法與安全整數上界（PD-UIPARAM-FIX-B3-NUM2-01）。
// 規格：docs/bdd/S-UIPARAM-FIX-B3-NUM2.feature

function widthAfter(input, current = 120) {
  const node = { id: "n1", kind: "Service", name: "Svc", width: current, height: 40 };
  makeEnv(node, { archNodeWidth: input }).__apply();
  return node.width;
}

function tokensAfter(input) {
  const node = { id: "w1", kind: "WorkItem", name: "WI", inputTokens: 7, outputTokens: 7 };
  makeEnv(node, { archWiInTok: input, archWiOutTok: input }).__apply();
  return [node.inputTokens, node.outputTokens];
}

test("S-UIPARAM-FIX-B3-NUM2-1 width accepts integer-equivalent", () => {
  assert.equal(widthAfter("1.0"), 1);
  assert.equal(widthAfter("1e3"), 1000);
  assert.equal(widthAfter("2e1"), 20);
  assert.equal(widthAfter("120"), 120);
  assert.equal(widthAfter("1.5"), "");
  assert.equal(widthAfter("0.0"), "");
  assert.deepEqual(applyWidth("1e3"), [1000, 1000]);
});

test("S-UIPARAM-FIX-B3-NUM2-2 tokens accepts integer-equivalent", () => {
  assert.deepEqual(tokensAfter("1e3"), [1000, 1000]);
  assert.deepEqual(tokensAfter("5.0"), [5, 5]);
  assert.deepEqual(tokensAfter("0"), [0, 0]);
  assert.deepEqual(tokensAfter("1.5"), [7, 7]);
});

test("S-UIPARAM-FIX-B3-NUM2-3 reject beyond MAX_SAFE_INTEGER", () => {
  assert.equal(widthAfter("9007199254740991"), Number.MAX_SAFE_INTEGER);
  assert.equal(widthAfter("9007199254740992"), 120);
  assert.equal(widthAfter("99999999999999999999"), 120);
  assert.deepEqual(tokensAfter("9007199254740992"), [7, 7]);
  assert.equal(applyTimeout("9007199254740992"), 300);
});

test("S-UIPARAM-FIX-B3-NUM2-4 timeout integer-equivalent", () => {
  assert.equal(applyTimeout("1e2"), 100);
});

test("S-UIPARAM-FIX-B3-NUM2-5 plain-integer regression", () => {
  assert.equal(widthAfter("64"), 64);
  // 空白維持 B3-NUM 的行為：原本是自動尺寸的節點，套用後不變。
  assert.equal(widthAfter("", ""), "");
  assert.equal(widthAfter("-5"), "");
  assert.equal(widthAfter("abc"), "");
});
