// S-UIPARAM-FIX-B4-03-1..7、S-UIPARAM-FIX-B4-10-1..3 — Form 尺寸限制與尺規參考線範圍（PD-UIPARAM-FIX-B4-03-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B4-designer-props.json UIP-B4-03、UIP-B4-10（modify），
//       ui-parameters.md R-UI-19、R-UI-20、R-UI-43。
// 做法：從 app.js 切出真正的函式原始碼，在 vm 裡用替身的 DOM、invoke 執行，斷言 designDoc 的值。
// 切片：formRootNode～snapDesignValue 之前；snapDesignValue～clearDesignGuides 之前；
//       designFormSizeToken～setDesignGridPx 之前；clampDesignNodeInForm；snapGuidePos；
//       applyPropsFromInputs；cmdUidesignLoad；applyDesignRecoveryState。
// 實作若要新增 helper，必須放在上面任一切片範圍內。切片外的函式由本檔替身提供。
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

const SRC = [
  slice("  function formRootNode(", "  function snapDesignValue("),
  slice("  function snapDesignValue(", "  function clearDesignGuides("),
  slice("  function designFormSizeToken(", "  function setDesignGridPx("),
  slice("  function clampDesignNodeInForm(", "  function updateDesignNodeDom("),
  slice("  function snapGuidePos(", "  function renderUserGuides("),
  slice("  function applyPropsFromInputs(", "  function addPaletteNode("),
  slice("  async function cmdUidesignLoad(", "  async function cmdUidesignBuild("),
  fs.readFileSync(path.join(__dirname, "design-files-ui.js"), "utf8"),
  slice("  let designLeftOut = ", "  let sceneDirty = false;"),
  slice("  function adoptDesign(", "  async function askAboutLosses("),
  slice("  function applyDesignRecoveryState(", "  function updateDesignRecoveryButtons("),
].join("\n");

function form(w, h) {
  return { id: "node-form-root", type: "Form", parentId: null, props: { name: "Form", x: 0, y: 0, w: w, h: h, layout: "none" } };
}
function child(props) {
  return { id: "c1", type: "Button", parentId: "node-form-root", props: Object.assign({ w: 120, h: 32 }, props) };
}

function makeEnv(doc, opts) {
  const o = opts || {};
  const inputs = Object.assign({}, o.inputs);
  const ctx = {
    designDoc: doc,
    designDirty: false,
    DESIGN_SNAP_PX: 8,
    DESIGN_GRID_DEFAULT: 8,
    DESIGN_FORM_SIZE_PRESETS: ["800x600", "1280x720", "1920x1080"],
    UIDESIGN_DESIGN_REL: "design/main.sgendesign",
    cachedProjectRoot: "/work/proj",
    __grid: o.grid === undefined ? 8 : o.grid,
    invoke: o.invoke || null,
    document: {
      getElementById(id) {
        return Object.prototype.hasOwnProperty.call(inputs, id) ? { value: inputs[id] } : null;
      },
      querySelectorAll() { return []; },
      body: { classList: { remove() {}, add() {} } },
    },
  };
  ctx.getDesignGridPx = () => ctx.__grid;
  ctx.setDesignGridPx = () => {};
  ctx.retainUiExclusiveNodes = (d) => d;
  ctx.isUiExclusiveNodeType = () => true;
  ctx.uiKindFieldNames = () => [];
  ctx.ensureUiKindProperties = (n) => { if (!n.properties) n.properties = {}; };
  // 種類數值欄驗證（UIP-B5）不是本檔測的範圍；畫面無 #desKindProps 欄位時本就無作用，替身空實作。
  ctx.applyValidatedKindProps = () => {};
  ctx.touchDesignDirty = () => {};
  ctx.renderDesignCanvas = () => {};
  ctx.fillDesignProps = () => {};
  ctx.markSceneDirty = () => {};
  ctx.designFiles = { loaded() {} };
  ctx.updateDesignRecoveryButtons = () => {};
  ctx.setUidesignPathDisplay = () => {};
  ctx.setUidesignMode = () => {};
  ctx.setUidesignStatus = () => {};
  ctx.setUidesignStatusBadge = () => {};
  ctx.toast = () => {};
  vm.createContext(ctx);
  vm.runInContext(
    SRC +
      "\nglobalThis.__apply = applyPropsFromInputs; globalThis.__load = cmdUidesignLoad;" +
      " globalThis.__recover = applyDesignRecoveryState; globalThis.__guide = snapGuidePos;" +
      " globalThis.__doc = function () { return designDoc; };",
    ctx
  );
  return ctx;
}

function inspectForm(w, h, extraNodes) {
  const doc = { meta: {}, nodes: [form(800, 600)].concat(extraNodes || []), selection: "node-form-root" };
  const ctx = makeEnv(doc, { inputs: { desName: "Form", desW: String(w), desH: String(h) } });
  ctx.__apply();
  const nodes = ctx.__doc().nodes;
  const p = nodes[0].props;
  p.__child = nodes[1] ? nodes[1].props : null;
  return p;
}

