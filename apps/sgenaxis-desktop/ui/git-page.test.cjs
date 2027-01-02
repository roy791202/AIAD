"use strict";
// PD-GIT-PAGE-BUTTONS-01 — the changed files as git reports them, and the buttons for one file
// and for one hunk.
const test = require("node:test");
const assert = require("node:assert/strict");
const { REPO, conflicted, summary, harness } = require("./git-page-harness.cjs");

const entry = (path, code, from = null, kind = "modified") => ({ path, kind, code, from });
const page = (entries, files = []) => ({ ...summary({ files }), entries, entry_count: entries.length });
const settle = () => new Promise(setImmediate);

/** The rows of a list: letter, name and the button that moves the file. */
function rows(h, area) {
  const [staged, dirty] = h.view().split("未暫存 <span");
  return [...(area === "staged" ? staged : dirty).matchAll(/<div class="file [^"]*"><span class="status"[^>]*>([^<]*)<\/span>(.*?)<\/div>/gs)]
    .map(([, letter, rest]) => ({
      letter,
      name: rest.match(/class="pick"[^>]*>([^<]*)</)[1],
      path: rest.match(/class="pick" data-path="([^"]*)"/)[1],
      op: rest.match(/data-op="(FILE-(?:UN)?STAGE)"/)[1],
    }));
}

test("staged, unstaged and partly staged files are in the lists where git has them", async () => {
  const h = await harness({ dto: page([
    entry("edit.txt", " M"), entry("staged.txt", "M "), entry("both.txt", "MM"),
    entry(" new 檔.txt", "A ", null, "added"), entry("twice.txt", "AM", null, "added"),
    entry("gone.txt", "D ", null, "deleted"), entry("removed.txt", " D", null, "deleted"),
    entry("新 名.txt", "R ", "舊 名.txt", "renamed"), entry("moved.txt", "RM", "old.txt", "renamed"),
    entry("中文 檔.txt", "??", null, "untracked"), entry("c.txt", "UU", null, "other"),
    ...["AA", "DD", "AU", "UA", "UD", "DU"].map((code) => entry(code + ".txt", code, null, "other")),
  ], [conflicted({ path: "c.txt" })]) });
  assert.deepEqual(rows(h, "staged").map((r) => [r.letter, r.name]), [
    ["M", "staged.txt"], ["M", "both.txt"], ["A", " new 檔.txt"], ["A", "twice.txt"],
    ["D", "gone.txt"], ["R", "舊 名.txt → 新 名.txt"], ["R", "old.txt → moved.txt"],
  ]);
  assert.deepEqual(rows(h, "dirty").map((r) => [r.letter, r.name]), [
    ["M", "edit.txt"], ["M", "both.txt"], ["M", "twice.txt"], ["D", "removed.txt"],
    ["M", "moved.txt"], ["?", "中文 檔.txt"],
  ]);
  assert.match(h.view(), /已暫存 <span class="count">7</);
  assert.match(h.view(), /未暫存 <span class="count">6</);
  assert.ok(rows(h, "staged").every((r) => r.op === "FILE-UNSTAGE"));
  assert.ok(rows(h, "dirty").every((r) => r.op === "FILE-STAGE"));
  assert.equal(rows(h, "staged")[5].path, "新 名.txt");
});

test("one file is unstaged or staged under its exact name, and the result is readable", async () => {
  for (const [op, command, code] of [["FILE-UNSTAGE", "git_write_unstage_file", "A "], ["FILE-STAGE", "git_write_stage_file", " M"]]) {
    for (const answer of [{ ok: true, message: "ok" }, { ok: false, message: "原因" }]) {
      const h = await harness({ dto: page([entry(" 新 檔.txt", code)]), write: () => answer });
      h.click(op, { path: " 新 檔.txt" });
      await h.approve();
      assert.deepEqual(h.saves, [{ command, repo: REPO, path: " 新 檔.txt", approved: true }]);
      assert.match(h.line(), answer.ok ? / 新 檔\.txt/ : /原因/);
    }
  }
});

