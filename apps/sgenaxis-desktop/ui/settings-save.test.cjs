"use strict";
// PD-SETTINGS-SAVE-01 — the settings page and the menu item「儲存設定」keep what the user saved.
// The real settings-ux-mock.js and the real settings part of app.js run together in one vm,
// with a fake document and a fake host that stores its settings like the real one.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, name), "utf8").replace(/\r\n/g, "\n");
const PAGE = read("settings-ux-mock.js");
const APP = read("app.js");
function slice(from, to) {
  const start = APP.indexOf(from);
  assert.ok(start >= 0, "app.js: missing " + from);
  const end = APP.indexOf(to, start);
  assert.ok(end > start, "app.js: missing " + to);
  return APP.slice(start, end);
}
const APP_PART = [
  slice("  async function cmdFileSave() {", "  /**\n   * PD-REMAIN-FILE-QUIT-01"),
  slice("  async function bindPickedProjectRoot(", "  /** Require bound settings.project_root"),
  slice("  function bootSettingsUxMockIfPresent()", "  async function cmdGitRefresh()"),
  slice("  function setSettingsStatus(", "  async function cmdRevokeLive()"),
  slice("  function runCommand(", '  document.querySelectorAll(".menu-wrap")'),
  "function wireCommands() {\n" + slice('  document.querySelectorAll("[data-cmd]")', "  // Empty-state / cross-panel buttons") + "\n}",
].join("\n");

const NOTICE = /<div id="start-notice"[^>]*>[\s\S]*?<\/div>/.exec(read("index.html"))[0];
const ROOT = "#settings-ux-root";
const KEY = "EluSlot.Settings.DesktopMock.v1";
const EXAMPLE_ROOT = "D:/Projects/EluSlot";
const EXAMPLE_BOARD = "PROJECT-BOARD.xml";

// The commands the main window may call, from the real permission files (read only). A command that is
// registered but not permitted fails in the program, so it fails here too.
const TAURI = path.join(__dirname, "..", "src-tauri");
function permittedCommands() {
  const commands = new Map(), sets = new Map();
  const list = (body, key) => {
    const m = new RegExp("^" + key.replace(".", "\\.") + "\\s*=\\s*\\[([\\s\\S]*?)\\]", "m").exec(body);
    return m ? [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]) : [];
  };
  for (const file of fs.readdirSync(path.join(TAURI, "permissions")).filter((f) => f.endsWith(".toml"))) {
    const text = fs.readFileSync(path.join(TAURI, "permissions", file), "utf8").replace(/^\s*#.*$/gm, "");
    for (const part of text.split(/^(?=\[\[)/m)) {
      const id = /^identifier\s*=\s*"([^"]+)"/m.exec(part);
      if (id && part.startsWith("[[permission]]")) commands.set(id[1], list(part, "commands.allow"));
      if (id && part.startsWith("[[set]]")) sets.set(id[1], list(part, "permissions"));
    }
  }
  const resolve = (id) => (sets.has(id) ? sets.get(id).flatMap(resolve) : commands.get(id) || []);
  const files = fs.readdirSync(path.join(TAURI, "capabilities")).filter((f) => f.endsWith(".json"));
  return new Set(files.map((f) => JSON.parse(fs.readFileSync(path.join(TAURI, "capabilities", f), "utf8")))
    .filter((c) => c.windows.includes("main")).flatMap((c) => c.permissions.flatMap(resolve)));
}
const PERMITTED = permittedCommands();

const plain = (value) => JSON.parse(JSON.stringify(value));
function hostSettings(extra) {
  return Object.assign(
    {
      version: 4, ui_theme: "system", locale: "en", project_root: "C:/work/real", board_path: "docs/my-board.json",
      agent_active: false, run_mode: "dry-run",
      agent_cli: { selected: "codex", claude_path: "C:/tools/claude.exe", cursor_agent_path: "C:/tools/cursor.exe",
        codex_path: "C:/tools/codex.exe", antigravity_path: "C:/tools/anti.exe" },
      agent_mcp: { transport: "stdio", server_name: "team", endpoint: "team-mcp", approved_tools: ["read"], has_secret: true },
    },
    extra
  );
}

