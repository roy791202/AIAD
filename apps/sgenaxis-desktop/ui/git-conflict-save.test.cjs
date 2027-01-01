"use strict";
// PD-GIT-CONFLICT-SAVE-01 — a conflict result and .gitignore are saved over the version the
// user has seen. The real git-ux-mock.js and the real Git section of app.js run in one vm with
// a fake document and a fake host. No Git process and no file is involved here.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, name), "utf8");
const MOCK = read("git-ux-mock.js");
const APP = read("app.js").replace(/\r\n/g, "\n");

function slice(startMarker, endMarker) {
  const start = APP.indexOf(startMarker);
  const end = APP.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, startMarker);
  return APP.slice(start, end);
}
const GIT_SRC = slice("  let selectedGitPath = null;", "  function bootSettingsUxMockIfPresent(") +
  slice("  async function cmdGitRefresh(", "  /**\n   * PD-WIRE-BOOT-01");

const REPO = "C:/work/demo";
const conflicted = (extra) => ({
  path: "src/a.ts", code: "UU", kind: "雙方皆修改", ours: "ours\n", theirs: "theirs\n",
  digest: "d1", note: "", ...extra,
});
const summary = ({ files = [conflicted()], settings = {} } = {}) => ({
  status: "ok", repo: REPO, branch: "main", entries: [], entry_count: 0, recent_commits: [],
  diff_text: "", branches: [], tags: [], stashes: [], remotes: [], writes_enabled: true,
  conflict: { active: files.length > 0, kind: "Merge", source: "other", target: "main", files },
  settings: { author: "", email: "", ignore: "one/\n", ignore_digest: "i1", ignore_note: "", ...settings },
});

function element(id) {
  const kids = new Map();
  const attrs = new Map();
  return {
    id, innerHTML: "", textContent: "", value: "", hidden: false, disabled: false, checked: false,
    title: "", className: "", dataset: {}, style: {}, children: [],
    classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
    addEventListener() {}, focus() {}, close() {}, showModal() {},
    setAttribute: (k, v) => attrs.set(k, v), getAttribute: (k) => attrs.get(k) ?? null,
    hasAttribute: (k) => attrs.has(k), appendChild() {}, querySelectorAll: () => [],
    querySelector(sel) { if (!kids.has(sel)) kids.set(sel, element(sel)); return kids.get(sel); },
  };
}

/** `host.dto` is what the summary gives; `write` answers a save. */
async function harness({ dto = summary(), write = () => ({ ok: true, message: "ok" }), answers = [], clipboard } = {}) {
  const nodes = new Map();
  const get = (sel) => { if (!nodes.has(sel)) nodes.set(sel, element(sel)); return nodes.get(sel); };
  const listeners = { click: [], input: [] };
  const document = {
    querySelector: get, getElementById: (id) => get("#" + id), querySelectorAll: () => [],
    createElement: element, activeElement: null,
    addEventListener: (type, fn) => listeners[type]?.push(fn),
  };
  get("#git-ux-root").querySelector = get;
  get("#panel-git").querySelector = () => null;
  get("#git-approve").hidden = true;
  const host = { dto, write };
  const saves = [];
  const questions = [];
  const copied = [];
  const sandbox = {
    navigator: { clipboard: { writeText: async (text) => { clipboard?.(); copied.push(text); } } },
    document, console, setTimeout, clearTimeout,
    cachedProjectRoot: REPO,
    invoke: async (command, payload) => {
      if (command === "git_workbench_summary") return host.dto;
      if (command === "git_workbench_diff") return { diff_text: "" };
      assert.match(command, /^git_write_(conflict_save|ignore)$/);
      saves.push({ command, ...payload.args });
      return host.write(payload.args, saves.length);
    },
    UnsavedChanges: { choose: async (spec) => { questions.push(spec); return answers.shift()?.(host) ?? "cancel"; } },
    toast() {}, setStatus() {}, refreshProjectBinding: async () => {},
    isForbiddenDemoRoot: () => false, escapeHtml: String, cmdGitDiff() {}, gitIndexCommitRootSync: null,
  };
  sandbox.window = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(MOCK, sandbox, { filename: "git-ux-mock.js" });
  vm.runInContext(
    GIT_SRC + "\nmountGitIndexCommitUi = () => ({ syncProjectRoot() {} });" +
      "\nthis.api = { wireGitIndexCommitUi, cmdGitRefresh, confirmGitApprove };",
    sandbox, { filename: "app.js#git" }
  );
  sandbox.api.wireGitIndexCommitUi();
  await sandbox.api.cmdGitRefresh();
  const view = () => get("#git-ux-view").innerHTML;
  const click = (op, dataset = {}) => {
    const target = element(op);
    target.dataset = { op, ...dataset };
    target.closest = (sel) => (sel === "#git-ux-op-dialog" ? null : target);
    listeners.click.forEach((fn) => fn({ target }));
  };
  return {
    get, view, click, saves, questions, host, copied,
    state: () => sandbox.EluSlotGitUxMock.getState(),
    refresh: sandbox.api.cmdGitRefresh,
    type: (id, value) => {
      const target = get("#" + id);
      target.id = id;
      target.value = value;
      target.closest = () => target;
      listeners.input.forEach((fn) => fn({ target }));
    },
    /** The approval box is open; the user agrees. */
    approve: async () => {
      assert.equal(get("#git-approve").hidden, false, "the approval box is open");
      await sandbox.api.confirmGitApprove();
    },
    line: () => { const line = get("#git-status-line"); return line.hidden ? "" : line.textContent; },
    button: (op, value) => {
      const all = view().match(new RegExp(`<button[^>]*data-op="${op}"[^>]*>`, "g")) || [];
      const found = all.filter((b) => !value || b.includes(`data-value="${value}"`));
      assert.equal(found.length, 1, op);
      return { disabled: /\sdisabled/.test(found[0]) };
    },
    /** What the browser puts into a textarea: one newline after the tag is not part of it. */
    textarea: (id) => {
      const found = view().match(new RegExp(`<textarea id="${id}"([^>]*)>([^<]*)</textarea>`));
      assert.ok(found, id);
      return { readonly: /\sreadonly/.test(found[1]), value: found[2].replace(/^\n/, "") };
    },
  };
}
const CHANGED = (what) => ({ ok: false, message: what + " 沒有寫入：檔案已變更。" });

