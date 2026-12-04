// S-UIPARAM-FIX-B2-02-1..3 — running 狀態色 #56a8ff（PD-UIPARAM-FIX-B2-02-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B2-design-tokens.json UIP-B2-02（modify：#56a8ff，
//       新增 --status-running 並用在執行中狀態燈），ui-parameters.md R-UI-12；ui-spec tokens.running。
// 範圍（PM 決定）：「執行中狀態燈」＝Run 面板的分類徽章 .run-class-badge[data-class="running"]
//       （app.js setRunClassification 設定 data-class）。看板 zone-chip 的藍色是看板分區色，不屬於 running。
// 做法：讀 styles.css 原文，找 :root 的變數宣告與 running 徽章的規則，斷言用的是 var(--status-running)。
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const CSS = fs.readFileSync(path.join(__dirname, "styles.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");

function rootBlock() {
  const m = /:root\s*\{([\s\S]*?)\n\}/.exec(CSS);
  assert.ok(m, "styles.css 找不到 :root");
  return m[1];
}

function ruleBody(selector) {
  const esc = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const re = new RegExp("(^|\\n|,)\\s*" + esc + "\\s*(,[^{]*)?\\{([^}]*)\\}", "g");
  const bodies = [];
  let m;
  while ((m = re.exec(CSS))) bodies.push(m[3]);
  return bodies.join("\n");
}

function decl(body, prop) {
  const m = new RegExp("(^|[;\\s])" + prop + "\\s*:\\s*([^;]+);").exec(body);
  return m ? m[2].trim() : null;
}

test("S-UIPARAM-FIX-B2-02-1 :root 定義 --status-running 為 #56a8ff", () => {
  const v = decl(rootBlock(), "--status-running");
  assert.ok(v, ":root 沒有 --status-running");
  assert.equal(v.toLowerCase(), "#56a8ff");
});

test("S-UIPARAM-FIX-B2-02-2 Run 面板的 running 徽章文字與邊框用 var(--status-running)", () => {
  const body = ruleBody('.run-class-badge[data-class="running"]');
  assert.ok(body, "找不到 running 徽章的規則");
  assert.equal(decl(body, "color"), "var(--status-running)");
  assert.equal(decl(body, "border-color"), "var(--status-running)");
});

test("S-UIPARAM-FIX-B2-02-3 其他狀態徽章的顏色不變", () => {
  const ok = ruleBody('.run-class-badge[data-class="ok"]');
  assert.equal(decl(ok, "color"), "var(--green)");
  assert.equal(decl(ok, "border-color"), "var(--green)");
});