/** One program run. `disk` holds what is left when the program ends. */
function start(disk, options) {
  const opts = Object.assign({}, options);
  const nodes = new Map();
  const listeners = {};
  const calls = [];
  const bound = [];
  const panels = [];
  const node = (id) => {
    if (!nodes.has(id)) {
      const attrs = {};
      nodes.set(id, {
        id, value: "", textContent: "", innerHTML: "", hidden: false, disabled: false, checked: false, open: false,
        className: "", dataset: {}, style: { setProperty() {} }, isConnected: true,
        classList: { add() {}, remove() {}, toggle() {} },
        setAttribute: (k, v) => { attrs[k] = v; }, getAttribute: (k) => attrs[k] ?? null,
        addEventListener() {}, focus() {}, close() { this.open = false; }, showModal() { this.open = true; },
      });
    }
    return nodes.get(id);
  };
  const root = node("settings-ux-root");
  root.querySelector = (sel) => (sel.startsWith("#") ? node(sel.slice(1)) : null);
  root.querySelectorAll = () => [];
  // The buttons of the notice, as they are in the page.
  const buttons = [...NOTICE.matchAll(/data-cmd="([^"]+)"/g)].map(([, cmd]) => {
    const on = [];
    return { cmd, getAttribute: (k) => (k === "data-cmd" ? cmd : null), addEventListener: (type, fn) => on.push([type, fn]),
      click: () => on.forEach(([type, fn]) => type === "click" && fn({ stopPropagation() {} })) };
  });
  const document = {
    documentElement: node("html"), activeElement: null,
    getElementById: node,
    querySelector: (sel) => (sel.startsWith("#") ? node(sel.slice(1)) : null),
    querySelectorAll: (sel) => (sel === "[data-cmd]" ? buttons : []),
    addEventListener: (type, fn) => (listeners[type] = listeners[type] || []).push(fn),
  };
  const invoke = async (command, args) => {
    calls.push({ command, args: plain(args || {}) });
    if (!PERMITTED.has(command)) throw command + " not allowed. Command not found";
    const failure = opts.fail && opts.fail(command, args);
    if (failure) throw failure;
    const s = disk.host;
    if (command === "host_get_settings") return plain(s);
    if (command === "host_set_settings" || command === "file_save") {
      if (args.uiTheme != null) s.ui_theme = args.uiTheme;
      if (args.locale != null) s.locale = args.locale;
      if (args.boardPath != null) s.board_path = args.boardPath;
      if (args.projectRoot != null) s.project_root = args.projectRoot;
      if (args.projectRoot && s.board_path === EXAMPLE_BOARD && !opts.exampleExists) s.board_path = "";
      return command === "file_save"
        ? { status: "ok", board_write_back: false, persisted_kind: "host-settings", settings: plain(s) }
        : plain(s);
    }
    if (command === "host_set_agent_settings") {
      const a = args.args;
      s.agent_cli = { selected: a.selected, claude_path: a.claude_path, cursor_agent_path: a.cursor_agent_path,
        codex_path: a.codex_path, antigravity_path: a.antigravity_path };
      s.agent_mcp = { transport: a.transport, server_name: a.server_name, endpoint: a.endpoint,
        approved_tools: plain(a.approved_tools), has_secret: a.secret_token == null ? s.agent_mcp.has_secret : !!a.secret_token };
      s.agent_active = a.activate;
      s.run_mode = a.activate ? "live" : "dry-run";
      return plain(s);
    }
    throw new Error("unexpected command " + command);
  };
  const toasts = [];
  const sandbox = {
    document, console, setTimeout: () => 0, clearTimeout() {}, invoke: opts.browser ? null : invoke,
    localStorage: {
      getItem: (k) => disk.local[k] ?? null,
      setItem: (k, v) => { if (opts.localFails && opts.localFails()) throw new Error("no space"); disk.local[k] = String(v); },
    },
    toast: (text) => toasts.push(text), setStatus() {}, updateToolbarBinding() {},
    isForbiddenDemoRoot: (r) => r === "/demo/root", sceneDirty: false,
    confirmLeaveSceneIfDirty: async () => "ok", wireBootLoadProjections: async () => {},
    onProjectBound: async (r) => { bound.push(r); },
    documentIdentityController: { invalidate() {} }, unboundProjectMessage: () => "",
    closeMenus() {}, showPanel: (id) => panels.push(id),
    cachedProjectRoot: "", selectedTaskId: null, sessionTags: new Map(), cachedBoardPath: "", cachedAgentActive: false,
  };
  sandbox.window = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(PAGE, sandbox, { filename: "settings-ux-mock.js" });
  vm.runInContext(APP_PART, sandbox, { filename: "app.js#settings" });
  // As app.js does: the page is prepared when the program starts.
  sandbox.bootSettingsUxMockIfPresent();
  sandbox.wireCommands();

  const settle = async () => { for (let i = 0; i < 20; i++) await new Promise(setImmediate); };
  const target = (dataset, extra) => {
    const el = Object.assign({ dataset, tagName: "INPUT", type: "text", hasAttribute: (n) => n in (extra || {}) }, extra);
    el.closest = (sel) => (sel === "button" || sel === ROOT ? el : null);
    return el;
  };
  const fire = (type, el) => (listeners[type] || []).forEach((fn) => fn({ target: el }));
  return {
    press: (cmd) => buttons.find((b) => b.cmd === cmd).click(),
    panels, disk, calls, bound, toasts, node, settle, sandbox,
    content: () => node("settings-ux-content").innerHTML,
    messages: () => [...toasts, node("settings-ux-toast").textContent, node("settings-ux-dialog-title").textContent,
      node("settings-ux-dialog-body").innerHTML].join("\n"),
    /** Opens the settings page as the tab「Setting」does. */
    openPage: async () => { sandbox.bootSettingsUxMockIfPresent(); await sandbox.cmdLoadSettings(); await settle(); },
    category: (id) => fire("click", target({ category: id })),
    scope: (id) => fire("click", target({ scope: id })),
    type: (key, value) => fire("input", target({ key }, { value })),
    choose: (key, value) => fire("change", target({ key }, { value, tagName: "SELECT" })),
    toggle: (key) => fire("click", target({ key })),
    save: async () => { node("settings-ux-save").onclick({}); await settle(); },
    menuSave: async () => { await sandbox.cmdFileSave(); await settle(); },
    draft: () => plain(sandbox.EluSlotSettingsUxMock.getDraft()),
  };
}
const newDisk = (extra, local) => ({ host: hostSettings(extra), local: local || {} });
const writes = (h) => h.calls.filter((c) => c.command !== "host_get_settings");

