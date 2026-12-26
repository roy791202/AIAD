"use strict";
// PD-GIT-WRITE-UI-01 — the visible Push button must reach the existing approval flow.
// The real git-ux-mock.js and the real Git section of app.js run in one vm with a
// fake document and a fake invoke. No Git process and no remote is involved here.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, name), "utf8");
const MOCK = read("git-ux-mock.js");
const APP = read("app.js");
const INDEX = read("index.html");

function slice(startMarker, endMarker) {
  const start = APP.indexOf(startMarker);
  assert.ok(start >= 0, "app.js: missing " + startMarker);
  const end = APP.indexOf(endMarker, start);
  assert.ok(end > start, "app.js: missing " + endMarker);
  return APP.slice(start, end);
}
const GIT_SRC = slice("  let selectedGitPath = null;", "  function bootSettingsUxMockIfPresent(");
const REFRESH_SRC = slice("  async function cmdGitRefresh(", "  /**\n   * PD-WIRE-BOOT-01".replace(/\n/g, APP.includes("\r\n") ? "\r\n" : "\n"));

const REPO = "C:/work/demo";
function summary(extra) {
  return Object.assign(
    {
      status: "ok", repo: REPO, branch: "feature/demo", entries: [], entry_count: 0,
      recent_commits: [{ hash: "a".repeat(40), subject: "first" }], diff_text: "",
      ahead: 2, behind: 0, upstream: "origin/feature/demo", branches: [], tags: [], stashes: [],
      remotes: [{ name: "origin", url: "C:/work/remote.git" }], writes_enabled: true,
    },
    extra
  );
}

function element(id) {
  const kids = new Map();
  const attrs = new Map();
  const el = {
    id, innerHTML: "", textContent: "", value: "", hidden: false, disabled: false, checked: false,
    title: "", className: "", dataset: {}, style: {}, children: [],
    classList: { on: new Set(), add(c) { this.on.add(c); }, remove(c) { this.on.delete(c); },
      toggle(c, v) { if (v) this.on.add(c); else this.on.delete(c); }, contains(c) { return this.on.has(c); } },
    addEventListener() {}, focus() {}, close() { el.open = false; }, showModal() { el.open = true; },
    setAttribute: (k, v) => attrs.set(k, v), getAttribute: (k) => (attrs.has(k) ? attrs.get(k) : null),
    hasAttribute: (k) => attrs.has(k), appendChild: (c) => el.children.push(c),
    querySelectorAll: () => [],
    querySelector(sel) { if (!kids.has(sel)) kids.set(sel, element(sel)); return kids.get(sel); },
  };
  return el;
}

