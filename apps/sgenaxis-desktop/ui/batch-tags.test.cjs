// PD-BATCH-TAGS-PERMISSION-01: 工項 → 批次 BDD／TDD 標籤.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8").replace(/\r\n/g, "\n");
const slice = (from, to) => {
  const a = APP.indexOf(from), b = APP.indexOf(to, a);
  assert.ok(a >= 0 && b > a, from);
  return APP.slice(a, b);
};
const plain = (v) => JSON.parse(JSON.stringify(v));

function row(id) {
  const on = new Set();
  return { dataset: { taskId: id }, attrs: {}, on, classList: { toggle: (c, v) => (v ? on.add(c) : on.delete(c)) }, setAttribute(k, v) { this.attrs[k] = v; } };
}

/** The main window with a board of `ids`; `answers` are what is typed into the questions. */
function open(ids, answers = [], { fail } = {}) {
  const calls = [], said = [], asked = [], rows = [];
  const list = { appendChild: (el) => rows.push(el), set innerHTML(_v) { rows.length = 0; } };
  const box = {
    console, Array, Object, String, Number, Set, ids, selectedTaskId: null, selectedTaskIds: [], lastBoard: null, sceneBoard: null,
    boardFilter: "overview", activeRunId: null, btnCancel: null, ZONE_STATUS_LABEL: {},
    window: { prompt: (text) => { asked.push(text); assert.ok(answers.length, "one question too many: " + text); return answers.shift(); } },
    toast: (m) => said.push(m), setStatus: (m) => said.push(m), showPanel() {}, refreshEvidenceSummary() {}, showBoardError: (m) => { throw new Error(m); },
    renderDocumentIdentity() {}, documentIdentityController: { view() {} }, setSidebarCounts() {}, updateFilterChrome() {},
    boardTasks: (b) => (b && b.tasks) || [], filterTasks: (t) => t, boardLightSetHtml: () => "", boardProjectionDash: () => "", boardTagCell: () => "", escapeHtml: (s) => s,
    document: {
      getElementById: (id) => (id === "board-tasks" ? list : null),
      querySelectorAll: () => rows,
      createElement: () => { const r = row(""); r.addEventListener = () => {}; return r; },
    },
    invoke: async (name, a) => { calls.push([name, plain(a.args)]); if (fail) throw fail; return { generation: 2, tasks: ids.map((id) => ({ id, title: id, bdd: a.args.bdd, tdd: a.args.tdd })) }; },
  };
  vm.createContext(box);
  vm.runInContext(
    slice("  function boardForScene(", "  function buildWorkSgJson(") + slice("  function renderBoard(", "  function renderEvidenceEmpty(") +
      slice("  function selectWorkItem(", "  function setBoardFilter(") + slice("  function splitTagInput(", "  async function finishRunUi(") +
      slice("  function applyEditProjection(", "  async function cmdEditInvoke("),
    box
  );
  box.renderBoard({ tasks: ids.map((id) => ({ id, title: id, bdd: [], tdd: [] })) });
  return { box, calls, said, asked, selected: () => rows.filter((r) => r.on.has("selected") || /\bselected\b/.test(r.className || "")).map((r) => r.dataset.taskId) };
}

test("every selected item gets the tags, and the question and the answer say how many", async () => {
  const w = open(["a", "b", "c"], ["B-1, B-2", "T-1;T-2\n"]);
  w.box.applyEditProjection({ selected: ["a", "b", "c"] });
  w.said.length = 0;
  await w.box.cmdBatchWorkTags();
  assert.deepEqual(w.calls, [["batch_work_tags", { work_item_ids: ["a", "b", "c"], bdd: ["B-1", "B-2"], tdd: ["T-1", "T-2"] }]]);
  assert.equal(w.asked.length, 2);
  for (const text of w.asked) assert.match(text, /3 個工項/);
  for (const text of w.said) assert.match(text, /已為 3 個工項加上標籤.*只在這次開啟期間保留.*不會存進專案/);
  assert.ok(w.said.length);
  assert.deepEqual(w.selected(), ["a", "b", "c"], "the selection stays");
});

test("one click selects one item again; undoing the selection counts too", async () => {
  const w = open(["a", "b"], ["B-1", "", "B-1", ""]);
  w.box.applyEditProjection({ selected: ["a", "b"] });
  w.box.selectWorkItem("b", "b");
  await w.box.cmdBatchWorkTags();
  assert.deepEqual(w.calls[0][1], { work_item_ids: ["b"], bdd: ["B-1"], tdd: [] });
  w.box.applyEditProjection({ selected: ["a", "b"] });
  w.box.applyEditProjection({ selected: ["a"] });
  await w.box.cmdBatchWorkTags();
  assert.deepEqual(w.calls[1][1].work_item_ids, ["a"]);
});

test("items that are not on the board any more are left out; without any it asks", async () => {
  const w = open(["a", "b"], ["B-1", "", "b", "B-1", ""]);
  w.box.applyEditProjection({ selected: ["a", "b"] });
  w.box.renderBoard({ tasks: [{ id: "a" }, { id: "x" }] });
  await w.box.cmdBatchWorkTags();
  assert.deepEqual(w.calls[0][1].work_item_ids, ["a"]);
  w.box.renderBoard({ tasks: [{ id: "x" }] });
  await w.box.cmdBatchWorkTags();
  assert.match(w.asked[2], /工項編號/);
  assert.deepEqual(w.calls[1][1].work_item_ids, ["b"]);
});

test("cancelling any question changes nothing and says nothing", async () => {
  for (const answers of [[null], ["a", null], ["a", "B-1", null]]) {
    const w = open(["a"], answers);
    w.said.length = 0;
    await w.box.cmdBatchWorkTags();
    assert.deepEqual([w.calls, w.said, answers], [[], [], []]);
  }
});

test("nothing entered: nothing is done, and it says so", async () => {
  for (const [answers, why] of [[[" , "], /沒有指定工項/], [["a", "", " ; "], /沒有輸入標籤/]]) {
    const w = open(["a"], answers);
    w.said.length = 0;
    await w.box.cmdBatchWorkTags();
    assert.deepEqual(w.calls, []);
    for (const text of w.said) { assert.match(text, why); assert.match(text, /沒有變更/); }
    assert.ok(w.said.length);
  }
});

test("a reason of the host is shown once, in Chinese", async () => {
  const w = open(["a"], ["a", "B-1", ""], { fail: "未知工項「a」。沒有變更任何工項。" });
  w.said.length = 0;
  await w.box.cmdBatchWorkTags();
  for (const text of w.said) assert.equal(text, "沒有加上標籤：未知工項「a」。沒有變更任何工項。");
});

test("a scene is saved without the tags of this session, and keeps its own", () => {
  const w = open(["a"]);
  w.box.renderBoard({ generation: 3, tasks: [{ id: "a", title: "A", zone: "gray", bdd: ["B-1"], tdd: ["T-1"] }] });
  assert.deepEqual(plain(w.box.boardForScene()), { generation: 3, tasks: [{ id: "a", title: "A", zone: "gray", bdd: [], tdd: [] }] });
  assert.deepEqual([...w.box.lastBoard.tasks[0].bdd], ["B-1"], "the board on screen keeps them");
  w.box.sceneBoard = { tasks: [{ id: "s", bdd: ["OWN"] }] };
  w.box.renderBoard(w.box.sceneBoard);
  assert.deepEqual(plain(w.box.boardForScene()), { tasks: [{ id: "s", bdd: ["OWN"] }] });
});
