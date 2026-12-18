// S-UIPARAM-FIX-B3-ESML-1..5 — esml 匯入路徑套用與 Inspector 相同的數值驗證（PD-UIPARAM-FIX-B3-ESML-01）。
// 規格：docs/bdd/S-UIPARAM-FIX-B3-ESML.feature、docs/bdd/UIPARAM-FOLLOWUP-TDD-TASKS.md。
// 做法：從 app.js 切出真正的 archDocFromXml 與共用驗證器 normalizeArchInt，
//       在 vm 裡用最小 DOMParser 替身（支援 querySelectorAll("nodes > node")、getAttribute）執行。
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
  fnSlice("archXmlAttr"),
  fnSlice("normalizeArchInt"),
  fnSlice("esmlSizeOrAuto"),
  fnSlice("esmlTimeoutSeconds"),
  fnSlice("archDocFromXml"),
].join("\n");

function attrElement(attrs) {
  return {
    getAttribute: (k) => (Object.prototype.hasOwnProperty.call(attrs, k) ? attrs[k] : null),
    querySelector: () => null,
    querySelectorAll: () => [],
    textContent: "",
  };
}

// 解析 `<node a="1" b="2"/>` 形式的單行節點；其餘結構一律視為空。
function parseNodes(xml) {
  const nodes = [];
  const re = /<node\s+([^>]*?)\/>/g;
  let m;
  while ((m = re.exec(xml))) {
    const attrs = {};
    const are = /([A-Za-z]+)="([^"]*)"/g;
    let a;
    while ((a = are.exec(m[1]))) attrs[a[1]] = a[2];
    nodes.push(attrElement(attrs));
  }
  return nodes;
}

class FakeDOMParser {
  parseFromString(xml) {
    const nodes = parseNodes(xml);
    const root = Object.assign(attrElement({}), {
      localName: "sgenaxisArch",
      querySelectorAll: (sel) => (sel === "nodes > node" ? nodes : []),
    });
    return {
      documentElement: root,
      querySelector: (sel) => (sel === "parsererror" ? null : root),
    };
  }
}

function makeImporter() {
  const noop = () => {};
  const ctx = {
    DOMParser: FakeDOMParser,
    ARCH_EXTRA_KIND_FIELDS: {},
    blankArchDoc: () => ({ nodes: [], edges: [] }),
    normalizeArchKind: (k) => k,
    defaultPortsForArchKind: () => ({ inputs: [{}], outputs: [{}], role: "r" }),
    ensureUiLayerFields: noop,
    ensureDeploymentFields: noop,
    ensureWorkItemFields: noop,
    ensureArchExtraKindFields: noop,
    ensureLayerModules: noop,
    ensureArchCommonAttrs: noop,
    isArchUiLayerNode: () => false,
    syncArchAssignmentsFromModules: noop,
    ensureArchDocUuids: noop,
  };
  vm.createContext(ctx);
  vm.runInContext(SRC + "\nthis.archDocFromXml = archDocFromXml;", ctx);
  return ctx.archDocFromXml;
}

function importNode(attrs) {
  const body = Object.entries(attrs)
    .map(([k, v]) => k + '="' + v + '"')
    .join(" ");
  const xml = '<sgenaxisArch><nodes><node id="n1" kind="Module" ' + body + "/></nodes></sgenaxisArch>";
  const doc = makeImporter()(xml);
  assert.ok(doc && doc.nodes.length === 1, "esml 應匯入一個節點");
  return doc.nodes[0];
}

test("S-UIPARAM-FIX-B3-ESML-1 legal integers unchanged", () => {
  const n = importNode({ width: "120", height: "32", inputTokens: "500", timeoutSeconds: "600" });
  assert.equal(n.width, 120);
  assert.equal(n.height, 32);
  assert.equal(n.inputTokens, 500);
  assert.equal(n.timeoutSeconds, 600);
});

test("S-UIPARAM-FIX-B3-ESML-2 width/height positive-int rule", () => {
  const cases = [
    ["1", 1], ["2", 2], ["0", ""], ["-5", ""], ["1.5", ""],
    ["1e3", 1000], ["", ""], ["abc", ""],
  ];
  for (const [raw, expected] of cases) {
    const n = importNode({ width: raw, height: raw });
    assert.equal(n.width, expected, "width raw=" + JSON.stringify(raw));
    assert.equal(n.height, expected, "height raw=" + JSON.stringify(raw));
  }
});

test("S-UIPARAM-FIX-B3-ESML-3 tokens non-negative-int rule", () => {
  const cases = [
    ["0", 0], ["500", 500], ["-1", null], ["1.5", null], ["1e3", 1000], ["", null],
  ];
  for (const [raw, expected] of cases) {
    const n = importNode({ inputTokens: raw, outputTokens: raw });
    assert.equal(n.inputTokens, expected, "inputTokens raw=" + JSON.stringify(raw));
    assert.equal(n.outputTokens, expected, "outputTokens raw=" + JSON.stringify(raw));
  }
});

test("S-UIPARAM-FIX-B3-ESML-4 timeout positive-int-with-default", () => {
  const cases = [
    ["1", 1], ["600", 600], ["", 600], ["0", 600], ["-30", 600], ["1.5", 600], ["1e3", 1000],
  ];
  for (const [raw, expected] of cases) {
    const n = importNode({ timeoutSeconds: raw });
    assert.equal(n.timeoutSeconds, expected, "timeout raw=" + JSON.stringify(raw));
  }
});

test("S-UIPARAM-FIX-B3-ESML-5 mixed esml lands clean", () => {
  const n = importNode({ width: "-5", height: "40", inputTokens: "1.5", timeoutSeconds: "0" });
  assert.equal(n.width, "");
  assert.equal(n.height, 40);
  assert.equal(n.inputTokens, null);
  assert.equal(n.timeoutSeconds, 600);
  for (const key of ["width", "height", "inputTokens", "outputTokens", "timeoutSeconds"]) {
    const v = n[key];
    if (typeof v !== "number") continue;
    assert.ok(Number.isInteger(v) && v >= 0, key + " 不得為小數、負數或 NaN");
  }
});
