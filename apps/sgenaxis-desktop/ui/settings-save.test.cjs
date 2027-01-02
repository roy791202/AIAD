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
  slice("  async function cmdStartDryRun() {", "  async function cmdCancelRun() {"),
  slice("  function setSettingsStatus(", "  function cmdProjectSettings()"),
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

/** As the host: Live ends with the project, and with the selected tool and its path. */
const ENDED = "Live 已關閉，因為換了。";
const tool = ({ agent_cli: c }) => c.selected + c[{ claude: "claude", "cursor-agent": "cursor_agent", codex: "codex", antigravity: "antigravity" }[c.selected] + "_path"];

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
    disk.turn = disk.turn || 0;
    const shown = () => plain({ ...s, live_turn: disk.turn });
    if (command === "host_get_settings") return shown();
    if (command === "host_set_settings" || command === "file_save") {
      if (args.uiTheme != null) s.ui_theme = args.uiTheme;
      if (args.locale != null) s.locale = args.locale;
      if (args.boardPath != null) s.board_path = args.boardPath;
      if (args.projectRoot != null) {
        if (s.project_root !== args.projectRoot) disk.turn++;
        if (s.agent_active && s.project_root !== args.projectRoot) Object.assign(s, { agent_active: false, run_mode: "dry-run", start_notice: ENDED });
        s.project_root = args.projectRoot;
      }
      if (args.projectRoot && s.board_path === EXAMPLE_BOARD && !opts.exampleExists) s.board_path = "";
      return command === "file_save"
        ? { status: "ok", board_write_back: false, persisted_kind: "host-settings", settings: shown() }
        : shown();
    }
    if (command === "host_set_agent_settings") {
      const a = args.args;
      const wasLive = s.agent_active, before = tool(s);
      // On is for what the page showed, and changes nothing else.
      if (a.activate === true && a.live_turn !== disk.turn) throw "剛剛已經改變，請再確認一次。";
      if (a.activate !== true) {
        s.agent_cli = { selected: a.selected, claude_path: a.claude_path, cursor_agent_path: a.cursor_agent_path,
          codex_path: a.codex_path, antigravity_path: a.antigravity_path };
        s.agent_mcp = { transport: a.transport, server_name: a.server_name, endpoint: a.endpoint,
          approved_tools: plain(a.approved_tools), has_secret: a.secret_token == null ? s.agent_mcp.has_secret : !!a.secret_token };
      }
      const ended = wasLive && tool(s) !== before;
      if (a.activate === false) delete s.live_check;
      s.agent_active = (a.activate == null ? wasLive : a.activate) && !ended;
      s.run_mode = s.agent_active ? "live" : "dry-run";
      if (a.activate === false || wasLive !== s.agent_active || tool(s) !== before) disk.turn++;
      if (wasLive !== s.agent_active) delete s.start_notice;
      if (ended && a.activate == null) s.start_notice = ENDED;
      return shown();
    }
    if (command === "start_run") return opts.start(s);
    throw new Error("unexpected command " + command);
  };
  const toasts = [], timers = [];
  const sandbox = {
    document, console, setTimeout: (fn) => timers.push(fn), clearTimeout() {}, invoke: opts.browser ? null : invoke,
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
    cachedProjectRoot: "", cachedBoardPath: "", cachedAgentActive: false,
    // For a start of a run.
    activeRunId: null, btnCancel: null, runPollGeneration: 0, selectedTaskId: null, sessionTags: new Map(), lastDispatchedWorkItemId: null,
    requireBoundProjectRoot: () => disk.host.project_root, selectedProvider: () => "cli", clearLog() {}, appendLog() {},
    setRunClassification: (kind, text) => toasts.push(kind + ": " + text), setRunStatusLine: (text) => toasts.push(text), setAgentStatus() {}, renderBoard() {}, pollRunStream() {},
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
    /** All that the page does after a while. */
    later: async () => { timers.splice(0).forEach((fn) => fn()); await settle(); },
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
    /** The Live switch of the page, and the buttons of its question. */
    liveSwitch: async () => { fire("click", target({ action: "live" })); await settle(); },
    pressIn: async (name) => { fire("click", target({}, { [name]: "" })); await settle(); },
    live: () => ({ on: node("settings-ux-live").getAttribute("aria-checked"), disabled: node("settings-ux-live").disabled,
      says: node("settings-ux-live-state").textContent }),
    dialog: () => (node("settings-ux-dialog").open ? node("settings-ux-dialog-title").textContent + "\n" +
      node("settings-ux-dialog-body").innerHTML + "\n" + node("settings-ux-dialog-foot").innerHTML : ""),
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
    const ends = key === "agent.codexPath" || key === "agent.provider";
    const expected = hostSettings(ends ? { start_notice: ENDED } : { agent_active: true, run_mode: "live" });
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

test("a notice of the file and one of Live are shown together, and a line that was closed does not come back alone", async () => {
  const ofFile = "設定檔來自較新的版本。", both = ofFile + "\n" + ENDED;
  const h = start(newDisk({ start_notice: ofFile }));
  const box = h.node("start-notice"), said = h.node("start-notice-text");
  const now = async (text) => { h.disk.host.start_notice = text; await h.openPage(); return box.hidden ? "" : said.textContent; };
  assert.equal(await now(ofFile), ofFile);
  h.press("start-notice.close");
  assert.equal(await now(both), both, "there is something new");
  assert.match(read("styles.css"), /\.start-notice p \{[^}]*white-space: pre-line/);
  assert.equal(await now(ENDED), ENDED);
  await now(both);
  h.press("start-notice.close");
  assert.equal(await now(ENDED), "", "it was closed with the other line");
  assert.equal(await now(null), "");
  assert.equal(await now(ENDED), ENDED, "the same words are about something new");
});

test("without a notice nothing is shown, and the page has the place for one", async () => {
  const h = start(newDisk({ start_notice: null }));
  h.node("start-notice").hidden = true;
  await h.openPage();
  assert.equal(h.node("start-notice").hidden, true);
  assert.match(NOTICE, /role="alert"/);
  assert.match(NOTICE, / hidden>/);
});

// PD-SETTINGS-LIVE-SWITCH-01: the switch shows the mode of the host and changes only that.
const LIVE = { agent_active: true, run_mode: "live" };
const shows = (h, live, label) => {
  const now = h.live();
  assert.equal(now.on, String(live), label);
  assert.equal(now.disabled, false, label);
  assert.match(now.says, live ? /Live/ : /模擬（DryRun）/, label);
  if (!live) assert.doesNotMatch(now.says, /Live/, label);
};
const noticeShown = (h) => (h.node("start-notice").hidden ? "" : h.node("start-notice-text").textContent);
const checking = (h) => assert.deepEqual(h.live(), { on: "false", disabled: false, says: "目前：正在確認專案資料夾，Live 還沒有開啟" });
const agentWrites = (h) => h.calls.filter((c) => c.command === "host_set_agent_settings");

test("the page shows the mode of the host, in every category and scope, and after a restart", async () => {
  const fresh = start(newDisk());
  assert.equal(fresh.live().disabled, true, "nothing is known before the host has answered");
  assert.doesNotMatch(fresh.live().says, /DryRun|Live/);
  for (const [extra, live] of [[{}, false], [LIVE, true], [{ run_mode: "live" }, true], [{ agent_active: true }, true]]) {
    const h = start(newDisk(extra));
    await h.openPage();
    for (const id of ["agent", "git", "advanced"]) {
      h.category(id);
      shows(h, live, JSON.stringify(extra) + id);
    }
    h.scope("session");
    shows(h, live);
  }
});

test("turning Live on asks first, and Cancel is the default and changes nothing", async () => {
  const h = start(newDisk());
  await h.openPage();
  await h.liveSwitch();
  const asked = h.dialog();
  for (const part of ["真的執行 AI 工具", "修改專案的檔案", "費用", "Codex", "C:/tools/codex.exe", "C:/work/real"])
    assert.ok(asked.includes(part), part);
  assert.match(asked, /<button[^>]*data-close[^>]* autofocus[^>]*>取消<\/button>/);
  assert.doesNotMatch(/<button[^>]*data-confirm[^>]*>/.exec(asked)[0], /autofocus|primary/);
  shows(h, false, "while the question is open");
  await h.pressIn("data-close");
  assert.equal(h.dialog(), "");
  await h.pressIn("data-confirm");
  assert.deepEqual(writes(h), []);
  shows(h, false);
});

test("a confirmed switch turns Live on, changes only that, and is there after a restart", async () => {
  const h = start(newDisk());
  await h.openPage();
  await h.liveSwitch();
  await h.pressIn("data-confirm");
  assert.deepEqual(h.disk.host, hostSettings(LIVE));
  assert.equal(agentWrites(h).length, 1);
  assert.equal(agentWrites(h)[0].args.args.secret_token, null);
  assert.equal(agentWrites(h)[0].args.args.live_turn, 0);
  assert.equal(h.dialog(), "");
  shows(h, true);
  const again = start(h.disk);
  await again.openPage();
  shows(again, true, "after a restart");
  assert.deepEqual(writes(again), []);
});

test("turning Live off asks nothing and changes only that", async () => {
  const h = start(newDisk(LIVE));
  await h.openPage();
  await h.liveSwitch();
  assert.equal(h.dialog(), "");
  assert.deepEqual(h.disk.host, hostSettings());
  shows(h, false);
});

test("the question names the tool, path and project of the host, as text", async () => {
  for (const [selected, name, field] of [["claude", "Claude", "claude_path"], ["cursor-agent", "Cursor Agent", "cursor_agent_path"],
    ["codex", "Codex", "codex_path"], ["antigravity", "Antigravity", "antigravity_path"]]) {
    const disk = newDisk({ project_root: "C:/a<b>&c" });
    disk.host.agent_cli.selected = selected;
    disk.host.agent_cli[field] = "C:/only<i>.exe";
    const h = start(disk);
    await h.openPage();
    await h.liveSwitch();
    for (const part of [">" + name + "<", "C:/only&lt;i&gt;.exe", "C:/a&lt;b&gt;&amp;c"]) assert.ok(h.dialog().includes(part), part);
  }
  const none = start(newDisk({ project_root: "" }));
  await none.openPage();
  await none.liveSwitch();
  assert.match(none.dialog(), /尚未開啟專案/);
});

test("a tool that the host refuses stays off, with the reason", async () => {
  const why = "Codex 執行檔：找不到這個檔案。設定沒有儲存。";
  const h = start(newDisk(), { fail: (command) => command === "host_set_agent_settings" && why });
  await h.openPage();
  await h.liveSwitch();
  await h.pressIn("data-confirm");
  assert.ok(h.dialog().includes("Live 沒有開啟") && h.dialog().includes(why), h.dialog());
  assert.doesNotMatch(h.dialog(), /data-confirm/);
  assert.deepEqual(h.disk.host, hostSettings());
  shows(h, false);
});

test("a switch off that the host could not store still shows Live, with the reason", async () => {
  const h = start(newDisk(LIVE), { fail: (command) => command === "host_set_agent_settings" && "disk is full" });
  await h.openPage();
  await h.liveSwitch();
  assert.ok(h.dialog().includes("Live 沒有關閉") && h.dialog().includes("disk is full"), h.dialog());
  shows(h, true);
});

test("after a failure the page shows what the host has, not what it had", async () => {
  const disk = newDisk(LIVE);
  const h = start(disk, { fail: (command) => {
    if (command !== "host_set_agent_settings") return false;
    Object.assign(disk.host, { agent_active: false, run_mode: "dry-run" });
    return "late failure";
  } });
  await h.openPage();
  await h.liveSwitch();
  assert.match(h.dialog(), /late failure/);
  shows(h, false);
});

test("a switch off that is not stored shows DryRun, and says both", async () => {
  const why = "Live 現在已經關閉，但沒有存進設定檔。", disk = newDisk(LIVE);
  const h = start(disk, { fail: (command) => {
    if (command !== "host_set_agent_settings") return false;
    Object.assign(disk.host, { agent_active: false, run_mode: "dry-run" });
    return why;
  } });
  await h.openPage();
  await h.liveSwitch();
  assert.ok(h.dialog().includes("Live 已關閉，但沒有儲存") && h.dialog().includes(why), h.dialog());
  assert.ok(!h.dialog().includes("Live 沒有關閉"));
  shows(h, false);
});

test("the switch follows the answer of the host and not the click", async () => {
  const disk = newDisk();
  const h = start(disk);
  await h.openPage();
  const real = h.sandbox.invoke;
  let answer;
  h.sandbox.invoke = async (command, args) => {
    if (command !== "host_set_agent_settings") return real(command, args);
    await new Promise((go) => { answer = go; });
    return plain(disk.host); // the host says: not on
  };
  await h.liveSwitch();
  await h.pressIn("data-confirm");
  checking(h);
  answer();
  await h.settle();
  shows(h, false);
  assert.match(h.dialog(), /Live 沒有開啟/);
});

test("changes that are not saved are neither lost nor saved by the switch", async () => {
  for (const live of [false, true]) {
    const h = start(newDisk(live ? LIVE : {}));
    await h.openPage();
    h.choose("ui.theme", "light");
    h.choose("ui.accent", "mint");
    h.type("agent.timeout", 120);
    h.type("agent.codexPath", "C:/typed/codex.exe");
    h.choose("agent.provider", "claude");
    const draft = h.draft();
    await h.liveSwitch();
    if (!live) {
      assert.ok(h.dialog().includes("C:/tools/codex.exe") && !h.dialog().includes("C:/typed"), "the saved path is the one that runs");
      assert.match(h.dialog(), /還沒儲存/);
      await h.pressIn("data-confirm");
    }
    shows(h, !live);
    assert.deepEqual(h.disk.host, hostSettings(live ? {} : LIVE));
    assert.deepEqual(h.disk.local, {});
    assert.deepEqual(h.draft(), draft);
    assert.match(h.node("settings-ux-save-status").textContent, /5 項未儲存/);
  }
  const clean = start(newDisk());
  await clean.openPage();
  clean.choose("ui.theme", "light");
  await clean.liveSwitch();
  assert.doesNotMatch(clean.dialog(), /還沒儲存/, "only tool settings matter here");
});

test("a save that is still running does not turn Live on again", async () => {
  const h = start(newDisk(LIVE));
  await h.openPage();
  const real = h.sandbox.invoke;
  let go;
  const held = new Promise((done) => { go = done; });
  let first = true;
  h.sandbox.invoke = async (command, args) => {
    if (command === "host_set_agent_settings" && first) { first = false; await held; }
    return real(command, args);
  };
  h.type("agent.claudePath", "C:/new/claude.exe");
  await h.save();
  await h.liveSwitch();
  go();
  await h.settle();
  const expected = hostSettings();
  expected.agent_cli.claude_path = "C:/new/claude.exe";
  assert.deepEqual(h.disk.host, expected);
  shows(h, false);
});

/** Answers to `host_set_agent_settings` come only when the test lets them. */
function holdChanges(h) {
  const real = h.sandbox.invoke, held = [], asked = [];
  h.sandbox.invoke = async (command, args) => {
    if (command === "host_set_agent_settings") {
      asked.push(args.args.activate);
      await new Promise((go) => held.push(go));
    }
    return real(command, args);
  };
  return { asked, go: async (at) => { held[at](); await h.settle(); } };
}

test("a second click while Live goes off does nothing, and after that the switch works again", async () => {
  for (const fails of [false, true]) {
    const h = start(newDisk(LIVE), { fail: (command) => fails && command === "host_set_agent_settings" && "no" });
    await h.openPage();
    const change = holdChanges(h);
    for (let i = 0; i < 3; i++) await h.liveSwitch();
    assert.equal(h.dialog(), "", "no question while the first click is on its way");
    assert.deepEqual(change.asked, [false], "one change for the first click only");
    await change.go(0);
    shows(h, fails);
    if (fails) await h.pressIn("data-close");
    await h.liveSwitch();
    if (fails) assert.deepEqual(change.asked, [false, false]);
    else assert.match(h.dialog(), /開啟 Live？/);
  }
});

test("while the host looks at the folder a save works, and a click on the switch turns Live off", async () => {
  for (const offFirst of [true, false]) {
    const h = start(newDisk());
    await h.openPage();
    const change = holdChanges(h);
    await h.liveSwitch();
    await h.pressIn("data-confirm");
    checking(h);
    h.sandbox.cmdAskLive();
    assert.equal(h.dialog(), "", "it is not asked twice");
    h.choose("ui.theme", "light");
    await h.save();
    assert.equal(h.disk.host.ui_theme, "light");
    checking(h);
    await h.liveSwitch();
    await h.liveSwitch();
    assert.deepEqual(change.asked, [true, false]);
    for (const at of offFirst ? [1, 0] : [0, 1]) await change.go(at);
    shows(h, false, "off wins");
    assert.equal(h.dialog(), "", "the click on off is no failure");
    assert.equal(h.disk.host.agent_active, false);
    await h.liveSwitch();
    await h.pressIn("data-confirm");
    await change.go(2);
    shows(h, true, "and it can be turned on again");
  }
});

test("a save of a tool does not change the mode, whatever the page shows", async () => {
  for (const live of [true, false]) {
    const h = start(newDisk(live ? {} : LIVE));
    await h.openPage();
    Object.assign(h.disk.host, live ? LIVE : { agent_active: false, run_mode: "dry-run" });
    h.type("agent.claudePath", "C:/new/claude.exe");
    await h.save();
    assert.equal(agentWrites(h).at(-1).args.args.activate, null);
    assert.equal(h.disk.host.agent_active, live);
    shows(h, live);
  }
});

test("after the start the page says that the folder is checked, and then what came of it", async () => {
  for (const [result, live, notice] of [[LIVE, true, ""], [{ start_notice: "Live 已關閉，因為太久。" }, false, "Live 已關閉，因為太久。"]]) {
    const h = start(newDisk({ live_check: true }));
    await h.openPage();
    checking(h);
    await h.later();
    checking(h);
    assert.equal(noticeShown(h), "");
    Object.assign(h.disk.host, { live_check: false }, result);
    await h.later();
    shows(h, live);
    assert.equal(noticeShown(h), notice);
    const reads = h.calls.length;
    await h.later();
    assert.equal(h.calls.length, reads, "nothing is asked any more");
  }
  // It can be turned off meanwhile.
  const h = start(newDisk({ live_check: true }));
  await h.openPage();
  await h.liveSwitch();
  assert.deepEqual(agentWrites(h).map((c) => c.args.args.activate), [false]);
  shows(h, false);
  assert.equal(h.dialog(), "");
});

test("one click starts one run, for real also while the folder is still checked", async () => {
  for (const [extra, dry] of [[{}, true], [LIVE, false], [{ live_check: true }, false]]) {
    let go;
    const answer = new Promise((done) => { go = done; });
    const asked = [];
    const h = start(newDisk(extra), { start: async () => { await answer; throw "沒有啟動工具：忙"; } });
    const real = h.sandbox.invoke;
    h.sandbox.invoke = (command, args) => { if (command === "start_run") asked.push(args.args.dry_run); return real(command, args); };
    const first = h.sandbox.cmdStartDryRun();
    await h.settle();
    for (let i = 0; i < 2; i++) {
      h.sandbox.cmdStartDryRun();
      await h.settle();
    }
    assert.deepEqual(asked, [dry]);
    assert.equal(h.messages().includes("正在確認專案資料夾，接著啟動工具"), !dry);
    assert.match(h.messages(), /正在啟動，請稍候/);
    go();
    await first;
    await h.sandbox.cmdStartDryRun();
    assert.equal(asked.length, 2, "after the answer it can be tried again");
  }
});

test("Live is not turned on for something else than the question said", async () => {
  for (const change of [(s) => { s.project_root = "C:/work/other"; }, (s) => { s.agent_cli.selected = "claude"; },
    (s) => { s.agent_cli.codex_path = "C:/other.exe"; }]) {
    const h = start(newDisk());
    await h.openPage();
    await h.liveSwitch();
    change(h.disk.host);
    await h.pressIn("data-confirm");
    assert.deepEqual(agentWrites(h), []);
    assert.match(h.dialog(), /Live 沒有開啟[\s\S]*再確認一次/);
    await h.pressIn("data-close");
    await h.liveSwitch();
    await h.pressIn("data-confirm");
    shows(h, true, "the second question names the new values");
  }
});

test("Live is not turned on if the host ended it while the question was open", async () => {
  const h = start(newDisk());
  await h.openPage();
  await h.liveSwitch();
  h.disk.turn++; // the same tool and project, but what the page showed is over
  await h.pressIn("data-confirm");
  shows(h, false);
  assert.match(h.dialog(), /Live 沒有開啟[\s\S]*剛剛已經改變/);
  await h.pressIn("data-close");
  await h.liveSwitch();
  await h.pressIn("data-confirm");
  shows(h, true);
});

test("the mode follows a project switch and a failed save", async () => {
  const h = start(newDisk(LIVE), { fail: (command) => command === "host_set_agent_settings" && "no" });
  await h.openPage();
  h.disk.host.agent_active = false;
  h.disk.host.run_mode = "dry-run";
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/other" }, "開啟專案");
  shows(h, false, "project");
  Object.assign(h.disk.host, LIVE);
  h.type("agent.claudePath", "C:/new/claude.exe");
  await h.save();
  shows(h, true, "failed save");
});

test("without the host the switch cannot be used", async () => {
  const h = start(newDisk(), { browser: true });
  await h.openPage();
  assert.equal(h.live().disabled, true);
});

test("the older commands go through the same question, and nothing hidden can be reached", async () => {
  const command = (name) => { const i = APP.indexOf('cmd === "' + name + '"'); return APP.slice(i, APP.indexOf("return;", i)); };
  assert.match(command("settings.activate"), /cmdAskLive\(\)/);
  assert.match(command("settings.revoke"), /cmdRevokeLive\(\)/);
  const h = start(newDisk());
  await h.openPage();
  h.sandbox.cmdAskLive();
  await h.settle();
  assert.match(h.dialog(), /開啟 Live/);
  assert.deepEqual(writes(h), []);
  await h.pressIn("data-confirm");
  shows(h, true);
  h.sandbox.cmdAskLive();
  await h.settle();
  shows(h, true, "asking for Live never turns it off");
  await h.sandbox.cmdRevokeLive();
  await h.settle();
  shows(h, false);
  await h.sandbox.cmdRevokeLive();
  shows(h, false, "off stays off");
  assert.equal(h.dialog(), "");

  const html = read("index.html");
  const bridge = html.slice(html.lastIndexOf("<div", html.indexOf('id="settings-mode-bar"') - 10));
  assert.match(bridge, /^<div class="visually-hidden" aria-hidden="true" inert>/);
});

test("the switch is a named switch with a described state", () => {
  const html = read("index.html");
  const bar = /<div [^>]*id="settings-ux-live-bar"[\s\S]*?<\/button>/.exec(html)[0];
  const button = /<button[^>]*>/.exec(bar)[0];
  for (const part of ['type="button"', 'role="switch"', 'id="settings-ux-live"', 'data-action="live"', " disabled"])
    assert.ok(button.includes(part), part);
  for (const attr of ["aria-labelledby", "aria-describedby"])
    for (const id of new RegExp(attr + '="([^"]+)"').exec(button)[1].split(" ")) assert.ok(bar.includes('id="' + id + '"'), id);
  assert.match(bar, /id="settings-ux-live-state" role="status"/);
  assert.match(html, /<dialog id="settings-ux-dialog"[^>]* aria-describedby="settings-ux-dialog-body"/);
});

test("no other row of the page is about the mode", async () => {
  const h = start(newDisk());
  await h.openPage();
  for (const scope of ["personal", "project", "session"]) {
    h.scope(scope);
    for (const id of ["agent", "advanced", "runtime"]) {
      h.category(id);
      assert.doesNotMatch(h.content(), /DryRun|Live ·|執行模式/, scope + " " + id);
    }
  }
  assert.doesNotMatch(h.node("settings-ux-description").textContent + h.node("settings-ux-categories").innerHTML, /執行模式/);
  h.category("advanced");
  assert.doesNotMatch(h.node("settings-ux-description").textContent, /執行模式/);
});

test("the page shows at once that Live ended with its project or tool, and says it every time", async () => {
  const h = start(newDisk(LIVE));
  await h.openPage();
  const turnOn = async () => { await h.liveSwitch(); await h.pressIn("data-confirm"); shows(h, true); assert.equal(noticeShown(h), ""); };
  const ended = (label) => { shows(h, false, label); assert.match(noticeShown(h), /Live 已關閉/, label); h.sandbox.closeStartNotice(); assert.equal(noticeShown(h), ""); };
  for (const path of ["C:/work/two", "C:/work/three"]) {
    await h.sandbox.bindPickedProjectRoot({ status: "ok", path }, "開啟專案");
    ended(path);
    await turnOn();
  }
  h.type("agent.codexPath", "C:/new/codex.exe");
  await h.save();
  ended("path");
  await turnOn();
  h.choose("agent.provider", "claude");
  await h.save();
  ended("tool");
  await turnOn();
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/three" }, "開啟專案");
  h.type("agent.codexPath", "C:/more/codex.exe");
  await h.save();
  shows(h, true, "the same project, and a tool that is not selected");
  h.sandbox.confirmLeaveSceneIfDirty = async () => "abort";
  await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/four" }, "開啟專案");
  await h.sandbox.bindPickedProjectRoot({ status: "cancelled" }, "開啟專案");
  shows(h, true, "cancelled");
  assert.equal(h.disk.host.project_root, "C:/work/three");
});

test("a project switch that fails leaves Live as it was", async () => {
  const h = start(newDisk(LIVE), { fail: (command) => command === "host_set_settings" && "disk is full" });
  await h.openPage();
  await assert.rejects(async () => { await h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/two" }, "開啟專案"); });
  shows(h, true);
  assert.equal(noticeShown(h), "");
});

test("a project switch and the switch for Live do not run into each other", async () => {
  const h = start(newDisk());
  await h.openPage();
  const real = h.sandbox.invoke;
  let go;
  const held = new Promise((done) => { go = done; });
  h.sandbox.invoke = async (command, args) => {
    if (command === "host_set_agent_settings") await held;
    return real(command, args);
  };
  await h.liveSwitch();
  await h.pressIn("data-confirm");
  const bound = h.sandbox.bindPickedProjectRoot({ status: "ok", path: "C:/work/two" }, "開啟專案");
  await h.settle();
  assert.equal(h.disk.host.project_root, "C:/work/two", "does not wait");
  await bound;
  go();
  await h.settle();
  assert.equal(h.disk.host.project_root, "C:/work/two");
  shows(h, false, "the yes was for the other project");
  assert.match(h.dialog(), /Live 沒有開啟[\s\S]*剛剛已經改變/);
});

test("the question says when Live ends", async () => {
  const h = start(newDisk());
  await h.openPage();
  await h.liveSwitch();
  assert.match(h.dialog(), /換專案、換工具.*自動關閉/);
  assert.doesNotMatch(h.dialog(), /繼續開啟/);
});

// The accent colours of the page. WCAG: contrast of text, at least 4.5:1.
test("text in and on the accent colour can be read in every theme, also with an accent of the App", async () => {
  const css = read("settings-ux-mock.css");
  const block = (selector) => Object.fromEntries([...css.slice(css.indexOf(selector + " {")).split("}")[0].matchAll(/(--[a-z]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
  const base = block(ROOT);
  for (const [name, value] of Object.entries(base)) if (name !== "--text") assert.ok(!value.includes("var(" + name + ")") && !value.includes("var(" + name + ","), name + " is not itself");
  const hex = (v) => { const s = /#([0-9a-f]{3,6})$/i.exec(v.replace(/\)$/, ""))[1]; return (s.length === 3 ? [...s].map((c) => c + c).join("") : s).match(/../g).map((c) => parseInt(c, 16)); };
  const light = (rgb) => { const [r, g, b] = rgb.map((c) => c / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
  const contrast = (a, b) => { const [x, y] = [light(a), light(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };
  const mix = (v, accent) => { const m = /^color-mix\(in srgb, var\(--accent\) 85%, (#\w+)\)$/.exec(v); const o = hex(m[1]); return accent.map((c, i) => c * 0.85 + o[i] * 0.15); };
  const primary = /#settings-ux-root \.primary\{([^}]*)\}/.exec(css)[1];
  assert.match(primary, /background:var\(--accent\).*color:var\(--onaccent\)/);
  assert.match(css, /\.primary:hover\{background:var\(--accenthover\)/);
  assert.match(css, /\.primary:disabled\{opacity:1;background:var\(--raised\);[^}]*color:var\(--muted\)/);
  const h = start(newDisk());
  await h.openPage();
  for (const theme of ["graphite", "lavender", "light"]) for (const accent of ["lavender", "blue", "mint"]) {
    const set = {};
    h.node("settings-ux-root").style.setProperty = (k, v) => { set[k] = v; };
    h.choose("ui.theme", theme);
    h.choose("ui.accent", accent);
    const now = { ...base, ...(theme === "graphite" ? {} : block(`${ROOT}[data-theme="${theme}"]`)) };
    const colour = hex(set["--accent"]), on = hex(now["--onaccent"]), label = theme + " " + accent;
    assert.ok(contrast(colour, on) >= 4.5, label + ": button");
    assert.ok(contrast(mix(now["--accenthover"], colour), on) >= 4.5, label + ": button, hover");
    for (const ground of ["--bg", "--surface", "--raised", "--accentbg"]) assert.ok(contrast(colour, hex(now[ground])) >= 4.5, label + ": text on " + ground);
    assert.ok(contrast(hex(now["--muted"]), hex(now["--raised"])) >= 4.5, label + ": button that is off");
  }
  // The button of the notice does not take the accent that this page sets for the App.
  const app = read("styles.css");
  const rule = /\.start-notice \.tool-btn\.primary,\s*\.start-notice \.tool-btn\.primary:hover \{([^}]*)\}/.exec(app);
  const ground = rule && /background: var\((--color-[a-z]+)\)/.exec(rule[1]);
  assert.ok(ground, "the notice has a fixed colour");
  assert.ok(contrast(hex(new RegExp(ground[1] + ": (#\\w+);").exec(app)[1]), [255, 255, 255]) >= 4.5, "button of the notice");
});

test("a start that ends Live shows at once that it is off, and why", async () => {
  const why = "Live 已關閉，因為專案資料夾已經不是開啟 Live 時的那一個。";
  const h = start(newDisk({ agent_active: true, run_mode: "live" }), {
    start: (s) => {
      Object.assign(s, { agent_active: false, run_mode: "dry-run", start_notice: why });
      throw "沒有啟動工具：" + why;
    },
  });
  await h.openPage();
  assert.equal(h.live().on, "true");
  await h.sandbox.cmdStartDryRun();
  await h.settle();
  assert.ok(h.toasts.includes("failed: Live 拒絕（可讀）：沒有啟動工具：" + why), h.toasts.join("\n"));
  assert.deepEqual([h.live().on, noticeShown(h)], ["false", why]);
  assert.deepEqual(writes(h).map((c) => [c.command, c.args.args.dry_run]), [["start_run", false]]);
});

test("a start that fails for another reason leaves Live on, also if the host does not answer then", async () => {
  let gone = false;
  const h = start(newDisk({ agent_active: true, run_mode: "live" }), {
    start: () => { gone = true; throw "lease"; },
    fail: (command) => gone && command === "host_get_settings" && "gone",
  });
  await h.openPage();
  await h.sandbox.cmdStartDryRun();
  await h.settle();
  assert.equal(h.live().on, "true");
  assert.ok(h.toasts.some((t) => t.startsWith("failed: ") && t.includes("lease")), h.toasts.join("\n"));
});
