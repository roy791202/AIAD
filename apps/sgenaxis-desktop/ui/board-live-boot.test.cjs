// S-BOARD-LIVE-JSON-02-10..02-12 — UI 開機／綁定與手動載入看板的行為測試（PD-BOARD-LIVE-JSON-BOOT-01）。
// TDD 封包：docs/product-plan/board-live-json/06-tdd.md §5.1。
// 做法：從 app.js 切出真正的函式原始碼，在 vm 裡用假的 invoke 與 DOM 執行，斷言可觀察的結果：
// 送給 host 的參數、#board-live-status 文字、狀態列 #status-msg 文字、toast。
// 限制：切片外的 app.js 函式由本檔的替身提供；實作若要新增 helper，必須放在切片範圍內（見 07 §4 ⑥）。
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

const BOOT_SRC = slice("  async function wireBootLoadProjections(", "  /** Bind seam for OPEN");
const MANUAL_SRC = slice("  async function cmdLoadLocalBoard(", "  async function cmdUpsertTask(");

const ROOT = "/work/repo";
const OK = {
  status: "ok",
  message: "已載入 1 張卡（資料時間 2026-11-29T10:00:00+08:00）",
  path: ROOT + "/docs/board.json",
  write_back: false,
  board: { tasks: [{ id: "T-1", title: "Task one", zone: "green" }] },
};
const EMPTY = {
  status: "empty",
  message: "看板沒有卡片：" + ROOT + "/docs/board.json",
  path: ROOT + "/docs/board.json",
  write_back: false,
  board: { tasks: [] },
};
const MISSING = {
  status: "error",
  message: "找不到看板檔案：" + ROOT + "/docs/missing.json",
  path: ROOT + "/docs/missing.json",
  write_back: false,
  board: null,
};

function element() {
  return {
    textContent: "",
    value: "",
    hidden: false,
    classList: { toggle() {}, add() {}, remove() {} },
  };
}

function harness(boardResult, opts) {
  opts = opts || {};
  const els = new Map();
  const get = (id) => {
    if (!els.has(id)) els.set(id, element());
    return els.get(id);
  };
  get("board-path-input").value = opts.inputPath || "";
  const calls = [];
  const toasts = [];
  const rendered = [];
  const ctx = {
    document: { getElementById: get },
    cachedProjectRoot: ROOT,
    invoke: async (cmd, args) => {
      calls.push([cmd, JSON.parse(JSON.stringify(args || {}))]);
      if (cmd === "load_local_board") return JSON.parse(JSON.stringify(boardResult));
      if (cmd === "git_workbench_summary") return { status: "not_run", message: "NOT RUN" };
      throw new Error("unexpected command " + cmd);
    },
    toast: (m) => toasts.push(String(m)),
    setStatus: (m) => {
      get("status-msg").textContent = String(m);
    },
    setBoardLiveStatus: (m, isError) => {
      const el = get("board-live-status");
      el.textContent = m || "";
      el.isError = !!isError;
    },
    showBoardError: (m) => {
      get("board-error-body").textContent = m || "無法取得看板投影。";
      ctx.toast(m || "無法取得看板投影。");
    },
    renderBoard: (b) => rendered.push(b),
    refreshProjectBinding: async () => {},
    requireBoundProjectRoot: () => ROOT,
    boardPathFromInput: () => get("board-path-input").value.trim() || "docs/board.json",
    showPanel: () => {},
    isGitUxMockMode: () => false,
    bootGitUxMockIfPresent: () => {},
    renderGitNotRun: () => {},
    renderGitSummary: () => {},
    gitRepoArg: () => ROOT,
  };
  vm.createContext(ctx);
  vm.runInContext(BOOT_SRC + "\n" + MANUAL_SRC + "\nglobalThis.__boot = wireBootLoadProjections; globalThis.__manual = cmdLoadLocalBoard;", ctx);
  return {
    boot: (o) => ctx.__boot(o),
    manual: () => ctx.__manual(),
    loadCalls: () => calls.filter((c) => c[0] === "load_local_board"),
    liveStatus: () => get("board-live-status").textContent,
    statusBar: () => get("status-msg").textContent,
    toasts,
    rendered,
  };
}

