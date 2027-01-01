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
  content_hash: "h1",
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
  h.host.diff = () => ({ ...DIFF, content_hash: "h2" });
  h.host.write = () => ({ ok: false, message: "檔案在顯示之後已變更" });
  h.click("HUNK-STAGE", { hunk: "1" });
  await h.approve();
  assert.deepEqual(h.saves, [{
    command: "git_write_stage_hunk", repo: REPO, path: "a.txt", patch: "patch 2\r\n", contentHash: "h1", approved: true,
  }]);
  assert.match(h.line(), /檔案在顯示之後已變更/);
  // After the refresh the new version is shown.
  await settle();
  h.host.write = () => ({ ok: true, message: "ok" });
  h.click("HUNK-STAGE", { hunk: "0" });
  await h.approve();
  assert.deepEqual([h.saves[1].patch, h.saves[1].contentHash], ["patch 1", "h2"]);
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
