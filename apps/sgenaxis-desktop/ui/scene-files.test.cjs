// PD-UNSAVED-CLOSE-01: a save replaces only the file that the content in memory came from.
// These tests look at the files after the save.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => { try { return fs.readFileSync(path.join(__dirname, name), "utf8").replace(/\r\n/g, "\n"); } catch { return ""; } };
const APP = read("app.js");
const MODULE = read("scene-files-ui.js");
// The designs here are not real ones.
const DESIGN = read("design-files-ui.js") + "; DesignFiles.take = (doc) => ({ doc: { nodes: [], ...doc }, leftOut: [], kept: [], fixed: [] }); DesignFiles.hostForm = (d) => d; function isUiExclusiveNodeType() { return true; } function uiKindFieldNames() { return []; }" +
  (APP.match(/  let designLeftOut = .*;/) || [""])[0] + (APP.match(/  let designNotes = .*;/) || [""])[0] + (APP.match(/  let designBlocked = .*;/) || [""])[0];
const has = (from) => APP.includes(from);
const fn = (name) => {
  const m = new RegExp("\\n  (async )?function " + name + "\\(").exec(APP);
  if (!m) return "";
  return APP.slice(m.index, APP.indexOf("\n  }\n", m.index) + 5);
};
const ESS = "scene/default.ess";
const settle = async (n = 20) => { for (let i = 0; i < n; i += 1) await new Promise(setImmediate); };

// The disk of the backend: a file is replaced only if it still has the expected text.
function makeDisk(files = {}) {
  const disk = { files: { ...files }, broken: null, log: [] };
  disk.at = (root, rel) => root + "/" + rel;
  disk.load = (root, rel) => {
    if (disk.broken) throw new Error(disk.broken);
    const key = disk.at(root, rel);
    if (!(key in disk.files)) throw "settings: read scene file: not found: " + key;
    return disk.files[key];
  };
  disk.save = (root, rel, text, expected, backup) => {
    const key = disk.at(root, rel);
    assert.notEqual(expected, undefined, "every save says what it replaces");
    if ((disk.files[key] ?? null) !== expected) throw "settings: 檔案已變更，沒有寫入。";
    let copy = null;
    if (backup && key in disk.files) {
      copy = rel.replace(/(\.[^.]+)$/, ".backup-" + (disk.log.length + 1) + "$1");
      disk.files[disk.at(root, copy)] = disk.files[key];
    }
    disk.files[key] = text;
    disk.log.push(rel);
    return { backup: copy };
  };
  disk.backups = () => Object.keys(disk.files).filter((k) => /\.backup-\d+\./.test(k));
  return disk;
}

function module(over = {}) {
  const disk = makeDisk(over.files), asked = [], box = { console };
  box.window = box;
  vm.createContext(box);
  vm.runInContext(MODULE, box);
  assert.ok(box.SceneFiles, "scene-files-ui.js");
  const state = { root: "A", answer: over.answer ?? true };
  const files = box.SceneFiles.create({
    root: () => state.root,
    read: async (rel) => { try { return disk.load(state.root, rel); } catch (e) { if (/not found/.test(e)) return null; throw e; } },
    write: async (rel, text, expected, backup) => { if (over.during) over.during(disk, state, rel); return disk.save(state.root, rel, text, expected, backup); },
    confirm: async (rels, again) => { asked.push(again ? [...rels, "again"] : [...rels]); return typeof state.answer === "function" ? state.answer(disk) : state.answer; },
  });
  return { disk, asked, state, files, box };
}

test("a file that was loaded, or did not exist, is saved without a question", async () => {
  const m = module({ files: { "A/s": "one" } });
  m.files.loaded("ess", { s: "one" });
  await m.files.save("ess", [{ rel: "s", text: "two" }]);
  await m.files.save("ess", [{ rel: "s", text: "three" }, { rel: "new", text: "n" }]);
  assert.deepEqual(m.disk.files, { "A/s": "three", "A/new": "n" });
  assert.deepEqual(m.asked, []);
});