test("the permission files are understood", () => {
  for (const c of ["host_get_settings", "host_set_settings", "host_set_agent_settings", "file_save"]) assert.ok(PERMITTED.has(c), c);
  assert.ok(!PERMITTED.has("no_such_command"));
});

test("the menu item keeps project and board after a category was opened", async () => {
  const h = start(newDisk());
  await h.openPage();
  for (const id of ["agent", "project", "general"]) {
    h.category(id);
    await h.settle();
  }
  await h.menuSave();
  assert.deepEqual(h.disk.host, hostSettings());
});

test("the menu item keeps project and board right after the program started", async () => {
  const h = start(newDisk());
  await h.settle();
  await h.menuSave();
  assert.deepEqual(h.disk.host, hostSettings());
  const unbound = start(newDisk({ project_root: "", board_path: "" }));
  await unbound.menuSave();
  assert.deepEqual(unbound.disk.host, hostSettings({ project_root: "", board_path: "" }));
});

test("the settings page shows the bound project and does not edit it", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.scope("project");
  h.category("project");
  assert.ok(h.content().includes("C:/work/real"), "the bound project is shown");
  assert.ok(h.content().includes("docs/my-board.json"), "the board of the host is shown");
  assert.ok(!h.content().includes(EXAMPLE_ROOT) && !h.content().includes(EXAMPLE_BOARD));
  assert.doesNotMatch(h.content(), /data-key="project\.(root|board)"/);
});

