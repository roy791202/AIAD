// S-UIPARAM-CONFIRM-B5-01..07 — UI Designer 各元件種類專屬屬性 node.properties（R-UI-24）的
// 型別/範圍驗證（PD-UIPARAM-CONFIRM-B5-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B5-designer-kind-props.json
//       UIP-B5-01（approve：其餘屬性維持自由字串、存成字串、預設空字串）、
//       UIP-B5-02~07（modify：數值欄套用時型別化＋範圍驗證，非法 reject＝保留原值），
//       ui-parameters.md R-UI-24（代表列：Slider.min="abc"、max<min）。
// 範圍：只驗 Designer Inspector 套用路徑（applyValidatedKindProps）。
// 做法：從 app.js 切出 UI_KIND_PROP_RULES、parseUiPropField、uiPropNumber、applyValidatedKindProps、
//       canonicalUiType，在 vm 裡直接呼叫。實作若要新增 helper，必須放在這些切片範圍內。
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

function slice(startMarker, endMarker) {
  const start = APP.indexOf(startMarker);
  assert.ok(start >= 0, "app.js 找不到 " + startMarker);
  const end = APP.indexOf(endMarker, start + startMarker.length);
  assert.ok(end > start, "app.js 找不到 " + endMarker);
  return APP.slice(start, end);
}

const SRC = [
  fnSlice("canonicalUiType"),
  slice("  const UI_KIND_PROP_RULES", "  function applyPropsFromInputs("),
].join("\n");

const ctx = {
  UI_TYPE_ALIASES: { LineEdit: "TextInput", CheckBox: "Checkbox", Select: "Dropdown" },
};
vm.createContext(ctx);
vm.runInContext(SRC + "\nglobalThis.__apply = applyValidatedKindProps;", ctx);

// 套用一次 Inspector 輸入，回傳驗證後的 node.properties。
function apply(type, props, inputs) {
  const node = { type: type, properties: Object.assign({}, props) };
  ctx.__apply(node, inputs);
  return node.properties;
}

// ── UIP-B5-01：其餘種類屬性維持自由字串（存成字串、預設空字串） ──────────────────
test("S-UIPARAM-CONFIRM-B5-01-1 其餘種類屬性原樣存字串、預設空字串", () => {
  // Label 的 text/fontSize 等不在數值子集內：任何字串照收。
  assert.deepEqual(
    apply("Label", { text: "", fontSize: "" }, { text: "Hello", fontSize: "14px" }),
    { text: "Hello", fontSize: "14px" }
  );
  // 空字串預設維持空字串。
  assert.equal(apply("Label", { text: "" }, { text: "" }).text, "");
  // 連 NumberInput 的非數值欄（unit）也維持自由字串。
  assert.equal(apply("NumberInput", { unit: "" }, { unit: "px" }).unit, "px");
});

// ── UIP-B5-02：NumberInput value/min/max/step/precision ──────────────────────────
test("S-UIPARAM-CONFIRM-B5-02-1 NumberInput 正常數值照存（含整數等值寫法）", () => {
  const p = apply(
    "NumberInput",
    { value: "", min: "", max: "", step: "", precision: "" },
    { value: "5", min: "0", max: "10", step: "0.5", precision: "2" }
  );
  assert.deepEqual(p, { value: 5, min: 0, max: 10, step: 0.5, precision: 2 });
  // value 允許小數；整數等值寫法 1e1 → 10。
  assert.equal(apply("NumberInput", { value: "", min: "", max: "" }, { value: "2.5", min: "0", max: "1e1" }).value, 2.5);
});

test("S-UIPARAM-CONFIRM-B5-02-2 NumberInput 邊界：value 落在 min/min+1/max-1/max/0/空", () => {
  const base = { value: "9", min: "0", max: "10" };
  assert.equal(apply("NumberInput", {}, { value: "0", min: "0", max: "10" }).value, 0); // min
  assert.equal(apply("NumberInput", {}, { value: "1", min: "0", max: "10" }).value, 1); // min+1
  assert.equal(apply("NumberInput", {}, { value: "9", min: "0", max: "10" }).value, 9); // max-1
  assert.equal(apply("NumberInput", {}, { value: "10", min: "0", max: "10" }).value, 10); // max
  // 空＝清空成 ""
  assert.equal(apply("NumberInput", base, { value: "", min: "0", max: "10" }).value, "");
});

test("S-UIPARAM-CONFIRM-B5-02-3 NumberInput 非法 reject（abc／負 precision／小數 precision／step≤0／value 出界）", () => {
  // value="abc" → 保留原值
  assert.equal(apply("NumberInput", { value: 3, min: 0, max: 10 }, { value: "abc", min: "0", max: "10" }).value, 3);
  // precision 必須非負整數
  assert.equal(apply("NumberInput", { precision: 2 }, { precision: "-1" }).precision, 2);
  assert.equal(apply("NumberInput", { precision: 2 }, { precision: "1.5" }).precision, 2);
  assert.equal(apply("NumberInput", { precision: 2 }, { precision: "abc" }).precision, 2);
  // step 必須 > 0
  assert.equal(apply("NumberInput", { step: 1 }, { step: "0" }).step, 1);
  assert.equal(apply("NumberInput", { step: 1 }, { step: "-2" }).step, 1);
  // value 超出 [min,max] → reject value，min/max 照存
  const p = apply("NumberInput", { value: 5, min: "", max: "" }, { value: "100", min: "0", max: "10" });
  assert.deepEqual([p.value, p.min, p.max], [5, 0, 10]);
});

