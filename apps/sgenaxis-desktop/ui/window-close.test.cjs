// PD-WINDOW-RELOAD-CLOSE-01: whatever happens in whatever order, a window is never closed without
// consent to everything unsaved in it, it can always be closed, and nobody is asked twice at once.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { traces } = require("./window-close-model.cjs");

test("the host that the tests of the page use is the one of the program", () => {
  const file = fs.readFileSync(path.join(__dirname, "window-close-traces.json"), "utf8");
  // After a change of both: node ui/window-close-model.cjs
  assert.deepEqual(JSON.parse(file), traces());
});

test("every order of events, in every window", async () => {
  const windows = [["main", false], ["main", true], ["ui-editor", true], ["ui-viewer", true]];
  const depth = Number(process.env.WINDOW_CLOSE_DEPTH) || 3;
  const found = await Promise.all(windows.map(async ([label, others]) => {
    const of = JSON.stringify({ label, others, depth });
    const { stdout } = await promisify(execFile)(process.execPath, [path.join(__dirname, "window-close-model.cjs"), of], { maxBuffer: 1e8 });
    return JSON.parse(stdout);
  }));
  assert.deepEqual(found.map((r) => r.bad), windows.map(() => []));
  for (const { runs } of found) assert.ok(runs > 1000, String(runs));
});