test("a changed language is in the host settings and is there after a restart", async () => {
  const h = start(newDisk());
  await h.openPage();
  assert.equal(h.draft().personal["ui.language"], "en", "the page shows the value of the host");
  h.choose("ui.language", "zh-TW");
  assert.deepEqual(writes(h), [], "nothing is written before the user saves");
  await h.save();
  assert.deepEqual(h.disk.host, hostSettings({ locale: "zh-TW" }), "only this field changes");
  assert.match(h.messages(), /已儲存 1 項/);

  const again = start(h.disk);
  await again.openPage();
  assert.equal(again.draft().personal["ui.language"], "zh-TW");
  assert.deepEqual(again.disk.host, hostSettings({ locale: "zh-TW" }));
});

test("a changed Claude path is in the host settings and is there after a restart", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.category("agent");
  assert.ok(h.content().includes("C:/tools/claude.exe"), "the page shows the path of the host");
  h.type("agent.claudePath", "C:/new/claude.exe");
  assert.deepEqual(writes(h), [], "nothing is written before the user saves");
  await h.save();
  const expected = hostSettings();
  expected.agent_cli.claude_path = "C:/new/claude.exe";
  assert.deepEqual(h.disk.host, expected, "only this field changes");
  assert.match(h.messages(), /已儲存/);

  const again = start(h.disk);
  await again.openPage();
  again.category("agent");
  assert.ok(again.content().includes("C:/new/claude.exe"));
  assert.deepEqual(again.disk.host, expected);
});

test("each agent field is saved alone", async () => {
  for (const [category, key, value, change] of [
    ["agent", "agent.cursorPath", "C:/new/x.exe", (s) => { s.agent_cli.cursor_agent_path = "C:/new/x.exe"; }],
    ["agent", "agent.codexPath", "C:/new/x.exe", (s) => { s.agent_cli.codex_path = "C:/new/x.exe"; }],
    ["agent", "agent.antigravityPath", "C:/new/x.exe", (s) => { s.agent_cli.antigravity_path = "C:/new/x.exe"; }],
    ["agent", "agent.provider", "cursor", (s) => { s.agent_cli.selected = "cursor-agent"; }],
  ]) {
    const h = start(newDisk({ agent_active: true, run_mode: "live" }));
    await h.openPage();
    h.category(category);
    if (key.endsWith("Path")) h.type(key, value);
    else h.choose(key, value);
    await h.save();
    const expected = hostSettings({ agent_active: true, run_mode: "live" });
    change(expected);
    assert.deepEqual(writes(h).map((c) => c.command), ["host_set_agent_settings"]);
    assert.deepEqual(h.disk.host, expected, key);
    const again = start(h.disk);
    await again.openPage();
    assert.equal(again.draft().personal[key], value, key + " after a restart");
  }
});

test("a refused path says why, keeps the draft and does not say saved", async () => {
  const why = "Claude 執行檔：找不到這個檔案。設定沒有儲存。";
  const h = start(newDisk(), { fail: (command) => command === "host_set_agent_settings" && why });
  await h.openPage();
  h.category("agent");
  h.type("agent.claudePath", "C:/nope.exe");
  for (const save of [h.save, h.menuSave]) {
    await save();
    assert.ok(h.messages().includes(why), h.messages());
    assert.doesNotMatch(h.messages(), /已儲存/);
    assert.deepEqual(h.disk.host, hostSettings());
    assert.equal(h.draft().personal["agent.claudePath"], "C:/nope.exe");
    assert.match(h.node("settings-ux-save-status").textContent, /1 項未儲存/);
  }
});