test("a file with other content is copied and replaced only after the question", async () => {
  for (const prepare of [(f) => f.keep("ess"), (f) => f.loaded("ess", { "s.ess": "one" }), (f) => f.loaded("ess", { "s.ess": null })]) {
    for (const answer of [true, false]) {
      const m = module({ files: { "A/s.ess": "theirs" }, answer });
      prepare(m.files);
      const saved = m.files.save("ess", [{ rel: "s.ess", text: "mine" }]);
      if (answer) {
        const { backups } = await saved;
        assert.equal(backups.length, 1);
        assert.equal(m.disk.files["A/" + backups[0]], "theirs");
        assert.equal(m.disk.files["A/s.ess"], "mine");
        await m.files.save("ess", [{ rel: "s.ess", text: "again" }]);
        assert.equal(m.asked.length, 1);
      } else {
        await assert.rejects(saved, /取消/);
        assert.deepEqual(m.disk.files, { "A/s.ess": "theirs" });
      }
    }
  }
});

test("a refused save says why", async () => {
  const m = module({ files: { "A/s.ess": "theirs" }, during: () => { throw new Error("full"); } });
  m.files.keep("ess");
  await assert.rejects(m.files.save("ess", [{ rel: "s.ess", text: "mine" }]), /full/);
  assert.deepEqual(m.disk.files, { "A/s.ess": "theirs" });
  assert.equal(m.asked.length, 1);
});

test("a file that changes during the question is asked about again, never replaced on its own", async () => {
  for (const last of [true, false]) {
    const answers = [(d) => { d.files["A/s.ess"] = "newer"; return true; }, () => last];
    const m = module({ files: { "A/s.ess": "theirs" }, answer: (d) => answers.shift()(d) });
    m.files.keep("ess");
    const saved = m.files.save("ess", [{ rel: "s.ess", text: "mine" }]);
    if (last) {
      assert.equal((await saved).backups.length, 1);
      assert.deepEqual(Object.values(m.disk.files).sort(), ["mine", "newer"]);
    } else {
      await assert.rejects(saved, { message: "已取消，沒有覆蓋 s.ess。" });
      assert.deepEqual(m.disk.files, { "A/s.ess": "newer" });
    }
    assert.deepEqual(m.asked, [["s.ess"], ["s.ess", "again"]]);
  }
});

test("a file that changes right before the write is asked about, also if it was loaded", async () => {
  let first = true;
  const m = module({ files: { "A/s.ess": "one", "A/t.ess": "t" }, answer: false, during: (d, s, rel) => { if (rel === "t.ess" && first) { first = false; d.files["A/t.ess"] = "theirs"; } } });
  m.files.loaded("ess", { "s.ess": "one", "t.ess": "t" });
  await assert.rejects(
    m.files.save("ess", [{ rel: "s.ess", text: "two" }, { rel: "t.ess", text: "mine" }]),
    { message: "已取消，沒有覆蓋 t.ess。已經存檔：s.ess。" }
  );
  assert.deepEqual(m.disk.files, { "A/s.ess": "two", "A/t.ess": "theirs" });
  assert.deepEqual(m.asked, [["t.ess", "again"]], "the file that is written already is not asked about");
});

test("two windows: what one saves while the other asks is in the copy", async () => {
  const windows = [module(), module()], disk = windows[0].disk;
  disk.files["A/s.ess"] = "old";
  const make = (text, answer) => {
    const asked = [];
    const files = windows[0].box.SceneFiles.create({
      root: () => "A", read: async (rel) => disk.load("A", rel),
      write: async (rel, t, expected, backup) => disk.save("A", rel, t, expected, backup),
      confirm: async () => { asked.push(1); return answer(asked.length); },
    });
    files.keep("ess");
    return { asked, save: () => files.save("ess", [{ rel: "s.ess", text }]) };
  };
  const editor = make("five", () => true);
  const main = make("two", async (n) => { if (n === 1) await editor.save(); return true; });
  await main.save();
  assert.equal(main.asked.length, 2);
  assert.equal(disk.files["A/s.ess"], "two");
  assert.deepEqual(disk.backups().map((k) => disk.files[k]), ["old", "five"]);
});

test("nothing is saved while the scene is not loaded, for a file that cannot be read, or twice at once", async () => {
  const m = module({ files: { "A/s": "theirs" } });
  const save = () => m.files.save("ess", [{ rel: "s", text: "mine" }]);
  await assert.rejects(save(), /還沒有載入/);
  m.files.begin("ess");
  await assert.rejects(save(), /還在載入/);
  m.files.fail(new Error("壞掉"));
  await assert.rejects(save(), /沒有載入.*壞掉/);
  m.files.loaded("ess", { s: "theirs" });
  m.disk.broken = "locked";
  await assert.rejects(save(), /locked/);
  m.disk.broken = null;
  const first = save();
  await assert.rejects(save(), /正在存檔/);
  await first;
  m.state.root = "B";
  await assert.rejects(save(), /還沒有載入/);
  assert.deepEqual(m.disk.files, { "A/s": "mine" });
});