test("S-UIPARAM-FIX-B4-03-1 Inspector 把 Form 寬設成 63 時，不可低於 64", () => {
  const p = inspectForm(63, 600);
  assert.equal(p.w, 64);
});

test("S-UIPARAM-FIX-B4-03-2 Inspector 把 Form 寬高設成超過上限時，夾到 7680×4320", () => {
  const p = inspectForm(7681, 4321);
  assert.equal(p.w, 7680);
  assert.equal(p.h, 4320);
});

test("S-UIPARAM-FIX-B4-03-3 Inspector 設成剛好 64×64 與 7680×4320 時照存", () => {
  assert.deepEqual([inspectForm(64, 64).w, inspectForm(64, 64).h], [64, 64]);
  assert.deepEqual([inspectForm(7680, 4320).w, inspectForm(7680, 4320).h], [7680, 4320]);
});

test("S-UIPARAM-FIX-B4-03-4 讀 .sgendesign 時，Form 尺寸照讀 .esui 的規則處理，但不夾子元件位置", async () => {
  // 低於 64 重設成 800（和選單、.esui／.ess 讀檔一致），超過上限夾到上限；子元件 x 照存（UIP-B4-04：讀 .sgendesign 不夾 x／y）。
  const loaded = { format: "sgenaxis.design", formatVersion: 1, meta: {}, nodes: [form(2, 10000), child({ x: -50, y: 9999 })], selection: "node-form-root", product_pass: false };
  const ctx = makeEnv({ meta: {}, nodes: [form(800, 600)] }, { invoke: async () => ({ doc: loaded, path: "/work/proj/design/main.sgendesign" }) });
  await ctx.__load();
  const doc = ctx.__doc();
  assert.equal(doc.nodes[0].props.w, 800);
  assert.equal(doc.nodes[0].props.h, 4320);
  assert.equal(doc.nodes[1].props.x, -50);
  assert.equal(doc.nodes[1].props.y, 9999);
});

test("S-UIPARAM-FIX-B4-03-5 復原時，Form 尺寸也套 64～7680×4320", () => {
  const ctx = makeEnv({ meta: {}, nodes: [form(800, 600)] });
  ctx.__recover({ meta: {}, nodes: [form(50, 5000)] }, { design: false });
  const p = ctx.__doc().nodes[0].props;
  assert.equal(p.w, 800);
  assert.equal(p.h, 4320);
});

test("S-UIPARAM-FIX-B4-03-7 讀 .sgendesign 與復原時，範圍內的小數尺寸照存，不四捨五入", async () => {
  // 復原要和復原紀錄裡的快照一模一樣，否則之後的重做會因為比對不到而失敗（WORKSPACE_STALE）。
  const ctx = makeEnv({ meta: {}, nodes: [form(800, 600)] });
  ctx.__recover({ meta: {}, nodes: [form(800.5, 600.4)] }, { design: false });
  assert.equal(ctx.__doc().nodes[0].props.w, 800.5);
  assert.equal(ctx.__doc().nodes[0].props.h, 600.4);
  const loaded = { format: "sgenaxis.design", formatVersion: 1, meta: {}, nodes: [form(1280.5, 720)], selection: "node-form-root", product_pass: false };
  const ctx2 = makeEnv({ meta: {}, nodes: [form(800, 600)] }, { invoke: async () => ({ doc: loaded }) });
  await ctx2.__load();
  assert.equal(ctx2.__doc().nodes[0].props.w, 1280.5);
});

test("S-UIPARAM-FIX-B4-03-6 Inspector 改 Form 尺寸後，子元件仍夾回 Form 內", () => {
  const p = inspectForm(63, 600, [child({ x: 500, y: 10 })]);
  assert.equal(p.w, 64);
  assert.equal(p.__child.x, 0);
});

test("S-UIPARAM-FIX-B4-10-1 新參考線在 Grid 進位後超出 Form 寬時，夾回 Form 寬", () => {
  const ctx = makeEnv({ meta: {}, nodes: [form(1366, 768)] }, { grid: 32 });
  assert.equal(ctx.__guide(1361, "v"), 1366);
});

test("S-UIPARAM-FIX-B4-10-2 水平參考線在 Grid 進位後超出 Form 高時，夾回 Form 高", () => {
  const ctx = makeEnv({ meta: {}, nodes: [form(1280, 720)] }, { grid: 32 });
  assert.equal(ctx.__guide(720, "h"), 720);
});

test("S-UIPARAM-FIX-B4-10-3 Form 內的參考線照原規則：對齊 Grid、8 px 內吸附對齊線", () => {
  const ctx = makeEnv({ meta: {}, nodes: [form(1366, 768)] }, { grid: 32 });
  assert.equal(ctx.__guide(3, "v"), 0);
  assert.equal(ctx.__guide(100, "v"), 96);
  assert.equal(ctx.__guide(1340, "v"), 1344);
});