test("a save that stops half way says why and shows what the host has", async () => {
  const h = start(newDisk({ ui_theme: "dark" }), { fail: (command) => command === "host_set_settings" && "disk is full" });
  await h.openPage();
  h.type("agent.claudePath", "C:/new/claude.exe");
  h.choose("ui.theme", "lavender");
  await h.save();
  assert.match(h.messages(), /disk is full/);
  assert.doesNotMatch(h.messages(), /已儲存/);
  assert.equal(h.disk.host.agent_cli.claude_path, "C:/new/claude.exe");
  assert.match(h.node("settings-ux-save-status").textContent, /1 項未儲存/);
});

test("each theme is saved alone and is there after a restart", async () => {
  for (const [value, theme] of [["light", "light"], ["lavender", "dark"], ["graphite", "dark"]]) {
    const live = { agent_active: true, run_mode: "live" };
    const h = start(newDisk(live));
    await h.openPage();
    h.choose("ui.theme", value);
    await h.save();
    assert.deepEqual(h.disk.host, hostSettings({ ...live, ui_theme: theme }), value);
    const again = start(h.disk);
    await again.openPage();
    assert.equal(again.draft().personal["ui.theme"], value);
  }
});

test("theme and language do not change each other", async () => {
  // No value here is a default of the host or of the page, so a fallback cannot pass by luck.
  for (const before of [{ ui_theme: "light", locale: "ja" }, { ui_theme: "dark", locale: "zh-TW" }]) {
    for (const [key, value, change] of [
      ["ui.theme", before.ui_theme === "light" ? "lavender" : "light", { ui_theme: before.ui_theme === "light" ? "dark" : "light" }],
      ["ui.language", before.locale === "ja" ? "zh-TW" : "en", { locale: before.locale === "ja" ? "zh-TW" : "en" }],
    ]) {
      const h = start(newDisk(before));
      await h.openPage();
      h.choose(key, value);
      await h.save();
      assert.deepEqual(h.disk.host, hostSettings({ ...before, ...change }), key + " from " + JSON.stringify(before));
    }
  }
});

test("a failed save is not a success: the change stays open and can be saved again", async () => {
  for (const [name, key, value, stored] of [
    ["host", "ui.theme", "light", (disk) => disk.host.ui_theme === "light"],
    ["browser storage", "ui.accent", "mint", (disk) => (disk.local[KEY] || "").includes("mint")],
  ]) {
    for (const way of ["save", "menuSave"]) {
      const label = name + ", " + way;
      const options = { broken: true };
      const h = start(newDisk(), {
        fail: (command) => options.broken && name === "host" && command === "host_set_settings" && "disk is full",
        localFails: () => options.broken && name !== "host",
      });
      await h.openPage();
      h.choose(key, value);
      const said = h.toasts.length;
      await h[way]();
      assert.equal(stored(h.disk), false, label);
      assert.equal(h.draft().personal[key], value, label + ": the change is kept");
      assert.equal(h.node("settings-ux-page-dirty").hidden, false, label + ": still marked as not saved");
      assert.equal(h.node("settings-ux-save").disabled, false, label + ": can be pressed again");
      if (way === "save") assert.equal(h.node("settings-ux-dialog").open, true, label + ": the failure is shown");
      else {
        assert.equal(h.toasts.length, said + 1, label + ": one message");
        assert.equal(h.calls.some((c) => c.command === "file_save"), false, label + ": does not go on as if saved");
      }
      assert.doesNotMatch(h.messages(), /已儲存/, label);

      options.broken = false;
      await h[way]();
      assert.equal(stored(h.disk), true, label + ": the second try is stored");
      assert.equal(h.node("settings-ux-page-dirty").hidden, true, label);
      assert.equal(h.node("settings-ux-save").disabled, true, label);
      assert.match(h.messages(), /已儲存 1 項/, label);
    }
  }
});

test("the menu item saves a changed field of the page", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.choose("ui.theme", "light");
  await h.menuSave();
  assert.deepEqual(h.disk.host, hostSettings({ ui_theme: "light" }));
});