const STARTS = [
  { reason: "boot", quiet: true },
  { reason: "bind", quiet: false },
];

test("s_board_live_json_02_10_startup_ok_shows_host_message_and_toast", async () => {
  for (const o of STARTS) {
    const h = harness(OK);
    await h.boot(o);
    assert.equal(h.rendered.at(-1)?.tasks?.length, 1, o.reason + ": 工項表要顯示 host 回傳的卡片");
    assert.equal(h.liveStatus(), OK.message, o.reason + ": #board-live-status 要等於 host 的 message");
    assert.ok(h.statusBar().includes(OK.message), o.reason + ": 狀態列要包含 host 的 message，實際是：" + h.statusBar());
    assert.ok(h.toasts.includes("已載入本機看板投影"), o.reason + ": 要跳 toast「已載入本機看板投影」，實際：" + JSON.stringify(h.toasts));
  }
});

test("s_board_live_json_02_10_startup_empty_shows_host_message_and_toast", async () => {
  for (const o of STARTS) {
    const h = harness(EMPTY);
    await h.boot(o);
    assert.equal(h.liveStatus(), EMPTY.message, o.reason + ": #board-live-status 要等於 host 的 message");
    assert.ok(h.statusBar().includes(EMPTY.message), o.reason + ": 狀態列要包含 host 的 message，實際是：" + h.statusBar());
    assert.ok(h.toasts.includes("本機看板為空"), o.reason + ": 要跳 toast「本機看板為空」，實際：" + JSON.stringify(h.toasts));
    assert.ok(!h.toasts.includes("已載入本機看板投影"), o.reason + ": 空板不可跳成功 toast");
  }
});

test("s_board_live_json_02_11_startup_error_shows_host_message", async () => {
  for (const o of STARTS) {
    const h = harness(MISSING);
    await h.boot(o);
    assert.ok(h.toasts.includes(MISSING.message), o.reason + ": toast 要顯示 host 的 message，實際：" + JSON.stringify(h.toasts));
    assert.equal(h.liveStatus(), MISSING.message, o.reason + ": #board-live-status 要等於 host 的 message");
    assert.ok(h.statusBar().includes(MISSING.message), o.reason + ": 狀態列要包含 host 的 message，實際是：" + h.statusBar());
    assert.ok(!h.toasts.includes("已載入本機看板投影"), o.reason + ": 失敗不可跳成功 toast");
  }
});

test("s_board_live_json_02_12_startup_load_asks_host_to_persist_path", async () => {
  for (const o of STARTS) {
    const h = harness(OK, { inputPath: ROOT + "\\docs\\PROJECT-BOARD.html" });
    await h.boot(o);
    const loads = h.loadCalls();
    assert.equal(loads.length, 1, o.reason + ": 只呼叫一次 load_local_board");
    const args = loads[0][1].args;
    assert.equal(args.persist_path, true, o.reason + ": 開機／綁定載入要帶 persist_path: true");
    assert.equal(args.path, ROOT + "\\docs\\PROJECT-BOARD.html", o.reason + ": 路徑原樣交給 host，由 host 換成新路徑");
    assert.equal(args.project_root, ROOT, o.reason + ": 要帶已綁定的專案根目錄");
  }
});

test("s_board_live_json_02_10_manual_load_shows_host_message", async () => {
  for (const [result, toastText] of [[OK, "已載入本機看板投影"], [EMPTY, "本機看板為空"]]) {
    const h = harness(result);
    await h.manual();
    assert.equal(h.liveStatus(), result.message, result.status + ": 手動載入的 #board-live-status 要等於 host 的 message");
    assert.ok(h.toasts.includes(toastText), result.status + ": 要跳 toast「" + toastText + "」");
    assert.equal(h.loadCalls()[0][1].args.persist_path, true, "手動載入維持 persist_path: true");
  }
});