test("a project that changed during the question is not written to", async () => {
  const m = module({ files: { "A/s.ess": "theirs", "B/s.ess": "other" } });
  m.state.answer = () => { m.state.root = "B"; return true; };
  m.files.keep("ess");
  await assert.rejects(m.files.save("ess", [{ rel: "s.ess", text: "mine" }]), /專案已變更/);
  assert.deepEqual([m.disk.files["A/s.ess"], m.disk.files["B/s.ess"]], ["theirs", "other"]);
});

test("the origin tells after a restart whether the file is still the same", () => {
  const m = module();
  m.files.loaded("ess", { s: "one", lost: null });
  const from = JSON.parse(JSON.stringify(m.files.origin()));
  assert.equal(JSON.stringify(from).includes("one"), false);
  const same = (texts) => JSON.parse(JSON.stringify(m.files.same(from, texts)));
  assert.deepEqual(same({ s: "one" }), { s: "one" });
  assert.deepEqual(same({ s: "two" }), {});
  assert.deepEqual(same({ s: null }), {});
  m.state.root = "B";
  assert.deepEqual(same({ s: "one" }), {});
  assert.equal(m.files.origin(), null);
  assert.deepEqual(JSON.parse(JSON.stringify(m.files.same(null, { s: "one" }))), {});
});

// ── app.js: the page with a disk and a browser storage that outlive it ─────

// The scene is JSON here: { arch: [names], design: [names], tasks: n }.
const scene = (arch, design, tasks = 1) => JSON.stringify({ arch, design, tasks });
const onDisk = (disk, root = "A") => { const s = JSON.parse(disk.files[root + "/" + ESS]); return [s.arch, s.design, s.tasks]; };