const DIFF = {
  diff_text: "diff --git a/a.txt b/a.txt\n@@ -1 +1 @@\n-1\n+<b>\n@@ -9 +9 @@\n-x\n+y\r\n",
  content_hash: "h1", index_entry: "100644 e1",
  hunks: [
    { text: "@@ -1 +1 @@\n-1\n+<b>\n", patch: "patch 1" },
    { text: "@@ -9 +9 @@\n-x\n+y\r\n", patch: "patch 2\r\n" },
  ],
};
const hunkButtons = (h) => h.view().match(/<button[^>]*data-op="HUNK-STAGE"[^>]*>/g) || [];

test("each hunk has a button that stages it with the version that was shown", async () => {
  const asked = [];
  const h = await harness({
    dto: page([entry("a.txt", " M")]),
    diff: (args) => { asked.push(args.pathspec); return DIFF; },
  });
  await settle();
  assert.deepEqual(asked, ["a.txt"]);
  assert.equal(hunkButtons(h).length, 2);
  assert.ok(hunkButtons(h).every((b) => !/disabled/.test(b)));
  assert.ok(h.view().includes("+&lt;b&gt;"));
  // The file changes after it was shown: the host gets the old version and can refuse.
  h.host.diff = () => ({ ...DIFF, content_hash: "h2", index_entry: "100644 e2" });
  h.host.write = () => ({ ok: false, message: "檔案在顯示之後已變更" });
  h.click("HUNK-STAGE", { hunk: "1" });
  await h.approve();
  assert.deepEqual(h.saves, [{
    command: "git_write_stage_hunk", repo: REPO, path: "a.txt", patch: "patch 2\r\n", contentHash: "h1", indexEntry: "100644 e1",
    approved: true,
  }]);
  assert.match(h.line(), /檔案在顯示之後已變更/);
  // After the refresh the new version is shown.
  await settle();
  h.host.write = () => ({ ok: true, message: "ok" });
  h.click("HUNK-STAGE", { hunk: "0" });
  await h.approve();
  assert.deepEqual([h.saves[1].patch, h.saves[1].contentHash, h.saves[1].indexEntry], ["patch 1", "h2", "100644 e2"]);
  assert.match(h.line(), /已暫存區塊 a\.txt/);
});

test("without hunks that can be staged the page says so", async () => {
  const h = await harness({
    dto: page([entry("a.bin", " M")]),
    diff: () => ({ diff_text: "Binary files differ\n", content_hash: "h", hunks: [] }),
  });
  await settle();
  assert.equal(hunkButtons(h).length, 0);
  assert.match(h.view(), /Binary files differ/);
  assert.match(h.view(), /只能暫存整個檔案/);
});

test("a staged file shows no unstaged changes and no button that does nothing real", async () => {
  const h = await harness({ dto: page([entry("a.txt", "MM")]), diff: () => DIFF });
  await settle();
  h.click("FILE-SELECT", { path: "a.txt", area: "staged" });
  assert.equal(hunkButtons(h).length, 0);
  assert.ok(!h.view().includes("&lt;b&gt;"));
  assert.match(h.view(), /已暫存的差異目前不在這裡顯示/);
  assert.equal(h.button("HUNK-UNSTAGE").disabled, true);
  assert.ok(!/data-op="COMMIT-REVIEW"/.test(h.view()));
  assert.match(h.view(), /提交已暫存的 Index/);
  h.click("FILE-SELECT", { path: "a.txt", area: "dirty" });
  assert.equal(hunkButtons(h).length, 2);
});

test("discarding one draft leaves the others", async () => {
  for (const how of ["discard", "copy"]) {
    const files = ["a.ts", "b.ts", "c.ts"];
    const h = await harness({ dto: summary({ files: files.map((path) => conflicted({ path })) }) });
    h.click("CONFLICT-LIST");
    await settle();
    for (const path of files) {
      h.click("CONFLICT-READ", { conflictPath: path });
      h.type("git-ux-result", "draft of " + path);
    }
    h.host.dto = summary({ files: [] });
    await h.refresh();
    h.click("CONFLICT-EDIT", { value: how, index: "1" });
    await settle();
    await h.refresh();
    assert.deepEqual([...h.state().kept].map((d) => d.draft), ["draft of a.ts", "draft of c.ts"], how);
  }
});