test("a refused save says why, keeps the draft and does not say saved", async () => {
  const h = start(newDisk(), { fail: (command) => command === "host_set_settings" && "disk is full" });
  await h.openPage();
  h.choose("ui.theme", "lavender");
  for (const save of [h.save, h.menuSave]) {
    await save();
    assert.match(h.messages(), /disk is full/);
    assert.doesNotMatch(h.messages(), /已儲存/);
    assert.deepEqual(h.disk.host, hostSettings());
    assert.equal(h.draft().personal["ui.theme"], "lavender");
    assert.match(h.node("settings-ux-save-status").textContent, /1 項未儲存/);
  }
});

test("a preference that cannot be stored is not called saved", async () => {
  const h = start(newDisk(), { localFails: () => true });
  await h.openPage();
  h.choose("ui.accent", "mint");
  await h.save();
  assert.match(h.messages(), /no space/);
  assert.doesNotMatch(h.messages(), /已儲存/);
  assert.match(h.node("settings-ux-save-status").textContent, /1 項未儲存/);
});

test("without the host nothing is called saved", async () => {
  const h = start(newDisk(), { browser: true });
  await h.openPage();
  h.choose("ui.theme", "light");
  await h.save();
  assert.doesNotMatch(h.messages(), /已儲存/);
  assert.match(h.messages(), /無法儲存/);
});

test("fields the program does not use yet are marked and not called saved", async () => {
  const h = start(newDisk());
  await h.openPage();
  for (const id of ["permissions", "mcp", "git", "runtime", "editor"]) {
    h.category(id);
    const rows = h.content().split("data-setting=").slice(1);
    assert.ok(rows.length > 0 && rows.every((row) => row.includes("尚未生效")), id);
  }
  h.category("general");
  const row = (key) => h.content().split('data-setting="').find((part) => part.startsWith(key + '"'));
  assert.ok(row("ui.startPage").includes("尚未生效"));
  for (const key of ["ui.theme", "ui.language"]) assert.ok(!row(key).includes("尚未生效"), key);
  h.category("agent");
  assert.ok(row("agent.timeout").includes("尚未生效"));
  for (const key of ["provider", "claudePath", "cursorPath", "codexPath", "antigravityPath"])
    assert.ok(!row("agent." + key).includes("尚未生效"), key);
  h.type("agent.timeout", 120);
  await h.save();
  assert.match(h.messages(), /尚未生效/);
  assert.doesNotMatch(h.messages(), /已儲存/);
  assert.doesNotMatch(h.node("settings-ux-save-status").textContent, /已儲存/);
  assert.deepEqual(writes(h), []);
});

test("a mixed save tells both parts", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.choose("ui.theme", "light");
  h.type("agent.timeout", 120);
  await h.save();
  assert.match(h.messages(), /已儲存 1 項/);
  assert.match(h.messages(), /1 項尚未生效/);
});

test("values left by an earlier version never reach the host", async () => {
  const old = {
    format: "EluSlot.Settings", version: 1,
    profiles: {
      personal: { "agent.claudePath": "C:/old/claude", "ui.accent": "mint", "ui.language": "zh-TW" },
      project: { "project.root": EXAMPLE_ROOT, "project.board": EXAMPLE_BOARD, "agent.provider": "claude" },
    },
  };
  const h = start(newDisk({}, { [KEY]: JSON.stringify(old) }));
  await h.settle();
  await h.menuSave();
  await h.openPage();
  for (const id of ["project", "agent"]) h.category(id);
  await h.menuSave();
  assert.deepEqual(h.disk.host, hostSettings());
  assert.equal(h.draft().personal["ui.accent"], "mint", "the other preferences stay");
  assert.equal(h.draft().personal["ui.language"], "en", "the page shows the host value");

  h.choose("ui.theme", "light");
  await h.save();
  assert.deepEqual(h.disk.host, hostSettings({ ui_theme: "light" }));
});