function start(disk, storage, { root = "A", answer = {}, live = null } = {}) {
  const log = [], asked = [];
  const box = {
    console, JSON, setImmediate, cachedProjectRoot: "", designDoc: { nodes: [] }, lastBoard: null, boardFilter: "", archXmlPathHint: "", sgsPathHint: "", UIDESIGN_STANDALONE: null,
    ARCH_XML_DEFAULT_NAME: "x", SGB_ENTRY_DESIGN: "default.esui", normalizeDesignFormRootSize() {}, childDesignNodes: () => [], clampDesignNodeInForm() {}, DESIGN_GRID_DEFAULT: 8, UIDESIGN_DESIGN_REL: "design/main.sgendesign",
    localStorage: { getItem: (k) => storage[k] ?? null, setItem: (k, v) => { storage[k] = String(v); }, removeItem: (k) => { delete storage[k]; } },
    document: { getElementById: () => null, body: { classList: { toggle() {} } } },
    toast: (m) => log.push(m), setStatus: (m) => log.push(m), isUiDesignStandalone: () => false, rememberArchViewport() {}, archViewportKey: () => "", ensureArchDocUuids() {},
    archDocToXml: (d) => "<" + d.nodes.join(","), archDocFromXml: (x) => ({ nodes: x.slice(1).split(",").filter(Boolean), edges: [], meta: {} }),
    ensureDefaultArchSeed() { if (!box.arch().length) box.setArch(["seed"]); },
    renderArchDag: () => { box.shown = [...box.arch()]; }, renderDesignCanvas: () => { box.shownDesign = [...box.designDoc.nodes]; }, fillDesignProps() {}, setDesignGridPx() {}, formRootNode: () => null, setDesignFormSize() {},
    retainUiExclusiveNodes: (d) => d, blankDesignDoc: () => ({ nodes: [] }), renderBoard: (b) => { box.lastBoard = b; }, isForbiddenDemoRoot: () => false, unboundProjectMessage: () => "unbound",
    sceneDocToSgsXml: () => JSON.stringify({ arch: box.arch(), design: box.designDoc.nodes, tasks: box.sceneBoardNow().tasks.length }),
    sceneDocFromSgsXml: (t) => { try { const s = JSON.parse(t); return { arch: { nodes: s.arch, edges: [], meta: {} }, design: { doc: { nodes: s.design }, leftOut: [], kept: [], fixed: [] }, board: { tasks: Array(s.tasks).fill(0) }, meta: {} }; } catch { return null; } },
    buildWorkSgJson: () => JSON.stringify({ format: "eluslot.es", board: box.sceneBoardNow() }), buildDesignSguiJson: () => JSON.stringify(box.designDoc),
    invoke: async (name, { args } = {}) => {
      if (name === "scene_load") { const text = disk.load(args.project_root, args.rel_path); if (disk.wait) await disk.wait; return { text }; }
      if (name === "scene_save") return { path: args.rel_path, ...disk.save(args.project_root, args.rel_path, args.text, args.expected_text, args.backup) };
      throw new Error(name);
    },
  };
  box.window = box;
  box.UnsavedChanges = {
    register: (s) => { box.sources[s.id] = s; }, start: async () => {},
    choose: async (q) => { asked.push(q.title); const a = answer[q.buttons.some((b) => b.id === "overwrite") ? "overwrite" : "open"]; return a ?? "cancel"; },
    confirm: async () => ({ answer: "clean" }),
  };
  box.sources = {};
  vm.createContext(box);
  if (MODULE) vm.runInContext(MODULE, box);
  vm.runInContext(DESIGN, box);
  const line = (re) => (APP.match(re) || [""])[0];
  vm.runInContext(
    line(/  const SCENE_SGS_REL[\s\S]*?const SCENE_SGUI_REL = .*;/) + line(/  let sceneDirty = false;[\s\S]*?let designDirty = false;/) +
      line(/  const ARCH_LS_KEY = .*;/) + line(/  const ARCH_RECORD_LS_KEY = .*;/) + "let archDoc = { nodes: [], edges: [], meta: {} };" +
      "function blankArchDoc() { return { nodes: [], edges: [], meta: {} }; }" +
      "function applyArchDoc(d, o) { archDoc = d; if (!(o && o.quiet)) renderArchDag(); }" +
      line(/  const blockedNote = [\s\S]*?\n  \};\n/) + line(/  const sceneFiles = [\s\S]*?\n  \}\);\n/) +
      ["markSceneDirty", "clearSceneDirty", "updateSceneDirtyChrome", "withSceneDirtySuppressed", "invokeSceneSaveText", "invokeSceneLoadText", "readSceneFile", "confirmSceneOverwrite", "boardForScene",
        "discardSceneChanges", "discardDesignChanges", "registerUnsavedSources", "mayReplaceDocument", "askWhichScene", "applyWorkSgJson", "applyDesignSguiJson", "applySceneBundleTexts", "sceneFromBundleTexts", "backupNote", "adoptDesign", "announceDesignNotes", "askAboutLosses", "designWasSaved", "askAboutBlockedDesign", "sceneWasSaved", "saveSceneBundleToProject", "loadSceneBundleFromProject",
        "downloadSceneSgb", "openSceneSgbPicker", "applySceneSgsXml", "saveSceneSgsToProject", "loadSceneSgsFromProject", "downloadSceneSgs", "openSceneSgsPicker", "readProjectScene", "restoreProjectScene", "tryLoadProjectSceneQuiet", "requireBoundProjectRoot",
        "readArchRecord", "writeArchRecord", "forgetArchDraft", "keepArchDraft", "persistArchDraft", "loadArchDraft", "bindPickedProjectRoot"].map(fn).join("\n") +
      ";this.sceneBoardNow = () => (typeof boardForScene === 'function' ? boardForScene() : lastBoard || { tasks: [] });" +
      "this.arch = () => archDoc.nodes; this.setArch = (n) => { archDoc.nodes = n; };" +
      "this.edit = (n) => { archDoc.nodes = n; persistArchDraft(); renderArchDag(); };" +
      "this.editDesign = (n) => { designDoc.nodes = n; designDirty = true; markSceneDirty(); renderDesignCanvas(); };" +
      "this.dirty = () => sceneDirty; loadArchDraft(); ensureDefaultArchSeed(); registerUnsavedSources();" +
      "this.api = { button: downloadSceneSgs, bundle: downloadSceneSgb, open: openSceneSgsPicker, openBundle: openSceneSgbPicker, bind: bindPickedProjectRoot, restore: typeof restoreProjectScene === 'function' ? restoreProjectScene : async () => {} };" +
      "this.onProjectBound = async (r, o) => { await tryLoadProjectSceneQuiet(o); };",
    box
  );
  box.applyProjectBindingFromDto = (d) => { box.cachedProjectRoot = d.project_root; };
  box.applySettingsDto = () => {};
  box.inHostSettingsTurn = (change) => change();
  const invoke = box.invoke;
  box.invoke = async (n, a) => (n === "host_get_settings" ? {} : n === "host_set_settings" ? { project_root: a.projectRoot } : invoke(n, a));
  // As the start of the page does.
  const ready = (async () => { box.cachedProjectRoot = root; if (root) await box.api.restore(); if (live) box.lastBoard = live; })();
  return { box, log, asked, ready, save: box.api.button, close: () => box.sources.scene.save(), discard: (how) => box.sources.scene.discard(how), arch: () => [...box.arch()], design: () => [...box.designDoc.nodes], dirty: () => box.dirty() };
}
async function run(...args) { const p = start(...args); await p.ready; return p; }

