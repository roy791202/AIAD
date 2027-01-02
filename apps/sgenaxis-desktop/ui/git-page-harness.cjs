"use strict";
// The real git-ux-mock.js and the real Git section of app.js run in one vm with a fake
// document and a fake host. No Git process and no file is involved here.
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
async function harness({ dto = summary(), diff, write = () => ({ ok: true, message: "ok" }), answers = [], clipboard } = {}) {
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
  const host = { dto, write, diff: () => ({ diff_text: "" }) };
  if (diff) host.diff = diff;
  const saves = [];
  const questions = [];
  const copied = [];
  const asked = [];
  const sandbox = {
    navigator: { clipboard: { writeText: async (text) => { clipboard?.(); copied.push(text); } } },
    document, console, setTimeout, clearTimeout,
    cachedProjectRoot: REPO,
    invoke: async (command, payload) => {
      if (command === "git_workbench_summary") { asked.push(payload.repo); return host.dto; }
      if (command === "git_workbench_diff") return host.diff(payload);
      assert.match(command, /^git_write_(conflict_save|ignore|stage_hunk|stage_file|unstage_file)$/);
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
    get, view, click, saves, questions, host, copied, asked,
    state: () => sandbox.EluSlotGitUxMock.getState(),
    refresh: sandbox.api.cmdGitRefresh,
    bind: (root) => { sandbox.cachedProjectRoot = root; },
    boot: () => sandbox.EluSlotGitUxMock.boot("dirty"),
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

module.exports = { REPO, conflicted, summary, harness };