test("a save clears the draft of its own project only", async () => {
  const h = await harness();
  const conflicts = (repo) => ({ ...summary(), repo });
  const draft = async (repo) => {
    h.host.dto = conflicts(repo);
    await h.refresh();
    h.click("CONFLICT-LIST");
    await settle();
    h.type("git-ux-result", "same\n");
  };
  await draft("C:/work/another");
  await draft(REPO);
  h.click("CONFLICT-SAVE");
  h.host.dto = { ...summary({ files: [] }), repo: REPO };
  await h.approve();
  assert.equal(h.saves[0].contents, "same\n");
  assert.deepEqual([...h.state().kept].map((d) => [d.repo, d.draft]), [["C:/work/another", "same\n"]]);
  h.host.dto = conflicts("C:/work/another");
  await h.refresh();
  assert.equal(h.textarea("git-ux-result").value, "same\n");
});

test("a file that moved to the other list stays selected there", async () => {
  const h = await harness({ dto: page([entry("a.txt", " M"), entry("b.txt", " M")]), diff: () => DIFF });
  h.click("FILE-SELECT", { path: "b.txt", area: "dirty" });
  h.host.dto = page([entry("a.txt", " M"), entry("b.txt", "M ")]);
  await h.refresh();
  assert.equal(h.state().selected, "b.txt");
  assert.equal(h.state().area, "staged");
  h.host.dto = page([entry("a.txt", " M"), entry("b.txt", "MM")]);
  await h.refresh();
  assert.equal(h.state().area, "staged");
  h.host.dto = page([entry("a.txt", " M"), entry("b.txt", " M")]);
  await h.refresh();
  assert.equal(h.state().area, "dirty");
});

test("no hunk can be staged while a conflict is open", async () => {
  for (const files of [[], [conflicted({ path: "c.txt" })]]) {
    const h = await harness({ dto: page([entry("a.txt", " M")], files), diff: () => DIFF });
    await settle();
    assert.equal(hunkButtons(h).length, 2);
    assert.ok(hunkButtons(h).every((b) => /\sdisabled/.test(b) === files.length > 0));
  }
});

test("a call that fails as a whole is readable too", async () => {
  for (const [op, data] of [["FILE-STAGE", { path: "a.txt" }], ["FILE-UNSTAGE", { path: "a.txt" }], ["HUNK-STAGE", { hunk: "0" }]]) {
    const h = await harness({
      dto: page([entry("a.txt", "MM")]), diff: () => DIFF, write: () => { throw new Error("沒有權限"); },
    });
    await settle();
    h.click("FILE-SELECT", { path: "a.txt", area: "dirty" });
    h.click(op, data);
    await h.approve();
    assert.match(h.line(), /沒有權限/, op);
  }
});

test("a diff that arrives after a refresh is not shown as the new one", async () => {
  const waiting = [];
  const h = await harness({
    dto: page([entry("a.txt", " M")]), diff: () => new Promise((done) => waiting.push(done)),
  });
  await h.refresh();
  waiting[1]({ ...DIFF, content_hash: "new" });
  await settle();
  waiting[0]({ ...DIFF, content_hash: "old" });
  await settle();
  h.click("HUNK-STAGE", { hunk: "0" });
  await h.approve();
  assert.equal(h.saves[0].contentHash, "new");
});

test("the line at the bottom says whether git is real here", async () => {
  const html = require("node:fs").readFileSync(require("node:path").join(__dirname, "index.html"), "utf8");
  assert.match(html, /id="git-ux-adapter"/);
  const h = await harness();
  const line = () => h.get("#git-ux-adapter").textContent;
  assert.ok(line() && !/假資料|不執行 Git/.test(line()), line());
  h.boot();
  assert.match(line(), /假資料 Adapter · 不執行 Git/);
});