test("restart with a clean draft: the whole scene is there, and one more node keeps the design", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["n"], ["b1", "b2"], 3) }), storage = {};
  for (let i = 0; i < 2; i += 1) {
    const p = await run(disk, storage);
    assert.deepEqual([p.design(), p.dirty()], [["b1", "b2"], false]);
    p.box.edit([...p.arch(), "x" + i]);
    await p.save();
    assert.equal(p.dirty(), false);
    assert.deepEqual(p.asked, []);
  }
  assert.deepEqual(onDisk(disk), [["n", "x0", "x1"], ["b1", "b2"], 3]);
});

test("restart with an unsaved draft: the draft goes on top of the scene; the save keeps design and tasks", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["n"], ["b1", "b2"], 2) }), storage = {};
  (await run(disk, storage)).box.edit(["n", "mine"]);
  const p = await run(disk, storage);
  assert.deepEqual([p.arch(), p.design(), p.dirty()], [["n", "mine"], ["b1", "b2"], true]);
  await p.close();
  assert.deepEqual(p.asked, []);
  assert.deepEqual(onDisk(disk), [["n", "mine"], ["b1", "b2"], 2]);
});

test("restart with an unsaved draft of a file that changed since, or of an earlier version: ask, copy, keep the design", async () => {
  for (const old of [true, false]) {
    const disk = makeDisk({ ["A/" + ESS]: scene(["n"], ["b1"]) });
    let storage = { "sgenaxis.arch.draft.v1": "<n,mine" };
    if (!old) {
      storage = {};
      (await run(disk, storage)).box.edit(["n", "mine"]);
      disk.files["A/" + ESS] = scene(["n", "theirs"], ["b1", "b2"]);
    }
    const before = disk.files["A/" + ESS];
    let p = await run(disk, storage);
    assert.deepEqual([p.arch(), p.dirty()], [["n", "mine"], true]);
    await p.save();
    await assert.rejects(p.close(), /取消/);
    assert.equal(disk.files["A/" + ESS], before);
    assert.equal(p.dirty(), true);
    p = await run(disk, storage, { answer: { overwrite: "overwrite" } });
    await p.save();
    assert.deepEqual(onDisk(disk).slice(0, 2), [["n", "mine"], old ? ["b1"] : ["b1", "b2"]]);
    assert.deepEqual(disk.backups().map((k) => disk.files[k]), [before]);
    assert.equal(p.asked.length, 1);
  }
});

test("a scene that is not loaded yet, or cannot be loaded, is not saved over; opening again repairs it", async () => {
  const good = scene(["n"], ["b1"]), storage = { "sgenaxis.arch.draft.v1": "<mine" };
  const disk = makeDisk({ ["A/" + ESS]: good });
  let go;
  disk.wait = new Promise((r) => { go = r; });
  let p = start(disk, storage);
  await settle();
  for (const save of [p.save, p.box.api.bundle]) await save();
  await assert.rejects(p.close(), /還在載入/);
  go();
  await p.ready;
  for (const broken of ["locked", null]) {
    disk.broken = broken;
    if (!broken) disk.files["A/" + ESS] = "no scene";
    const before = { ...disk.files };
    p = await run(disk, storage, { answer: { overwrite: "overwrite" } });
    assert.deepEqual(p.arch(), ["mine"]);
    await p.save();
    await p.box.api.bundle();
    await assert.rejects(p.close(), broken ? /沒有載入.*locked/ : /沒有載入.*無法解析/);
    assert.deepEqual(disk.files, before);
  }
  disk.broken = null;
  disk.files["A/" + ESS] = good;
  await p.box.api.open();
  assert.deepEqual([p.arch(), p.design(), p.dirty()], [["mine"], ["b1"], true]);
  await p.save();
  assert.deepEqual(onDisk(disk).slice(0, 2), [["mine"], ["b1"]]);
});