async function conflicts(options) {
  const h = await harness(options);
  h.click("CONFLICT-LIST");
  await new Promise(setImmediate);
  return h;
}
async function settings(options) {
  const h = await harness(options);
  h.click("SETTINGS-IDENTITY", { view: "settings" });
  return h;
}

test("a result is saved with the version it began with", async () => {
  const h = await conflicts();
  h.type("git-ux-result", "done\n");
  h.click("CONFLICT-SAVE");
  h.host.write = () => {
    assert.match(h.line(), /正在儲存 src\/a\.ts/);
    return { ok: true, message: "已儲存並暫存 src/a.ts；原檔備份：C:/copy.1" };
  };
  h.host.dto = summary({ files: [] });
  await h.approve();
  assert.deepEqual(h.saves, [{
    command: "git_write_conflict_save", repo: REPO, path: "src/a.ts", contents: "done\n",
    expected_digest: "d1", approved: true,
  }]);
  assert.equal(h.questions.length, 0);
  assert.match(h.line(), /原檔備份：C:\/copy\.1/);
});

test("the button for a manual result reads the editor", async () => {
  const h = await conflicts();
  h.get("#git-ux-result").value = "typed\n";
  h.click("CONFLICT-EDIT", { value: "manual" });
  assert.equal(h.textarea("git-ux-result").value, "typed\n");
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.equal(h.saves[0].contents, "typed\n");
});

test("an emptied result is empty, and without an edit there is no text", async () => {
  const h = await conflicts();
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.equal(h.saves[0].contents, null);
  h.type("git-ux-result", "");
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.equal(h.saves[1].contents, "");
});

test("a changed file is only replaced after the question, with the new version", async () => {
  const change = (digest) => (host) => { host.dto = summary({ files: [conflicted({ digest })] }); };
  const write = (args) => (args.expected_digest === "d3" ? { ok: true, message: "ok" } : CHANGED("src/a.ts"));
  const yes = (next) => (host) => { next?.(host); return "overwrite"; };
  // While the user reads the first question the file changes once more.
  const h = await conflicts({ write, answers: [yes(change("d3")), yes()] });
  change("d2")(h.host);
  h.type("git-ux-result", "mine\n");
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.deepEqual(h.saves.map((s) => s.expected_digest), ["d1", "d2", "d3"]);
  assert.ok(h.saves.every((s) => s.contents === "mine\n"));
  assert.equal(h.questions.length, 2);
  assert.equal(h.questions[0].focus, "cancel");
  assert.deepEqual([...h.questions[0].items], ["src/a.ts"]);
});

