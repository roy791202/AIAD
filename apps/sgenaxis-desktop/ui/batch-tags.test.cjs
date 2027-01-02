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
    console, Array, Object, String, Number, Set, ids, selectedTaskId: null, selectedTaskIds: [], lastBoard: null, sceneBoard: null, sessionTags: new Map(), cachedProjectRoot: "",
    boardFilter: "overview", activeRunId: null, btnCancel: null, ZONE_STATUS_LABEL: {},
    window: { prompt: (text) => { asked.push(text); assert.ok(answers.length, "one question too many: " + text); return answers.shift(); } },
    toast: (m) => said.push(m), setStatus: (m) => said.push(m), showPanel() {}, refreshEvidenceSummary() {}, showBoardError: (m) => { throw new Error(m); },
    renderDocumentIdentity() {}, documentIdentityController: { view() {} }, setSidebarCounts() {}, updateFilterChrome() {},
    boardTasks: (b) => (b && b.tasks) || [], filterTasks: (t) => t, boardLightSetHtml: () => "", boardProjectionDash: () => "", boardTagCell: (tags) => "[" + tags.join(" ") + "]", escapeHtml: (s) => s,
    document: {
      getElementById: (id) => (id === "board-tasks" ? list : null),
      querySelectorAll: () => rows,
      createElement: () => { const r = row(""); r.addEventListener = () => {}; return r; },
    },
    invoke: async (name, a) => { calls.push([name, plain(a.args)]); if (fail) throw fail; return { generation: 2, tasks: ids.map((id) => ({ id, title: id, bdd: a.args.bdd, tdd: a.args.tdd })) }; },
  };
  vm.createContext(box);
  vm.runInContext(
    slice("  function boardForScene(", "  function buildDesignSguiJson(") + slice("  function renderBoard(", "  function renderEvidenceEmpty(") +
      slice("  function selectWorkItem(", "  function setBoardFilter(") + slice("  function splitTagInput(", "  async function finishRunUi(") +
      slice("  function applyEditProjection(", "  async function cmdEditInvoke("),
    box
  );
  box.renderBoard({ tasks: ids.map((id) => ({ id, title: id, bdd: [], tdd: [] })) });
  const shown = () => rows.map((r) => r.dataset.taskId + [...r.innerHTML.matchAll(/\[.*?\]/g)].join(""));
  return { box, calls, said, asked, shown, selected: () => rows.filter((r) => r.on.has("selected") || /\bselected\b/.test(r.className || "")).map((r) => r.dataset.taskId) };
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

test("the board of the host is saved without the tags of this session", () => {
  const w = open(["a"]);
  w.box.renderBoard({ generation: 3, tasks: [{ id: "a", title: "A", zone: "gray", bdd: ["B-1"], tdd: ["T-1"] }] });
  assert.deepEqual(plain(w.box.boardForScene()), { generation: 3, tasks: [{ id: "a", title: "A", zone: "gray", bdd: [], tdd: [] }] });
  assert.deepEqual(w.shown(), ["a[B-1][T-1]"]);
  w.box.renderBoard(w.box.lastBoard);
  assert.deepEqual(w.shown(), ["a[B-1][T-1]"], "drawn again, as after choosing a filter");
  w.box.renderBoard({ tasks: [{ id: "a", title: "A", bdd: [], tdd: ["T-1"] }, { id: "b", title: "B" }] });
  assert.deepEqual(w.shown(), ["a[][T-1]", "b[][]"], "a kind alone");
  w.box.renderBoard({ tasks: [{ id: "a", title: "A" }] });
  assert.deepEqual(w.shown(), ["a[][]"], "what the host says last");
});

const SCENE = () => ({ active_run_id: null, tasks: [
  { id: "a", title: "Own title", zone: "green", kind: "task", ref: "R-1", status: "done", bdd: ["OWN", "B-1"], tdd: ["OWN-T"], note: "a note", more: { x: 1 } },
  { id: "only", title: "Only here", zone: "yellow", kind: "idea", ref: "R-2", status: "", bdd: [], tdd: [], note: "n" },
] });

