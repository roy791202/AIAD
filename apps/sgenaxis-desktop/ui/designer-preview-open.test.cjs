"use strict";
// PD-OPEN-PATH-01 — when the preview is built but cannot be opened, the user sees why.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8");
const start = APP.indexOf("  async function cmdUidesignBuild(");
const end = APP.indexOf("  async function cmdUidesignAsk(", start);
assert.ok(start >= 0 && end > start, "app.js: cmdUidesignBuild not found");

async function build(dto) {
  const seen = { status: [], badge: [], toast: [], args: null };
  const context = vm.createContext({
    applyPropsFromInputs() {},
    designDoc: {},
    cachedProjectRoot: "C:/work/R&D",
    invoke: async (name, args) => {
      assert.equal(name, "uidesign_build_preview");
      seen.args = args.args;
      if (dto instanceof Error) throw dto.message;
      return dto;
    },
    setUidesignStatus: (text, isError) => seen.status.push({ text, isError }),
    setUidesignStatusBadge: (text, kind) => seen.badge.push({ text, kind }),
    toast: (text) => seen.toast.push(text),
  });
  vm.runInContext(APP.slice(start, end) + "\nthis.run = cmdUidesignBuild;", context);
  await context.run();
  return seen;
}

test("a preview that opened is reported as built", async () => {
  const seen = await build({ opened: true, path: "C:/work/R&D/p.html", product_pass: false, message: "built" });
  assert.equal(seen.args.project_root, "C:/work/R&D");
  assert.equal(seen.args.open_after, true);
  assert.equal(seen.status.at(-1).isError, false);
  assert.deepEqual(seen.toast, ["已 Build 溝通預覽"]);
});

test("a preview that could not be opened shows the reason as an error", async () => {
  const reason = "預覽已建立，但無法開啟檔案：沒有對應的應用程式";
  const seen = await build({ opened: false, path: "C:/work/R&D/p.html", product_pass: false, message: reason });
  const last = seen.status.at(-1);
  assert.equal(last.isError, true);
  assert.ok(last.text.includes(reason), last.text);
  assert.ok(last.text.includes("C:/work/R&D/p.html"), last.text);
  assert.equal(seen.badge.at(-1).kind, "warn");
  assert.deepEqual(seen.toast, ["預覽已建立，但無法開啟"]);
});

test("a preview that could not be written shows the reason as an error", async () => {
  const reason = "無法寫入檔案：輸出位置不在目前專案內。";
  const seen = await build(new Error(reason));
  const last = seen.status.at(-1);
  assert.equal(last.isError, true);
  assert.ok(last.text.includes(reason), last.text);
  assert.deepEqual(seen.toast, ["Build 失敗"]);
});
