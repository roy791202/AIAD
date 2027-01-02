// PD-WINDOW-COMMANDS-01: Ctrl+S, Ctrl+O and Ctrl+N in the main window and in the windows
// "UI 編輯" and "UI 預覽".
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const APP = fs.readFileSync(path.join(__dirname, "app.js"), "utf8").replace(/\r\n/g, "\n");
const start = APP.indexOf('  document.addEventListener("keydown", function (ev) {\n    if (ev.key === "Escape")');
const end = APP.indexOf('  bootGitUxMockIfPresent("dirty");', start);
assert.ok(start >= 0 && end > start);

/** What one key does: the commands that run, and whether the browser does its own as well. */
function press(standalone, mode, key, held = { ctrlKey: true }) {
  const ran = [];
  let listener, own = true;
  vm.runInNewContext(APP.slice(start, end), {
    document: { addEventListener: (type, fn) => { assert.equal(type, "keydown"); listener = fn; } },
    isUiDesignStandalone: () => standalone,
    uidesignChromeMode: mode,
    pendingGitWrite: null,
    closeMenus() {},
    runCommand: (name) => ran.push(name),
  });
  listener({ key, ctrlKey: false, metaKey: false, shiftKey: false, ...held, preventDefault: () => { own = false; } });
  return { ran, own };
}

const KEYS = ["s", "S", "o", "O", "n", "N"];
const HELD = [{ ctrlKey: true }, { metaKey: true }];

test("the main window saves, opens and creates as before, whatever its design tab shows", () => {
  const commands = { s: "file.save", o: "file.open", n: "file.new" };
  for (const mode of ["designer", "viewer"]) for (const held of HELD) for (const key of KEYS) {
    assert.deepEqual(press(false, mode, key, held), { ran: [commands[key.toLowerCase()]], own: false });
  }
});

test("Ctrl+S saves the design in the editor", () => {
  for (const held of HELD) for (const key of ["s", "S"]) {
    assert.deepEqual(press(true, "designer", key, held), { ran: ["uidesign.save"], own: false });
  }
});

test("Ctrl+S does nothing in the viewer", () => {
  for (const held of HELD) for (const key of ["s", "S"]) {
    assert.deepEqual(press(true, "viewer", key, held), { ran: [], own: false });
  }
});

test("Ctrl+O and Ctrl+N do nothing in the editor and the viewer", () => {
  for (const mode of ["designer", "viewer"]) for (const held of HELD) for (const key of ["o", "O", "n", "N"]) {
    assert.deepEqual(press(true, mode, key, held), { ran: [], own: false });
  }
});

test("a letter without Ctrl stays a letter", () => {
  for (const standalone of [false, true]) for (const key of KEYS) {
    assert.deepEqual(press(standalone, "designer", key, {}), { ran: [], own: true });
  }
});