const ignored = (repo, ignore, digest, note = "") =>
  ({ ...summary({ files: [], settings: { ignore, ignore_digest: digest, ignore_note: note } }), repo });
const ignoreText = (h) => h.textarea("git-ux-ignore").value;
async function ignorePage(options) {
  const h = await harness({ dto: ignored(REPO, "one/\n", "i1"), ...options });
  h.click("SETTINGS-VIEW", { view: "settings" });
  return h;
}

test("an unsaved ignore list stays over a refresh, other pages and other projects", async () => {
  const h = await ignorePage();
  assert.ok(!/草稿|尚未儲存/.test(h.view()));
  h.type("git-ux-ignore", "one/\ntwo/\n");
  h.host.dto = ignored(REPO, "other/\n", "i2");
  await h.refresh();
  assert.equal(ignoreText(h), "one/\ntwo/\n");
  assert.match(h.view(), /尚未儲存/);
  h.type("git-ux-ignore", "one/\ntwo/\nthree/\n");
  h.type("git-ux-ignore", "one/\ntwo/\n");
  h.click("CHANGES", { view: "changes" });
  h.click("SETTINGS", { view: "settings" });
  assert.equal(ignoreText(h), "one/\ntwo/\n");

  h.host.dto = ignored("C:/work/second", "second/\n", "s1");
  await h.refresh();
  assert.equal(ignoreText(h), "second/\n");
  h.type("git-ux-ignore", "second draft\n");
  // Git cannot be read for a moment.
  h.host.dto = { status: "not_run" };
  await h.refresh();
  h.host.dto = ignored(REPO, "other/\n", "i2");
  await h.refresh();
  assert.equal(ignoreText(h), "one/\ntwo/\n");
  // It is saved over the version it began with, so the change in between is noticed.
  h.get("#git-ux-ignore").value = ignoreText(h); // as the browser does
  h.click("SETTINGS-IGNORE");
  await h.approve();
  assert.deepEqual([h.saves[0].ignore, h.saves[0].expected_digest], ["one/\ntwo/\n", "i1"]);
  assert.equal(ignoreText(h), "other/\n");
  h.host.dto = ignored("C:/work/second", "second/\n", "s1");
  await h.refresh();
  assert.equal(ignoreText(h), "second draft\n");
});

test("a project that git cannot read does not show the draft of another one", async () => {
  const h = await ignorePage();
  h.type("git-ux-ignore", "mine/\n");
  const unread = { status: "not_run" };
  h.host.dto = unread;
  await h.refresh();
  assert.equal(h.textarea("git-ux-ignore").readonly, true);
  assert.equal(h.textarea("git-ux-ignore-kept").value, "mine/\n", "still the same project");
  h.bind("C:/work/empty");
  await h.refresh();
  assert.equal(h.get("#git-ux-path").textContent, "C:/work/empty");
  assert.ok(!h.view().includes("mine/"));
  assert.match(h.view(), /讀不到 Git 狀態/);
  assert.equal(h.button("SETTINGS-IGNORE").disabled, true);
  h.bind(REPO);
  h.host.dto = ignored(REPO, "one/\n", "i1");
  await h.refresh();
  assert.equal(ignoreText(h), "mine/\n");
});

test("after a project change the page is about the new project, and an open approval about its own", async () => {
  const h = await ignorePage();
  h.type("git-ux-ignore", "mine/\n");
  h.get("#git-ux-ignore").value = "mine/\n";
  h.click("SETTINGS-IGNORE");
  const second = "C:/work/second";
  h.bind(second);
  h.host.dto = ignored(second, "second/\n", "s1");
  await h.refresh();
  assert.equal(h.asked.at(-1), second);
  await h.approve();
  assert.deepEqual([h.saves[0].repo, h.saves[0].expected_digest], [REPO, "i1"]);
  assert.equal(ignoreText(h), "second/\n");
  assert.ok(!/尚未儲存/.test(h.view()));
  h.bind(REPO);
  h.host.dto = ignored(REPO, "mine/\n", "i2");
  await h.refresh();
  assert.ok(!/尚未儲存/.test(h.view()), "the draft was saved");
});