async function harness(options) {
  const opts = Object.assign({ dto: summary(), pushResult: { ok: true, op: "push", message: "push ok", local_preserved: true } }, options);
  const nodes = new Map();
  const get = (sel) => { if (!nodes.has(sel)) nodes.set(sel, element(sel)); return nodes.get(sel); };
  const clicks = [];
  const document = {
    querySelector: get, getElementById: (id) => get("#" + id), querySelectorAll: () => [],
    createElement: element, activeElement: null,
    addEventListener: (type, fn) => { if (type === "click") clicks.push(fn); },
  };
  get("#git-ux-root").querySelector = get;
  get("#panel-git").querySelector = () => null;
  // Start state as in index.html.
  get("#git-approve").hidden = true;
  get("#git-status-line").hidden = true;
  get("#git-approve-remote").value = "origin";
  const calls = [];
  const toasts = [];
  const sandbox = {
    document, console, setTimeout, clearTimeout, toasts,
    cachedProjectRoot: opts.unbound ? "" : REPO,
    invoke: opts.browser ? null : async (command, payload) => {
      calls.push({ command, payload });
      if (command === "git_workbench_summary") return opts.dto;
      if (command === "git_workbench_diff") return { diff_text: "" };
      if (command === "git_write_push") {
        if (opts.onPush) opts.onPush(sandbox);
        if (opts.pushThrows) throw new Error(opts.pushThrows);
        return opts.pushResult;
      }
      throw new Error("unexpected command " + command);
    },
    toast: (m) => toasts.push(m), setStatus() {}, refreshProjectBinding: async () => {},
    isForbiddenDemoRoot: (v) => v === "/demo/root", escapeHtml: String, cmdGitDiff() {},
    gitIndexCommitRootSync: null,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(MOCK, sandbox, { filename: "git-ux-mock.js" });
  vm.runInContext(
    GIT_SRC + REFRESH_SRC +
      "\nmountGitIndexCommitUi = () => ({ syncProjectRoot() {} });" +
      "\nglobalThis.api = { wireGitIndexCommitUi, cmdGitRefresh, confirmGitApprove, cancelGitApprove, showGitApprove };",
    sandbox, { filename: "app.js#git" }
  );
  if (opts.browser) sandbox.EluSlotGitUxMock.boot("dirty");
  else {
    sandbox.api.wireGitIndexCommitUi();
    await sandbox.api.cmdGitRefresh();
  }
  const clickOp = (op) => {
    const target = element(op);
    target.dataset = { op };
    target.closest = (sel) => (sel === "#git-ux-op-dialog" ? null : target);
    clicks.forEach((fn) => fn({ target }));
  };
  return {
    get, toasts, sandbox, api: sandbox.api, clickOp,
    pushes: () => calls.filter((c) => c.command === "git_write_push"),
    writes: () => calls.filter((c) => c.command.startsWith("git_write_")),
    box: get("#git-approve"), line: get("#git-status-line"), dialog: get("#git-ux-op-dialog"),
  };
}

test("visible Push button exists and is an ordinary, reachable button", () => {
  const button = INDEX.match(/<button[^>]*data-op="REMOTE-PUSH"[^>]*>/);
  assert.ok(button);
  assert.doesNotMatch(button[0], /hidden|aria-hidden|tabindex="-1"/);
});

test("Push opens the approval box with what will be pushed and runs nothing yet", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  assert.equal(h.box.hidden, false, "the approval box must open");
  assert.notEqual(h.dialog.open, true, "the simulated dialog must not open in live mode");
  assert.equal(h.get("#git-approve-title").textContent, "審核 Push");
  const lede = h.get("#git-approve-lede").textContent;
  assert.ok(lede.includes(REPO), "repository is shown");
  assert.ok(lede.includes("feature/demo"), "branch is shown");
  assert.ok(lede.includes("origin/feature/demo") && lede.includes("2"), "upstream and ahead count are shown");
  assert.equal(h.get("#git-approve-remote").value, "origin");
  assert.equal(h.get("#git-approve-refspec").value, "feature/demo");
  assert.equal(h.get("#git-approve-remote-wrap").hidden, false);
  assert.equal(h.get("#git-approve-refspec-wrap").hidden, false);
  assert.deepEqual(h.writes(), []);
});

test("values left by an earlier operation do not leak into Push", async () => {
  const h = await harness();
  h.api.showGitApprove("set-upstream", { branch: "x", remote: "other", name: "old-branch" });
  h.api.cancelGitApprove();
  h.clickOp("REMOTE-PUSH");
  assert.equal(h.get("#git-approve-remote").value, "origin");
  assert.equal(h.get("#git-approve-refspec").value, "feature/demo");
  assert.match(h.get("#git-approve-refspec-wrap").querySelector("span").textContent, /Refspec/);
});

test("approve pushes exactly once with approved:true and reports success", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  await Promise.all([h.api.confirmGitApprove(), h.api.confirmGitApprove()]);
  assert.equal(h.pushes().length, 1);
  assert.deepEqual(JSON.parse(JSON.stringify(h.pushes()[0].payload)), {
    args: { repo: REPO, remote: "origin", refspec: "feature/demo", approved: true },
  });
  assert.equal(h.box.hidden, true);
  assert.equal(h.line.hidden, false, "the result is visible");
  assert.match(h.line.textContent, /push 成功/);
  assert.equal(h.line.classList.contains("error"), false);
});

test("the approved repository is pushed even when the project changes meanwhile", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  h.get("#git-repo").value = "C:/work/other";
  await h.api.confirmGitApprove();
  assert.equal(h.pushes()[0].payload.args.repo, REPO);
});

test("reject calls no write command", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  assert.equal(h.box.hidden, false);
  h.api.cancelGitApprove();
  await h.api.confirmGitApprove();
  assert.equal(h.box.hidden, true);
  assert.deepEqual(h.writes(), []);
  assert.match(h.line.textContent, /已拒絕/);
});

for (const [name, field, value] of [
  ["plus refspec", "#git-approve-refspec", "+feature/demo"],
  ["force option", "#git-approve-refspec", "--force"],
  ["short force option", "#git-approve-refspec", "-f"],
  ["mirror option", "#git-approve-refspec", "--mirror"],
  ["delete refspec", "#git-approve-refspec", ":feature/demo"],
  ["force option as remote", "#git-approve-remote", "--force"],
]) {
  test("force and other destructive forms are refused: " + name, async () => {
    const h = await harness();
    h.clickOp("REMOTE-PUSH");
    h.get(field).value = value;
    await h.api.confirmGitApprove();
    assert.deepEqual(h.writes(), []);
    assert.equal(h.line.hidden, false);
    assert.equal(h.line.classList.contains("error"), true);
    assert.match(h.line.textContent, /force/);
  });
}