test("the tasks of the scene survive a board that could not be loaded", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["n"], [], 4) });
  const p = await run(disk, {});
  p.box.lastBoard = null;
  p.box.edit(["n", "m"]);
  await p.save();
  assert.equal(onDisk(disk)[2], 4);
  p.box.lastBoard = { tasks: [1, 2] };
  await p.save();
  assert.equal(onDisk(disk)[2], 2);
});

test("a project without a scene: the save makes the file; a file that appeared meanwhile is asked about", async () => {
  for (const appeared of [false, true]) {
    const disk = makeDisk(), p = await run(disk, {}, { answer: { overwrite: "cancel" } });
    p.box.edit(["n"]);
    if (appeared) disk.files["A/" + ESS] = "theirs";
    await p.save();
    if (appeared) assert.equal(disk.files["A/" + ESS], "theirs");
    else assert.deepEqual(onDisk(disk)[0], ["n"]);
  }
});

test("opening a project with a scene while an unsaved one is open: use, keep or cancel", async () => {
  const theirs = scene(["theirs"], ["b1", "b2"]);
  const open = async (choice, extra = {}) => {
    const disk = makeDisk({ ["A/" + ESS]: theirs });
    const p = await run(disk, {}, { root: "", answer: { open: choice, ...extra } });
    p.box.edit(["mine"]);
    await p.box.api.bind({ status: "ok", path: "A", has_scene: true }, "開啟專案");
    return { disk, p };
  };
  let { disk, p } = await open("project");
  assert.deepEqual([p.arch(), p.design(), p.dirty(), p.box.cachedProjectRoot], [["theirs"], ["b1", "b2"], false, "A"]);
  assert.deepEqual(p.box.shown, ["theirs"], "the page shows what is in memory");
  p.box.edit(["theirs", "x"]);
  await p.save();
  assert.deepEqual(onDisk(disk).slice(0, 2), [["theirs", "x"], ["b1", "b2"]]);

  ({ disk, p } = await open("cancel"));
  assert.deepEqual([p.arch(), p.dirty(), p.box.cachedProjectRoot], [["mine"], true, ""]);
  assert.equal(disk.files["A/" + ESS], theirs);

  for (const way of ["save", "close"]) {
    ({ disk, p } = await open("keep"));
    assert.deepEqual([p.arch(), p.dirty(), p.box.cachedProjectRoot], [["mine"], true, "A"]);
    await p[way]().catch(() => {});
    assert.equal(disk.files["A/" + ESS], theirs, way);
    assert.equal(p.dirty(), true);
    ({ disk, p } = await open("keep", { overwrite: "overwrite" }));
    await p[way]();
    assert.deepEqual(onDisk(disk)[0], ["mine"]);
    assert.deepEqual(disk.backups().map((k) => disk.files[k]), [theirs]);
    assert.equal(p.dirty(), false);
  }
});

test("opening a project: no question without a scene in it or without unsaved content; a broken scene loses nothing", async () => {
  let disk = makeDisk(), p = await run(disk, {}, { root: "" });
  p.box.edit(["mine"]);
  await p.box.api.bind({ status: "ok", path: "A", has_scene: false }, "開啟專案");
  assert.deepEqual([p.asked, p.arch()], [[], ["mine"]]);
  disk = makeDisk({ ["A/" + ESS]: scene(["theirs"], []) });
  p = await run(disk, {}, { root: "" });
  await p.box.api.bind({ status: "ok", path: "A", has_scene: true }, "開啟專案");
  assert.deepEqual([p.asked, p.arch()], [[], ["theirs"]]);
  disk = makeDisk({ ["A/" + ESS]: "no scene" });
  p = await run(disk, {}, { root: "", answer: { open: "project" } });
  p.box.edit(["mine"]);
  await p.box.api.bind({ status: "ok", path: "A", has_scene: true }, "開啟專案");
  assert.deepEqual([p.arch(), p.dirty()], [["mine"], true]);
  await p.save();
  assert.equal(disk.files["A/" + ESS], "no scene");
});