test("while typing the page says that the ignore list is not saved", async () => {
  const h = await ignorePage();
  const line = () => h.get("#git-ux-ignore-state").textContent, discard = h.get("#git-ux-ignore-discard");
  h.type("git-ux-ignore", "x");
  assert.match(line(), /尚未儲存/);
  assert.equal(discard.hidden, false);
  h.type("git-ux-ignore", "one/\n");
  assert.equal(line(), "");
  assert.equal(discard.hidden, true);
});

test("an ignore list draft goes when it is saved, discarded or the stored text again", async () => {
  for (const [stored, back] of [["one/\n", "one/\n"], ["one/\r\ntwo/\r\n", "one/\ntwo/\n"]]) {
    const h = await ignorePage({ dto: ignored(REPO, stored, "i1") });
    h.type("git-ux-ignore", "x");
    h.type("git-ux-ignore", back);
    h.host.dto = ignored(REPO, "new/\n", "i2");
    await h.refresh();
    assert.equal(ignoreText(h), "new/\n");
  }
  const h = await ignorePage();
  h.type("git-ux-ignore", "");
  await h.refresh();
  assert.equal(ignoreText(h), "", "an emptied list is an edit too");
  h.click("SETTINGS-IGNORE", { value: "discard" });
  assert.equal(h.saves.length, 0);
  assert.equal(ignoreText(h), "one/\n");
  assert.ok(!/尚未儲存/.test(h.view()));
});

test("a failed save of the ignore list keeps the text that was to be saved", async () => {
  const h = await ignorePage({ write: () => ({ ok: false, message: "檔案被鎖定" }) });
  h.type("git-ux-ignore", "mine/\n");
  h.click("SETTINGS-IGNORE");
  h.get("#git-approve-ignore").value = "mine/\nmore/\n";
  await h.approve();
  assert.match(h.line(), /檔案被鎖定/);
  await h.refresh();
  assert.equal(ignoreText(h), "mine/\nmore/\n");
  // What is typed during a save is not part of it.
  h.host.write = () => { h.type("git-ux-ignore", "later/\n"); return { ok: true, message: "ok" }; };
  h.click("SETTINGS-IGNORE");
  await h.approve();
  assert.equal(ignoreText(h), "later/\n");
});

test("an ignore list draft can be copied when the file cannot be edited any more", async () => {
  const h = await ignorePage();
  h.type("git-ux-ignore", "mine/\n");
  h.host.dto = ignored(REPO, "", "i2", "檔案不是 UTF-8 文字，不能在這裡編輯。");
  await h.refresh();
  assert.equal(h.textarea("git-ux-ignore").readonly, true);
  assert.equal(h.textarea("git-ux-ignore-kept").value, "mine/\n");
  h.click("SETTINGS-IGNORE", { value: "copy" });
  await settle();
  assert.deepEqual(h.copied, ["mine/\n"]);
  assert.ok(!/git-ux-ignore-kept/.test(h.view()));
});

test("the approval box names the project that it is for", async () => {
  const h = await ignorePage();
  h.type("git-ux-ignore", "mine/\n");
  h.click("SETTINGS-IGNORE");
  const box = h.get("#git-approve-project");
  assert.equal(box.textContent, "專案：" + REPO);
  // Another project is opened while the box is there.
  h.bind("C:/work/other");
  h.host.dto = ignored("C:/work/other", "two/\n", "i9");
  await h.refresh();
  assert.equal(box.textContent, "專案：" + REPO);
  await h.approve();
  assert.equal(h.saves[0].repo, REPO);
  assert.match(require("node:fs").readFileSync(require("node:path").join(__dirname, "index.html"), "utf8"),
    /id="git-approve-project"/);
});