/** The window with the board of the host, and then a scene with more in it. */
function openScene(answers, opts) {
  const w = open(["a", "b"], answers, opts);
  Object.assign(w.box, { designDoc: {}, designBlocked: null, designToXml: () => "", archDoc: {}, archDocToXml: () => "<eluslotArch/>", Date: class { toISOString() { return "now"; } } });
  vm.runInContext(slice("  function escapeXml(", "  /** SSOT 存取格式：XML") + slice("  function stripXmlDeclaration(", "  function designNodeToXml(") + slice("  function sceneDocToSgsXml(", "  function sceneDocFromSgsXml("), w.box);
  w.box.sceneBoard = SCENE();
  w.box.renderBoard(w.box.sceneBoard);
  w.files = () => [w.box.sceneDocToSgsXml(), w.box.buildWorkSgJson()];
  w.before = w.files();
  for (const text of w.before) for (const part of ["Own title", "green", "R-1", "done", "OWN", "OWN-T", "a note", "Only here"]) assert.ok(text.includes(part), part);
  return w;
}

test("tags of this session are drawn beside the scene's own and change nothing in its files", async () => {
  const w = openScene(["B-1, B-2", "T-1", "B-3", ""]);
  w.box.selectWorkItem("a", "a");
  const board = w.box.lastBoard;
  await w.box.cmdBatchWorkTags();
  assert.deepEqual(w.shown(), ["a[OWN B-1 B-2][OWN-T T-1]", "only[][]"], "drawn at once, none twice, nothing gone");
  assert.deepEqual(w.files(), w.before);
  await w.box.cmdBatchWorkTags();
  assert.deepEqual([w.shown()[0], w.files()], ["a[OWN B-1 B-3][OWN-T]", w.before]);
  assert.equal(w.box.lastBoard, board);
  assert.deepEqual(w.selected(), ["a"]);
  w.box.renderBoard(w.box.lastBoard);
  assert.deepEqual(w.files(), w.before, "after drawing it again");
});

test("refused or cancelled: the scene and what is shown stay", async () => {
  for (const [answers, opts] of [[["B-1", ""], { fail: "why" }], [[null]], [["B-1", null]], [["", ""]]]) {
    const w = openScene(answers, opts);
    w.box.selectWorkItem("only", "only");
    const shown = w.shown();
    await w.box.cmdBatchWorkTags();
    assert.deepEqual([w.shown(), w.files(), w.selected()], [shown, w.before, ["only"]]);
  }
});

test("a scene loaded again shows the tags of this session and keeps its content", async () => {
  const w = openScene(["B-2", ""]);
  w.box.selectWorkItem("a", "a");
  await w.box.cmdBatchWorkTags();
  w.box.sceneBoard = SCENE();
  w.box.renderBoard(w.box.sceneBoard);
  assert.deepEqual([w.shown()[0], w.files()], ["a[OWN B-1 B-2][OWN-T]", w.before]);
});

test("another project: no tags of the session and no selection, and the scene is as before", async () => {
  for (const how of ["binding", "bound"]) {
    const w = openScene(["B-2", "", "x", "B-1", ""]);
    Object.assign(w.box, {
      showStartNotice() {}, isForbiddenDemoRoot: () => false, updateToolbarBinding() {}, cachedBoardPath: "", cachedAgentActive: false,
      wireBootLoadProjections: async () => {}, tryLoadProjectSceneQuiet: async () => {},
    });
    w.box.documentIdentityController.invalidate = () => {};
    vm.runInContext(slice("  /** Selection and session tags go by item number", "  function requireBoundProjectRoot(") + slice("  async function onProjectBound(", "\n  }\n") + "\n  }\n", w.box);
    const go = (root) => (how === "binding" ? w.box.applyProjectBindingFromDto({ project_root: root }) : w.box.onProjectBound(root));
    await go("C:\\Work\\A");
    w.box.applyEditProjection({ selected: ["a", "only"] });
    w.box.selectedTaskIds = ["a"];
    await w.box.cmdBatchWorkTags();
    await go("c:/work/a/");
    assert.deepEqual([w.shown()[0], w.box.selectedTaskId, w.box.selectedTaskIds.length], ["a[OWN B-1 B-2][OWN-T]", "only", 1], "the same folder");
    await go("C:\\Work\\B");
    assert.deepEqual([w.shown(), w.selected(), w.files()], [["a[OWN B-1][OWN-T]", "only[][]"], [], w.before]);
    assert.deepEqual([w.box.selectedTaskId, w.box.selectedTaskIds.length], [null, 0]);
    await w.box.cmdBatchWorkTags();
    assert.match(w.asked[2], /工項編號/, "it asks for which items");
  }
});

test("full-width separators count like the others", () => {
  assert.deepEqual([...open([]).box.splitTagInput("a，b、c；d, e;f\ng")], ["a", "b", "c", "d", "e", "f", "g"]);
});