test("the three files of a bundle are guarded the same way and come back after a restart", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["old"], ["b0"]), "A/scene/default.esui": "theirs" }), storage = {};
  let p = await run(disk, storage, { answer: { overwrite: "cancel" } });
  p.box.edit(["new"]);
  await p.box.api.bundle();
  assert.equal(disk.files["A/scene/default.esui"], "theirs");
  assert.equal("A/scene/default.esml" in disk.files, false);
  p = await run(disk, storage, { answer: { overwrite: "overwrite" } });
  p.box.editDesign(["b1"]);
  await p.box.api.bundle();
  assert.deepEqual(disk.backups().map((k) => disk.files[k]), ["theirs"]);
  p = await run(disk, storage);
  assert.deepEqual([p.arch(), p.design(), p.dirty()], [["new"], ["b1"], false], "what was saved last");
  p.box.edit(["new", "x"]);
  await p.box.api.bundle();
  assert.deepEqual(p.asked, []);
  assert.equal(disk.files["A/scene/default.esml"], "<new,x");
  await p.save();
  assert.equal(p.asked.length, 0 + 1, "the other file did not come from here");
});

test("a scene of the earlier file name is loaded; the save makes the new file", async () => {
  const disk = makeDisk({ "A/scene/default.sgs": scene(["old"], ["b1"]) });
  const p = await run(disk, {});
  assert.deepEqual([p.arch(), p.design()], [["old"], ["b1"]]);
  p.box.edit(["old", "x"]);
  await p.save();
  assert.deepEqual(onDisk(disk).slice(0, 2), [["old", "x"], ["b1"]]);
  assert.deepEqual(p.asked, []);
});

test("不儲存 at the end: the draft is gone and the next start shows the file", async () => {
  const text = scene(["n"], ["b1"]), disk = makeDisk({ ["A/" + ESS]: text }), storage = {};
  let p = await run(disk, storage);
  p.box.edit(["n", "mine"]);
  p.box.editDesign(["b1", "mine"]);
  p.discard("exit");
  assert.equal(storage["sgenaxis.arch.draft.v1"], "<n");
  assert.equal(JSON.parse(storage["sgenaxis.arch.draft.v1.saved"]).dirty, false);
  p = await run(disk, storage);
  assert.deepEqual([p.arch(), p.design(), p.dirty()], [["n"], ["b1"], false]);
  // Also for a draft that was unsaved already at the start: back to the file.
  p.box.edit(["n", "mine"]);
  p = await run(disk, storage);
  p.discard("exit");
  assert.equal(storage["sgenaxis.arch.draft.v1"], "<n");
  assert.equal(disk.files["A/" + ESS], text);
});

test("不儲存 while the program goes on: content and page are those of the file, and so is the next save", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["n"], ["b1", "b2"]) });
  const p = await run(disk, {});
  p.box.edit(["n", "mine"]);
  p.box.editDesign(["b1"]);
  p.discard("memory");
  assert.deepEqual([p.arch(), p.design(), p.dirty()], [["n"], ["b1", "b2"], false]);
  assert.deepEqual([p.box.shown, p.box.shownDesign], [["n"], ["b1", "b2"]]);
  await p.save();
  assert.deepEqual(onDisk(disk).slice(0, 2), [["n"], ["b1", "b2"]]);
});

test("loading a scene shows it", async () => {
  const disk = makeDisk({ ["A/" + ESS]: scene(["n"], ["b1"]) }), p = await run(disk, {});
  assert.deepEqual(p.box.shown, ["n"]);
  disk.files["A/" + ESS] = scene(["m"], ["b2"]);
  await p.box.api.open();
  assert.deepEqual([p.box.shown, p.box.shownDesign], [["m"], ["b2"]]);
  p.box.edit(["m", "x"]);
  await p.save();
  assert.deepEqual([onDisk(disk)[0], p.asked], [["m", "x"], []]);
});

// ── The design file of the editor window ───────────────────────────────────

