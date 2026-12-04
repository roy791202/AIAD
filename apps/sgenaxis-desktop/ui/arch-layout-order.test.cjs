// S-UIPARAM-FIX-B3-07-1..9 — Module 內 layoutOrder 1..n 連號且不重複（PD-UIPARAM-FIX-B3-07-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B3-arch-inspector.json UIP-B3-07（modify：Module 內 1..n 連號且不重複；
//       重新放入同一 Module 不產生重號；空白不改），ui-parameters.md R-UI-34。
// PM 決定（target 沒寫到的部分）：Inspector 改 order＝把節點移到第 k 位（k 夾在 1..n），其他成員依原順序補位；
//       非整數輸入（空白、小數）不改；小於 1 視為 1、大於 n 視為 n。同步路徑（讀檔後、重畫時）把每個 Module 依
//       (layoutOrder, id) 排序後重新編成 1..n，layoutOrder 是 null 的排在最後。
// 做法：從 app.js 切出真正的函式，在 vm 裡用替身執行。切片：sortedModuleMemberIds、syncArchAssignmentsFromModules、
//       clearNodeAssignment、assignNodeToModule、packNodeIntoModule、findArchModuleContaining、applyArchInspectorInputs。
//       實作若要新增 helper，必須放在這些切片範圍內。
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8");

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
  "sortedModuleMemberIds",
  "syncArchAssignmentsFromModules",
  "clearNodeAssignment",
  "assignNodeToModule",
  "packNodeIntoModule",
  "findArchModuleContaining",
  "applyArchInspectorInputs",
].map(fnSlice).join("\n");

function makeEnv(memberOrders, values) {
  const noop = () => {};
  const mod = { slotId: "s1", moduleId: "m1", memberIds: Object.keys(memberOrders) };
  const layer = { id: "L1", kind: "Layer", modules: [mod] };
  const nodes = Object.keys(memberOrders).map((id) => ({ id, kind: "Service", name: id, layoutOrder: memberOrders[id] }));
  const doc = { nodes: [layer].concat(nodes) };
  const vals = Object.assign({}, values);
  const ctx = {
    archDoc: doc,
    archEditMode: true,
    archSelectedId: null,
    archSelectedModuleSlotId: null,
    document: {
      getElementById(id) {
        if (!Object.prototype.hasOwnProperty.call(vals, id)) return null;
        return { value: vals[id], checked: false, disabled: false };
      },
      querySelectorAll() { return []; },
    },
    ensureLayerModules: (L) => L.modules,
    canPackNodeIntoLayer: () => true,
    syncLayerIdentityFromMembers: noop,
    toast: noop,
    formatModuleSlotLabel: () => "M",
    formatArchLayerPacks: () => "L",
    currentArchFocusLayer: () => null,
    findArchNode: (id) => doc.nodes.find((n) => n.id === id) || null,
    isArchUiLayerNode: () => false,
    isArchWorkItemNode: () => false,
    isArchDeploymentNode: () => false,
    ensureNodeSpec: (n) => { if (!n.spec) n.spec = {}; },
    readArchCommonInspector: noop,
    readArchExtraKindPanel: noop,
    persistArchDraft: noop,
    renderArchDag: noop,
    selectArchNode: noop,
    touchArchNodeUpdatedAt: noop,
  };
  vm.createContext(ctx);
  vm.runInContext(
    SRC +
      "\nglobalThis.__sync = syncArchAssignmentsFromModules; globalThis.__pack = packNodeIntoModule;" +
      " globalThis.__apply = applyArchInspectorInputs;",
    ctx
  );
  const byId = (id) => doc.nodes.find((n) => n.id === id);
  const orders = () => Object.fromEntries(nodes.map((n) => [n.id, n.layoutOrder]));
  return { ctx, doc, mod, layer, byId, orders };
}

function inspect(env, id, value) {
  env.ctx.archSelectedId = id;
  env.ctx.__sync(env.doc);
  env.ctx.document.getElementById = (k) => (k === "archNodeOrder" ? { value: value, disabled: false } : null);
  env.ctx.__apply();
  return env.orders();
}

test("S-UIPARAM-FIX-B3-07-1 依序放入 a、b、c，order 是 1、2、3", () => {
  const env = makeEnv({});
  ["a", "b", "c"].forEach((id) => env.doc.nodes.push({ id, kind: "Service", name: id }));
  ["a", "b", "c"].forEach((id) => env.ctx.__pack(env.byId(id), env.layer, env.mod));
  assert.deepEqual(["a", "b", "c"].map((id) => env.byId(id).layoutOrder), [1, 2, 3]);
});

test("S-UIPARAM-FIX-B3-07-2 把已在 Module 的 a 再放一次，order 不重號，a 維持 1", () => {
  const env = makeEnv({ a: 1, b: 2, c: 3 });
  env.ctx.__pack(env.byId("a"), env.layer, env.mod);
  assert.deepEqual(env.orders(), { a: 1, b: 2, c: 3 });
});

test("S-UIPARAM-FIX-B3-07-3 同步時，order 是 null 的成員從 1 開始編號", () => {
  const env = makeEnv({ a: null, b: null, c: null });
  env.ctx.__sync(env.doc);
  assert.deepEqual(env.orders(), { a: 1, b: 2, c: 3 });
});

test("S-UIPARAM-FIX-B3-07-4 同步時，重號或跳號依原順序重新編成 1..n", () => {
  const env = makeEnv({ a: 3, b: 3, c: 7 });
  env.ctx.__sync(env.doc);
  assert.deepEqual(env.orders(), { a: 1, b: 2, c: 3 });
});

test("S-UIPARAM-FIX-B3-07-5 同步時，有值的排前面，null 的排最後", () => {
  const env = makeEnv({ a: null, b: 2, c: 1 });
  env.ctx.__sync(env.doc);
  assert.deepEqual(env.orders(), { c: 1, b: 2, a: 3 });
});

test("S-UIPARAM-FIX-B3-07-6 Inspector 把 c 改成 1，c 移到第一位，其他依原順序補位", () => {
  const env = makeEnv({ a: 1, b: 2, c: 3 });
  assert.deepEqual(inspect(env, "c", "1"), { a: 2, b: 3, c: 1 });
});

test("S-UIPARAM-FIX-B3-07-7 Inspector 清成空白時 order 不變", () => {
  const env = makeEnv({ a: 1, b: 2, c: 3 });
  assert.deepEqual(inspect(env, "b", ""), { a: 1, b: 2, c: 3 });
});

test("S-UIPARAM-FIX-B3-07-8 Inspector 輸入大於 n 視為 n、小於 1 視為 1", () => {
  const env = makeEnv({ a: 1, b: 2, c: 3 });
  assert.deepEqual(inspect(env, "a", "9"), { a: 3, b: 1, c: 2 });
  const env2 = makeEnv({ a: 1, b: 2, c: 3 });
  assert.deepEqual(inspect(env2, "c", "-4"), { a: 2, b: 3, c: 1 });
});

test("S-UIPARAM-FIX-B3-07-9 Inspector 輸入小數時 order 不變", () => {
  const env = makeEnv({ a: 1, b: 2, c: 3 });
  assert.deepEqual(inspect(env, "a", "1.5"), { a: 1, b: 2, c: 3 });
});
