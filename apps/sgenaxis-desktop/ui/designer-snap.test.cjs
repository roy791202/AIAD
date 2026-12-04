// S-UIPARAM-FIX-B4-02-1..6 — UI Designer 拖曳吸附的行為測試（PD-UIPARAM-FIX-B4-02-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B4-designer-props.json UIP-B4-02（modify）
//       與 .agents/skills/ai-dev-product-tests/references/ui-parameters.md R-UI-18、R-UI-20。
// 做法：從 app.js 切出真正的函式原始碼，在 vm 裡用替身的 designDoc 與 DOM 執行，斷言元件的 x／y。
// 限制：切片外的 app.js 函式由本檔的替身提供（getDesignGridPx、formRootNode、childDesignNodes、
// touchDesignDirty、updateDesignNodeDom、fillDesignProps、clearDesignGuides、document）。實作若要新增 helper，
// 必須放在下面三個切片範圍內：snapDesignValue～clearDesignGuides 之前、clampDesignNodeInForm 本身、
// endDesignDrag 本身。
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

const SNAP_SRC = slice("  function snapDesignValue(", "  function clearDesignGuides(");
const CLAMP_SRC = slice("  function clampDesignNodeInForm(", "  function updateDesignNodeDom(");
const END_SRC = slice("  function endDesignDrag(", "  function onDesignPointerMove(");

// Form 800×600；元件 a 在 (200, 100)，大小 100×40，提供對齊線 x＝200／250／300、y＝100／120／140。
// Form 本身提供 x＝0／400／800、y＝0／300／600。
function makeEnv(opts) {
  const o = opts || {};
  const form = {
    id: "node-form-root",
    type: "Form",
    parentId: null,
    props: { x: 0, y: 0, w: o.formW || 800, h: o.formH || 600, layout: "none" },
  };
  const a = { id: "a", type: "Button", parentId: form.id, props: { x: 200, y: 100, w: 100, h: 40 } };
  const b = { id: "b", type: "Button", parentId: form.id, props: Object.assign({}, o.b) };
  const ctx = {
    designDoc: { meta: { guides: { v: [], h: [] } }, nodes: [form, a, b] },
    designDrag: null,
    DESIGN_SNAP_PX: 8,
    __grid: o.grid === undefined ? 8 : o.grid,
    calls: [],
    document: { body: { classList: { remove() {} } }, getElementById() { return null; } },
  };
  ctx.getDesignGridPx = () => ctx.__grid;
  ctx.formRootNode = () => form;
  ctx.childDesignNodes = () => ctx.designDoc.nodes.filter((n) => n.parentId === form.id);
  ctx.touchDesignDirty = () => ctx.calls.push("dirty");
  ctx.updateDesignNodeDom = () => ctx.calls.push("dom");
  ctx.fillDesignProps = () => ctx.calls.push("fill");
  ctx.clearDesignGuides = () => ctx.calls.push("clearGuides");
  vm.createContext(ctx);
  vm.runInContext(
    SNAP_SRC + "\n" + CLAMP_SRC + "\n" + END_SRC +
      "\nglobalThis.__applySnap = applyDesignSnap; globalThis.__endDrag = function (c) { designDrag = { nodeId: 'b' }; endDesignDrag(c); };",
    ctx
  );
  return { ctx, b };
}

test("S-UIPARAM-FIX-B4-02-1 只有一條候選邊靠近對齊線時，吸到那條對齊線", () => {
  // b 寬 60：左邊 203 離 a 的左邊 200 只有 3 px；中線 233、右邊 263 附近 8 px 內都沒有對齊線。
  const { ctx, b } = makeEnv({ b: { x: 203, y: 400, w: 60, h: 20 } });
  ctx.__applySnap(b);
  assert.equal(b.props.x, 200);
  assert.equal(b.props.y, 400);
});

test("S-UIPARAM-FIX-B4-02-2 多條候選邊都靠近對齊線時，取距離最近的那條", () => {
  // b 寬 96：左邊 206 離 200 有 6、中線 254 離 250 有 4、右邊 302 離 300 有 2 → 右邊對齊 300。
  const { ctx, b } = makeEnv({ b: { x: 206, y: 400, w: 96, h: 20 } });
  ctx.__applySnap(b);
  assert.equal(b.props.x, 204);
});

test("S-UIPARAM-FIX-B4-02-3 最近的對齊線在 9 px 外時不吸附，改對齊 Grid", () => {
  // b 寬 60：左邊 209 離 200 有 9；中線 239、右邊 269 附近都沒有對齊線 → Grid 8 → 208。
  const { ctx, b } = makeEnv({ b: { x: 209, y: 400, w: 60, h: 20 } });
  ctx.__applySnap(b);
  assert.equal(b.props.x, 208);
});

test("S-UIPARAM-FIX-B4-02-4 兩軸分開判斷：x 吸到對齊線時，y 沒有對齊線就對齊 Grid", () => {
  // x 同情境 1；y：上 403、中 413、下 423，8 px 內沒有對齊線 → Grid 8 → 400。
  const { ctx, b } = makeEnv({ b: { x: 203, y: 403, w: 60, h: 20 } });
  ctx.__applySnap(b);
  assert.equal(b.props.x, 200);
  assert.equal(b.props.y, 400);
});

test("S-UIPARAM-FIX-B4-02-5 Grid 關閉而且沒有對齊線時，位置不變", () => {
  // x：左 430、中 460、右 490，離 Form 中線 400 與其他對齊線都超過 8 px；y：上 403、中 413、下 423 同樣沒有。
  const { ctx, b } = makeEnv({ grid: 0, b: { x: 430, y: 403, w: 60, h: 20 } });
  ctx.__applySnap(b);
  assert.equal(b.props.x, 430);
  assert.equal(b.props.y, 403);
});

test("S-UIPARAM-FIX-B4-02-6 拖曳放開後，對齊 Grid 也不會把元件推出 Form", () => {
  // Form 寬 800、Grid 64；b 寬 100 在 x=690：三條候選邊 8 px 內都沒有對齊線，
  // Grid 進位會到 704（右邊 804 超出 Form），放開後要留在 Form 內：x ≤ 700。
  const { ctx, b } = makeEnv({ grid: 64, b: { x: 690, y: 256, w: 100, h: 20 } });
  ctx.__endDrag(true);
  assert.ok(b.props.x + b.props.w <= 800, "x=" + b.props.x + " 超出 Form");
  assert.ok(b.props.x >= 0);
  assert.equal(b.props.x, 700);
});