function designPage(files, answer) {
  const disk = { ...files }, asked = [];
  const box = {
    console, designDoc: { n: "mine" }, designDirty: true, savedDesign: null, cachedProjectRoot: "A", UIDESIGN_DESIGN_REL: "design/main.sgendesign", DESIGN_GRID_DEFAULT: 8, isUiDesignStandalone: () => true, mayReplaceDocument: async () => true,
    invoke: async (n, { args }) => {
      if (n === "uidesign_load_design") { if (!(args.rel_path in disk)) throw "settings: read .sgendesign: not found: x"; if (disk[args.rel_path] === "broken") throw "settings: parse"; return { doc: { ...JSON.parse(disk[args.rel_path]), extra: 1 }, text: disk[args.rel_path] }; }
      if (box.meanwhile) { disk[args.rel_path] = box.meanwhile; box.meanwhile = null; }
      if ((disk[args.rel_path] ?? null) !== args.expected_text) throw "settings: 檔案已變更，沒有寫入。";
      let backup = null;
      if (args.backup) { backup = "design/main.backup-" + Object.keys(disk).length + ".sgendesign"; disk[backup] = disk[args.rel_path]; }
      disk[args.rel_path] = "  " + JSON.stringify(args.doc); return { text: disk[args.rel_path], backup };
    },
    retainUiExclusiveNodes: (d) => d, normalizeDesignFormRootSize() {}, setDesignGridPx() {}, setUidesignPathDisplay() {}, setUidesignStatus() {}, setUidesignStatusBadge() {}, setUidesignMode() {}, renderDesignCanvas() {}, fillDesignProps() {}, toast() {}, setStatus() {},
    UnsavedChanges: { choose: async () => { asked.push(1); return answer; } },
  };
  box.window = box;
  vm.createContext(box);
  if (MODULE) vm.runInContext(MODULE, box);
  vm.runInContext(DESIGN, box);
  vm.runInContext(((APP.match(/  const designFiles = [\s\S]*?\n  \}\);\n/) || [""])[0]) + ["confirmSceneOverwrite", "backupNote", "requireBoundProjectRoot", "readDesignFile", "adoptDesign", "announceDesignNotes", "askAboutLosses", "designWasSaved", "saveUidesign", "cmdUidesignLoad"].map(fn).join("\n") + ";this.save = saveUidesign; this.load = cmdUidesignLoad;", box);
  return { box, disk, asked };
}

test("the editor starts blank: its save does not replace a design it never opened", async () => {
  const D = "design/main.sgendesign", old = '{"n":"old"}';
  let p = designPage({ [D]: old }, "cancel");
  await assert.rejects(p.box.save(), /取消/);
  assert.deepEqual([p.disk, p.box.designDirty], [{ [D]: old }, true]);
  p = designPage({ [D]: old }, "overwrite");
  await p.box.save();
  assert.equal(JSON.parse(p.disk[D]).n, "mine");
  const copy = Object.keys(p.disk).find((k) => k !== D);
  assert.match(copy, /^design\/main\.backup-\d+\.sgendesign$/);
  assert.equal(p.disk[copy], old, "as it was, not in another form");
  await p.box.save();
  assert.equal(p.asked.length, 1);
  p = designPage({ [D]: old }, "cancel");
  await p.box.load();
  p.box.designDoc.n = "changed";
  await p.box.save();
  assert.deepEqual([JSON.parse(p.disk[D]).n, p.asked.length], ["changed", 0]);
  // Somebody else is faster than the save: a question, and nothing is lost.
  for (const answer of ["cancel", "overwrite"]) {
    p = designPage({ [D]: old }, answer);
    await p.box.load();
    p.box.meanwhile = '{"n":"theirs"}';
    if (answer === "cancel") await assert.rejects(p.box.save(), /取消/);
    else await p.box.save();
    assert.equal(p.asked.length, 1);
    assert.ok(Object.values(p.disk).includes('{"n":"theirs"}'));
    assert.equal(JSON.parse(p.disk[D]).n, answer === "cancel" ? "theirs" : "old");
  }
  p = designPage({}, "cancel");
  await p.box.save();
  assert.equal(JSON.parse(p.disk[D]).n, "mine");
  p = designPage({ [D]: "broken" }, "overwrite");
  await assert.rejects(p.box.save(), /parse/);
  assert.equal(p.disk[D], "broken");
});

test("every save and the start of the page go through the check", () => {
  assert.equal((APP.match(/invoke\("scene_save"/g) || []).length, 1);
  assert.equal((APP.match(/invokeSceneSaveText\b/g) || []).length, 2, "its definition and the guarded write");
  assert.equal((APP.match(/invoke\("uidesign_save_design"/g) || []).length, 1);
  assert.match(APP, /return restoreProjectScene\(\)\.then\(function \(message\) \{\n\s+return wireBootLoadProjections\(/);
  const html = read("index.html");
  assert.ok(html.includes("scene-files-ui.js") && html.indexOf("scene-files-ui.js") < html.indexOf('src="app.js"'));
  assert.ok(has("sceneBoard"));
});