// ── UIP-B5-03：Slider value/min/max/step（R-UI-24 代表列） ─────────────────────────
test("S-UIPARAM-CONFIRM-B5-03-1 Slider min=\"abc\" 與 max<min 皆 reject（R-UI-24）", () => {
  // min="abc" → 保留原值，其他有效欄照存
  const p1 = apply("Slider", { value: "", min: 0, max: "", step: "" }, { value: "3", min: "abc", max: "10", step: "1" });
  assert.deepEqual([p1.min, p1.max, p1.value, p1.step], [0, 10, 3, 1]);
  // max < min → min 與 max 一起 reject（保留原值）
  const p2 = apply("Slider", { min: 0, max: 10 }, { min: "5", max: "3" });
  assert.deepEqual([p2.min, p2.max], [0, 10]);
});

test("S-UIPARAM-CONFIRM-B5-03-2 Slider value 夾在 [min,max]：出界 reject、邊界照存", () => {
  assert.equal(apply("Slider", { value: 5, min: "", max: "" }, { value: "-1", min: "0", max: "10" }).value, 5);
  assert.equal(apply("Slider", { value: 5, min: "", max: "" }, { value: "11", min: "0", max: "10" }).value, 5);
  assert.equal(apply("Slider", {}, { value: "0", min: "0", max: "10" }).value, 0);
  assert.equal(apply("Slider", {}, { value: "10", min: "0", max: "10" }).value, 10);
});

// ── UIP-B5-04：ProgressBar value/min/max ─────────────────────────────────────────
test("S-UIPARAM-CONFIRM-B5-04-1 ProgressBar value 夾範圍、min≤max，非法 reject", () => {
  assert.deepEqual(
    apply("ProgressBar", { value: "", min: "", max: "" }, { value: "30", min: "0", max: "100" }),
    { value: 30, min: 0, max: 100 }
  );
  assert.equal(apply("ProgressBar", { value: 10, min: "", max: "" }, { value: "200", min: "0", max: "100" }).value, 10);
  const p = apply("ProgressBar", { min: 0, max: 100 }, { min: "50", max: "40" });
  assert.deepEqual([p.min, p.max], [0, 100]);
});

// ── UIP-B5-05：Pagination pageSize/currentPage/totalCount（整數） ─────────────────
test("S-UIPARAM-CONFIRM-B5-05-1 Pagination 整數欄、currentPage 範圍、非法 reject", () => {
  assert.deepEqual(
    apply("Pagination", { pageSize: "", currentPage: "", totalCount: "" }, { pageSize: "10", currentPage: "3", totalCount: "95" }),
    { pageSize: 10, currentPage: 3, totalCount: 95 }
  );
  // pageSize 必須 ≥1 整數
  assert.equal(apply("Pagination", { pageSize: 10 }, { pageSize: "0" }).pageSize, 10);
  assert.equal(apply("Pagination", { pageSize: 10 }, { pageSize: "1.5" }).pageSize, 10);
  // totalCount 必須 ≥0 整數
  assert.equal(apply("Pagination", { totalCount: 5 }, { totalCount: "-1" }).totalCount, 5);
  // currentPage 超過 ceil(totalCount/pageSize)=ceil(95/10)=10 → reject
  assert.equal(
    apply("Pagination", { pageSize: "", currentPage: 2, totalCount: "" }, { pageSize: "10", currentPage: "11", totalCount: "95" }).currentPage,
    2
  );
  // currentPage=10（上界）照存
  assert.equal(
    apply("Pagination", { pageSize: "", currentPage: "", totalCount: "" }, { pageSize: "10", currentPage: "10", totalCount: "95" }).currentPage,
    10
  );
});

// ── UIP-B5-06：TextInput maxLength（整數，0=不限） ────────────────────────────────
test("S-UIPARAM-CONFIRM-B5-06-1 TextInput maxLength 非負整數、0 合法、非法 reject", () => {
  assert.equal(apply("TextInput", { maxLength: "" }, { maxLength: "200" }).maxLength, 200);
  assert.equal(apply("TextInput", { maxLength: "" }, { maxLength: "0" }).maxLength, 0);
  assert.equal(apply("TextInput", { maxLength: 5 }, { maxLength: "-1" }).maxLength, 5);
  assert.equal(apply("TextInput", { maxLength: 5 }, { maxLength: "1.5" }).maxLength, 5);
  assert.equal(apply("TextInput", { maxLength: 5 }, { maxLength: "abc" }).maxLength, 5);
  // 上界 Number.MAX_SAFE_INTEGER
  assert.equal(apply("TextInput", { maxLength: 5 }, { maxLength: "9007199254740992" }).maxLength, 5);
  assert.equal(apply("TextInput", { maxLength: "" }, { maxLength: "9007199254740991" }).maxLength, Number.MAX_SAFE_INTEGER);
  // 非數值欄 value 維持自由字串
  assert.equal(apply("TextInput", { value: "" }, { value: "hi" }).value, "hi");
});

// ── UIP-B5-07：TextArea rows/maxRows/maxLength ───────────────────────────────────
test("S-UIPARAM-CONFIRM-B5-07-1 TextArea rows≥1、maxRows≥rows、maxLength≥0，非法 reject", () => {
  assert.deepEqual(
    apply("TextArea", { rows: "", maxRows: "", maxLength: "" }, { rows: "3", maxRows: "6", maxLength: "0" }),
    { rows: 3, maxRows: 6, maxLength: 0 }
  );
  // rows 必須 ≥1
  assert.equal(apply("TextArea", { rows: 2 }, { rows: "0" }).rows, 2);
  // maxRows < rows → rows 與 maxRows 一起 reject
  const p = apply("TextArea", { rows: 2, maxRows: 8 }, { rows: "5", maxRows: "3" });
  assert.deepEqual([p.rows, p.maxRows], [2, 8]);
});