test("an example project is reported and not repaired by itself", async () => {
  const damaged = { project_root: EXAMPLE_ROOT, board_path: EXAMPLE_BOARD };
  const h = start(newDisk(damaged));
  await h.openPage();
  h.scope("project");
  h.category("project");
  assert.match(h.content(), /重新綁定/);
  assert.deepEqual(h.disk.host, hostSettings(damaged));
  // The user picks the project again; the example board goes with it.
  h.node("board-path-input").value = EXAMPLE_BOARD; // filled in at the start
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/real" }, "開啟專案");
  assert.equal(h.disk.host.project_root, "C:/work/real");
  assert.equal(h.disk.host.board_path, "");
  assert.match(h.toasts.at(-1), /PROJECT-BOARD\.xml.*清空/, "the user is told");
  assert.equal(h.node("board-path-input").value, "", "the default board is loaded next");
  h.scope("project");
  assert.doesNotMatch(h.content(), /重新綁定/);
});

test("an example board that is there is kept, and nothing is said about it", async () => {
  const h = start(newDisk({ board_path: EXAMPLE_BOARD }), { exampleExists: true });
  h.node("board-path-input").value = EXAMPLE_BOARD;
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/other" }, "開啟專案");
  assert.deepEqual(h.disk.host, hostSettings({ project_root: "C:/work/other", board_path: EXAMPLE_BOARD }));
  assert.equal(h.node("board-path-input").value, EXAMPLE_BOARD);
  assert.doesNotMatch(h.messages(), /清空/);
});

test("without a board path nothing is cleared", async () => {
  const h = start(newDisk({ board_path: "" }));
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/other" }, "開啟專案");
  assert.doesNotMatch(h.messages(), /清空/);
});

test("picking a project keeps a board path of the user", async () => {
  const h = start(newDisk());
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/other" }, "開啟專案");
  assert.deepEqual(h.disk.host, hostSettings({ project_root: "C:/work/other" }));
  assert.doesNotMatch(h.messages(), /清空/);
});

test("saving the agent form does not change project and board", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.node("settings-project-root").value = "C:/typed";
  h.node("settings-board-path").value = "typed.json";
  await h.sandbox.cmdSaveAgentSettings(false);
  assert.equal(h.disk.host.project_root, "C:/work/real");
  assert.equal(h.disk.host.board_path, "docs/my-board.json");
});

test("a value typed while the page loads the host settings is kept", async () => {
  const h = start(newDisk());
  await h.openPage();
  h.choose("ui.language", "zh-TW");
  await h.sandbox.cmdLoadSettings();
  await h.settle();
  assert.equal(h.draft().personal["ui.language"], "zh-TW");
  assert.deepEqual(h.disk.host, hostSettings());
});

// PD-START-INVALID-TOOL-01: what the host says about the settings at the start.
test("the notice of the start is shown until the host has none or the user closes it", async () => {
  const text = "Live 已先關閉。Codex 執行檔：找不到這個檔案。\n第二行 <b>";
  const h = start(newDisk({ start_notice: text }));
  await h.sandbox.refreshProjectBinding();
  const box = h.node("start-notice"), said = h.node("start-notice-text");
  assert.equal(box.hidden, false);
  assert.equal(said.textContent, text);
  assert.equal(said.innerHTML, "", "the text is never read as markup");

  h.press("start-notice.settings");
  assert.deepEqual(h.panels, ["settings"]);
  assert.equal(box.hidden, false);
  h.press("start-notice.close");
  assert.equal(box.hidden, true);
  await h.openPage();
  assert.equal(box.hidden, true, "the same text does not come back");
  h.disk.host.start_notice = "other";
  await h.openPage();
  assert.equal(box.hidden, false);
  assert.equal(said.textContent, "other");
  h.disk.host.start_notice = null;
  await h.openPage();
  assert.equal(box.hidden, true);
});

test("without a notice nothing is shown, and the page has the place for one", async () => {
  const h = start(newDisk({ start_notice: null }));
  h.node("start-notice").hidden = true;
  await h.openPage();
  assert.equal(h.node("start-notice").hidden, true);
  assert.match(NOTICE, /role="alert"/);
  assert.match(NOTICE, / hidden>/);
});