test("the draft and its version stay after a cancel, a failure and a refresh", async () => {
  const h = await conflicts({ write: () => CHANGED("src/a.ts") });
  h.type("git-ux-result", "\nmine\n");
  h.click("CONFLICT-SAVE");
  h.host.dto = summary({ files: [conflicted({ path: "0.ts" }), conflicted({ digest: "d2" })] });
  await h.approve();
  assert.equal(h.saves.length, 1, "nothing is written after a cancel");
  assert.match(h.line(), /沒有寫入/);
  await h.refresh();
  assert.equal(h.textarea("git-ux-result").value, "\nmine\n");
  assert.equal(h.button("CONFLICT-SAVE").disabled, false);
  h.host.write = () => ({ ok: false, message: "其他原因" });
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.equal(h.saves[1].path, "src/a.ts");
  assert.equal(h.saves[1].expected_digest, "d1");
  assert.match(h.line(), /其他原因/);
  assert.equal(h.textarea("git-ux-result").value, "\nmine\n");

  h.host.dto = { ...summary(), repo: "C:/work/another" };
  await h.refresh();
  assert.equal(h.textarea("git-ux-result").value, "", "another project has no draft");
});

const lost = (h) => h.view().match(/<div class="card keptDraft">.*?<\/div><\/div>/gs) || [];

test("a draft stays when its file is no longer in conflict, until it is copied or discarded", async () => {
  const left = [[], [conflicted({ path: "b.ts" })]];
  for (const files of left) for (const how of ["copy", "discard"]) {
    const h = await conflicts({ write: () => ({ ok: false, message: "src/a.ts 目前不在衝突狀態。" }) });
    h.type("git-ux-result", "\nmine <1>\n");
    h.click("CONFLICT-SAVE");
    h.host.dto = summary({ files });
    await h.approve();
    assert.match(h.line(), /不在衝突狀態/);
    for (let n = 0; n < 2; n++) {
      assert.equal(lost(h).length, 1);
      assert.match(lost(h)[0], /src\/a\.ts/);
      assert.match(lost(h)[0], /已不在衝突狀態/);
      assert.deepEqual(h.textarea("git-ux-kept-0"), { readonly: true, value: "\nmine &lt;1&gt;\n" });
      await h.refresh();
    }
    // Only files that are in conflict now are counted or saved.
    assert.equal(h.state().unresolved, files.length);
    assert.equal(h.state().conflict?.files.length ?? 0, files.length);
    h.click("CONFLICT-EDIT", { value: how, index: "0" });
    await new Promise(setImmediate);
    assert.deepEqual(h.copied, how === "copy" ? ["\nmine <1>\n"] : []);
    await h.refresh();
    assert.equal(lost(h).length, 0);
  }
});

test("a draft that could not be copied stays", async () => {
  const h = await conflicts({ clipboard: () => { throw new Error("no"); } });
  h.type("git-ux-result", "mine\n");
  h.host.dto = summary({ files: [] });
  await h.refresh();
  h.click("CONFLICT-EDIT", { value: "copy", index: "0" });
  await new Promise(setImmediate);
  assert.equal(h.textarea("git-ux-kept-0").value, "mine\n");
});

test("every draft stays when files are switched, git cannot be read or a file turns uneditable", async () => {
  const two = (a, b) => summary({ files: [conflicted(a), conflicted({ path: "b.ts", digest: "b1", ...b })] });
  const h = await conflicts({ dto: two() });
  const both = async () => {
    for (const [file, text] of [["src/a.ts", "A\n"], ["b.ts", "B\n"]]) {
      h.click("CONFLICT-READ", { conflictPath: file });
      assert.equal(h.textarea("git-ux-result").value, text, file);
    }
    assert.equal(lost(h).length, 0);
  };
  h.type("git-ux-result", "A\n");
  h.click("CONFLICT-READ", { conflictPath: "b.ts" });
  h.type("git-ux-result", "B\n");
  await both();
  await h.refresh();
  await both();

  h.host.dto = { status: "not_run", message: "x" };
  await h.refresh();
  assert.equal(lost(h).length, 2);
  assert.match(lost(h)[0], /讀不到 Git 狀態/);
  h.host.dto = { ...two(), repo: "C:/work/another" };
  await h.refresh();
  assert.equal(lost(h).length, 0, "another project does not show them");
  assert.equal(h.textarea("git-ux-result").value, "");
  h.host.dto = two({ digest: "a9" });
  await h.refresh();
  await both();

  h.host.dto = two({ note: "這是二進位檔" });
  await h.refresh();
  assert.equal(lost(h).length, 1);
  assert.match(lost(h)[0], /不能在這裡編輯/);
  h.host.dto = two({ digest: "a9" });
  await h.refresh();
  await both();
  // The version that the draft began with.
  h.click("CONFLICT-READ", { conflictPath: "src/a.ts" });
  h.click("CONFLICT-SAVE");
  await h.approve();
  assert.equal(h.saves[0].expected_digest, "d1");
});

