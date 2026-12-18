// S-UIPARAM-FIX-B4-04-1..3 — 拖曳位移依畫布縮放換算（PD-UIPARAM-FIX-B4-04-01）。
// 規格：docs/requirements-confirmation/ui-parameters/B4-designer-props.json UIP-B4-04（modify：
//       拖曳位移依畫布縮放換算，位移除以 zoom；其餘照現況）、ui-parameters.md R-UI-20。
// 做法：從 app.js 切出真正的 beginDesignDrag、onDesignPointerMove 與吸附相關函式，在 vm 裡用替身的 DOM 執行，
//       斷言拖曳後元件的 x／y（Grid 關閉、附近沒有對齊線，所以結果只看位移換算）。
// 切片：formRootNode～snapDesignValue 之前；snapDesignValue～clearDesignGuides 之前；clampDesignNodeInForm；
//       beginDesignDrag～setUidesignStatusBadge 之前；onDesignPointerMove。實作若要新增 helper，必須放在切片範圍內。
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
  slice("  function clampDesignNodeInForm(", "  function updateDesignNodeDom("),
  slice("  function beginDesignDrag(", "  function setUidesignStatusBadge("),
  slice("  function onDesignPointerMove(", "  function onDesignPointerUp("),
].join("\n");

// Form 800×600，只有 Form 自己的對齊線 x＝0／400／800、y＝0／300／600；元件寬 60、高 20。
function makeEnv(zoom) {
  const form = { id: "node-form-root", type: "Form", parentId: null, props: { x: 0, y: 0, w: 800, h: 600, layout: "none" } };
  const b = { id: "b", type: "Button", parentId: form.id, props: { x: 430, y: 403, w: 60, h: 20 } };
  const noop = () => {};
  const ctx = {
    designDoc: { meta: { guides: { v: [], h: [] } }, nodes: [form, b], selection: form.id },
    designDrag: null,
    designDragMoved: false,
    designZoom: zoom,
    guideDrag: null,
    uidesignChromeMode: "designer",
    DESIGN_SNAP_PX: 8,
    document: {
      activeElement: null,
      getElementById() { return null; },
      querySelectorAll() { return []; },
      body: { classList: { add: noop, remove: noop } },
    },
    getDesignGridPx: () => 0,
    fillDesignProps: noop,
    setDesignInspectorActive: noop,
    updateDesignNodeDom: noop,
    showDesignGuides: noop,
    touchDesignDirty: noop,
  };
  vm.createContext(ctx);
  vm.runInContext(SRC + "\nglobalThis.__begin = beginDesignDrag; globalThis.__move = onDesignPointerMove;", ctx);
  return { ctx, b };
}

function drag(zoom, dx, dy) {
  const { ctx, b } = makeEnv(zoom);
  ctx.__begin(b, { clientX: 1000, clientY: 500, pointerId: 1 }, null);
  ctx.__move({ clientX: 1000 + dx, clientY: 500 + dy });
  return b.props;
}

test("S-UIPARAM-FIX-B4-04-1 畫布放大 2 倍時，游標移動 100／60 px，元件移動 50／30", () => {
  const p = drag(2, 100, 60);
  assert.equal(p.x, 480);
  assert.equal(p.y, 433);
});

test("S-UIPARAM-FIX-B4-04-2 畫布縮小到 0.5 倍時，游標移動 50／30 px，元件移動 100／60", () => {
  const p = drag(0.5, 50, 30);
  assert.equal(p.x, 530);
  assert.equal(p.y, 463);
});

test("S-UIPARAM-FIX-B4-04-3 畫布 1 倍時，游標移動多少，元件就移動多少", () => {
  const p = drag(1, 100, 60);
  assert.equal(p.x, 530);
  assert.equal(p.y, 463);
});

// S-UIPARAM-FIX-B4-04B-1..3 — 拖曳途中改變縮放（PD-UIPARAM-FIX-B4-04B-01）。
// 規格：docs/bdd/S-UIPARAM-FIX-B4-04B.feature。每次移動的像素差用「當下」的 designZoom 換算。
function startDrag(zoom, x) {
  const { ctx, b } = makeEnv(zoom);
  b.props.x = x;
  ctx.__begin(b, { clientX: 1000, clientY: 500, pointerId: 1 }, null);
  const moveTo = (screenDx) => ctx.__move({ clientX: 1000 + screenDx, clientY: 500 });
  return { ctx, b, moveTo };
}

test("S-UIPARAM-FIX-B4-04B-1 zoom raised mid-drag uses live zoom", () => {
  const { ctx, b, moveTo } = startDrag(1, 100);
  moveTo(40);
  assert.equal(b.props.x, 140);
  ctx.designZoom = 2;
  moveTo(80);
  assert.equal(b.props.x, 160);
  moveTo(120);
  assert.equal(b.props.x, 180);
});

test("S-UIPARAM-FIX-B4-04B-2 delta divided by current zoom", () => {
  for (const [zoom, boardX] of [[0.5, 80], [1, 40], [2, 20]]) {
    const { ctx, b, moveTo } = startDrag(1, 0);
    ctx.designZoom = zoom;
    moveTo(40);
    assert.equal(b.props.x, boardX, "zoom " + zoom);
  }
});

test("S-UIPARAM-FIX-B4-04B-3 constant zoom regression", () => {
  const { b, moveTo } = startDrag(2, 100);
  moveTo(40);
  assert.equal(b.props.x, 120);
  moveTo(594); // 397，距中線 400 在 8 px 內
  assert.equal(b.props.x, 400);
  moveTo(2000); // 超出 Form，夾回 800 - 60
  assert.equal(b.props.x, 740);
});