for (const [name, options, pattern] of [
  ["no repository", { unbound: true, dto: { status: "not_run", message: "尚未綁定專案" } }, /沒有可用的 Git 儲存庫.*尚未綁定專案/],
  ["no remote", { dto: summary({ remotes: [], upstream: null, ahead: 0 }) }, /尚未設定遠端/],
  ["detached HEAD as the host reports it", { dto: summary({ branch: "HEAD", upstream: null, ahead: 0 }) }, /不在任何分支/],
  ["detached HEAD", { dto: summary({ branch: null, upstream: null, ahead: 0 }) }, /不在任何分支/],
  ["writes off", { dto: summary({ writes_enabled: false }) }, /寫入閘門關閉/],
]) {
  test("Push cannot start and says why: " + name, async () => {
    const h = await harness(options);
    h.clickOp("REMOTE-PUSH");
    assert.equal(h.box.hidden, true);
    assert.notEqual(h.dialog.open, true);
    assert.equal(h.line.hidden, false, "the reason is visible");
    assert.equal(h.line.classList.contains("error"), true);
    assert.match(h.line.textContent, pattern);
    assert.match(h.line.textContent, /本機未變動/);
    assert.deepEqual(h.writes(), []);
  });
}

test("a refused push shows Git's reason and says local state is kept", async () => {
  const h = await harness({ pushResult: { ok: false, op: "push", message: "rejected (fetch first)", local_preserved: true } });
  h.clickOp("REMOTE-PUSH");
  await h.api.confirmGitApprove();
  assert.equal(h.line.hidden, false);
  assert.equal(h.line.classList.contains("error"), true);
  assert.match(h.line.textContent, /push 失敗：rejected \(fetch first\).*本機保留/);
  assert.equal(h.writes().length, 1, "no follow-up write");
});

test("an IPC error is shown as well", async () => {
  const h = await harness({ pushThrows: "host unavailable" });
  h.clickOp("REMOTE-PUSH");
  await h.api.confirmGitApprove();
  assert.equal(h.line.hidden, false);
  assert.match(h.line.textContent, /host unavailable.*本機保留/);
});

test("while pushing, the box is closed so that a late reject cannot claim nothing happened", async () => {
  let hiddenDuringPush = null;
  const h = await harness({ onPush: (s) => { hiddenDuringPush = s.document.getElementById("git-approve").hidden; } });
  h.clickOp("REMOTE-PUSH");
  await h.api.confirmGitApprove();
  assert.equal(hiddenDuringPush, true);
});

test("browser mode without IPC keeps its simulated dialog", async () => {
  const h = await harness({ browser: true });
  h.clickOp("REMOTE-PUSH");
  assert.equal(h.dialog.open, true);
  assert.equal(h.box.hidden, true);
});

test("fields that do not belong to Push are really hidden in the approval box", () => {
  // .git-approve-field sets display:flex, which beats the browser default for [hidden].
  assert.match(read("styles.css"), /\.git-approve-field\[hidden\]\s*\{\s*display:\s*none/);
});

// PD-GIT-PUSH-GUARD-01
test("Push needs a branch: an emptied field is explained and nothing is pushed", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  assert.match(h.get("#git-approve-refspec-wrap").querySelector("span").textContent, /必填/);
  h.get("#git-approve-refspec").value = "  ";
  await h.api.confirmGitApprove();
  assert.deepEqual(h.writes(), []);
  assert.equal(h.box.hidden, false, "the user can still fill it in");
  assert.equal(h.line.hidden, false);
  assert.match(h.line.textContent, /Refspec 不可空白/);
});

test("Push opened without a branch does not reuse an earlier value", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  h.api.cancelGitApprove();
  h.api.showGitApprove("push");
  assert.equal(h.get("#git-approve-refspec").value, "");
});

test("Set Upstream labels its fields itself and does not show the last Push", async () => {
  const h = await harness();
  h.clickOp("REMOTE-PUSH");
  h.get("#git-approve-remote").value = "typed-before";
  h.api.cancelGitApprove();
  h.api.showGitApprove("set-upstream", { branch: "topic", remote: "fork", name: "release" });
  const field = h.get("#git-approve-refspec");
  assert.equal(h.get("#git-approve-branch").value, "topic");
  assert.equal(h.get("#git-approve-remote").value, "fork");
  assert.equal(h.get("#git-approve-refspec-wrap").querySelector("span").textContent, "遠端分支");
  assert.equal(field.value, "release");
  assert.equal(field.getAttribute("aria-label"), "Remote branch");
  h.api.cancelGitApprove();
  h.clickOp("REMOTE-PUSH");
  assert.equal(field.value, "feature/demo");
  assert.equal(field.getAttribute("aria-label"), "Push refspec");
});