test("a saved draft is gone, one that was typed during the save is not", async () => {
  for (const typed of [null, "more\n"]) {
    const h = await conflicts();
    h.type("git-ux-result", "done\n");
    h.click("CONFLICT-SAVE");
    h.host.write = () => {
      if (typed) h.type("git-ux-result", typed);
      return { ok: true, message: "ok" };
    };
    h.host.dto = summary({ files: [] });
    await h.approve();
    assert.equal(lost(h).length, typed ? 1 : 0);
    if (typed) assert.equal(h.textarea("git-ux-kept-0").value, typed);
  }
});

test("after the question a file that cannot be replaced any more is left alone", async () => {
  for (const [files, reason] of [
    [[], /不在衝突狀態/],
    [[conflicted({ digest: "d2", note: "這是二進位檔" })], /二進位/],
  ]) {
    const h = await conflicts({ write: () => CHANGED("src/a.ts"), answers: [() => "overwrite"] });
    h.type("git-ux-result", "mine\n");
    h.click("CONFLICT-SAVE");
    h.host.dto = summary({ files });
    await h.approve();
    assert.equal(h.saves.length, 1);
    assert.match(h.line(), reason);
  }
});

test("a file that cannot be edited here shows why and offers no text to save", async () => {
  const note = "這是二進位檔，不能在這裡編輯。";
  const h = await conflicts({ dto: summary({ files: [conflicted({ note, ours: "(二進位內容)" })] }) });
  assert.ok(h.view().includes(note));
  assert.equal(h.textarea("git-ux-result").readonly, true);
  for (const [op, value] of [["CONFLICT-SAVE"], ["CONFLICT-EDIT", "ours"], ["CONFLICT-EDIT", "theirs"], ["CONFLICT-EDIT", "manual"]])
    assert.equal(h.button(op, value).disabled, true, value || op);
});

test("a side without the file cannot be taken as an empty text", async () => {
  for (const [code, ours, theirs] of [["UU", false, false], ["AA", false, false], ["DU", true, false],
    ["UD", false, true], ["AU", false, true], ["UA", true, false], ["DD", true, true]]) {
    const h = await conflicts({ dto: summary({ files: [conflicted({ code })] }) });
    assert.equal(h.button("CONFLICT-EDIT", "ours").disabled, ours, code);
    assert.equal(h.button("CONFLICT-EDIT", "theirs").disabled, theirs, code);
    assert.equal(h.button("CONFLICT-EDIT", "manual").disabled, false, code);
  }
});

test("the ignore list is saved with its version and asks when the file has changed", async () => {
  const write = (args) => (args.expected_digest === "i2" ? { ok: true, message: ".gitignore 已儲存；原檔備份：x" } : CHANGED(".gitignore"));
  for (const answer of ["cancel", "overwrite"]) {
    const h = await settings({ dto: summary({ settings: { ignore: "\none/\n" } }), write, answers: [() => answer] });
    assert.equal(h.textarea("git-ux-ignore").value, "\none/\n");
    h.host.dto = summary({ settings: { ignore: "other/\n", ignore_digest: "i2" } });
    h.get("#git-ux-ignore").value = "mine/\n";
    h.click("SETTINGS-IGNORE");
    await h.approve();
    const expected = { command: "git_write_ignore", repo: REPO, ignore: "mine/\n", expected_digest: "i1", approved: true };
    const again = { ...expected, expected_digest: "i2" };
    assert.deepEqual(h.saves, answer === "cancel" ? [expected] : [expected, again]);
    assert.deepEqual([...h.questions[0].items], [".gitignore"]);
    assert.match(h.line(), answer === "cancel" ? /沒有寫入/ : /原檔備份：x/);
  }
});

test("an ignore list that cannot be edited here shows why", async () => {
  const note = "檔案不是 UTF-8 文字，不能在這裡編輯。";
  const h = await settings({ dto: summary({ settings: { ignore: "", ignore_note: note } }) });
  assert.ok(h.view().includes(note));
  assert.equal(h.textarea("git-ux-ignore").readonly, true);
  assert.equal(h.button("SETTINGS-IGNORE").disabled, true);
});
