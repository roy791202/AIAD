// PD-DESIGN-FILE-LOSS-01: a design keeps every value through .sgendesign, .esui and .ess.
// The kinds, their properties and the code are the ones of app.js; the files live in memory.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => { try { return fs.readFileSync(path.join(__dirname, name), "utf8").replace(/\r\n/g, "\n"); } catch { return ""; } };
const APP = read("app.js");
const fn = (name) => {
  const m = new RegExp("\\n  (async )?function " + name + "\\(").exec(APP);
  return m ? APP.slice(m.index, APP.indexOf("\n  }\n", m.index) + 5) : "";
};
const part = (from, to) => { const at = APP.indexOf(from); assert.ok(at >= 0, from); return APP.slice(at, APP.indexOf(to, at)); };

// ── The little of the XML DOM that app.js uses ─────────────────────────────
// Strict where it matters: characters, entities, attribute normalization, CDATA.
class El {
  constructor(tagName, attributes) { this.tagName = tagName; this.attributes = attributes; this.children = []; this.textContent = ""; }
  getAttribute(n) { const a = this.attributes.find((x) => x.name === n); return a ? a.value : null; }
  hasAttribute(n) { return this.getAttribute(n) !== null; }
  all() { return this.children.flatMap((c) => [c, ...c.all()]); }
  querySelectorAll(sel) {
    const match = (el, s) => { const m = /^([\w-]+)(?:\[([\w-]+)="([^"]*)"\])?$/.exec(s); assert.ok(m, "selector " + s); return el.tagName === m[1] && (!m[2] || el.getAttribute(m[2]) === m[3]); };
    if (!sel.startsWith(":scope > ")) return this.all().filter((e) => match(e, sel));
    return sel.slice(9).split(" > ").reduce((els, s) => els.flatMap((e) => e.children.filter((c) => match(c, s))), [this]);
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
}
function parseXml(src) {
  src = src.replace(/\r\n?/g, "\n");
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/.test(src) || !src.isWellFormed()) throw new Error("character");
  const text = (s) => {
    assert.doesNotMatch(s, /&(?!(amp|lt|gt|quot|apos|#\d+);)/);
    return s.replace(/&(amp|lt|gt|quot|apos|#\d+);/g, (_, e) => ({ amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" })[e] ?? String.fromCodePoint(Number(e.slice(1))));
  };
  const doc = new El("#document", []), stack = [doc];
  const token = /<\?[^>]*\?>|<!\[CDATA\[([\s\S]*?)\]\]>|<\/([\w.-]+)\s*>|<([A-Za-z_][\w.-]*)((?:\s+[A-Za-z_][\w.-]*="[^"<]*")*)\s*(\/?)>|([^<]+)/y;
  while (token.lastIndex < src.length) {
    const m = token.exec(src);
    if (!m) throw new Error("not well formed");
    const top = stack[stack.length - 1];
    const add = (s) => stack.forEach((e) => { e.textContent += s; });
    if (m[1] !== undefined) add(m[1]);
    else if (m[2]) { if (stack.pop().tagName !== m[2]) throw new Error("end tag"); }
    else if (m[3]) {
      const attributes = [...m[4].matchAll(/([\w.-]+)="([^"]*)"/g)].map((a) => ({ name: a[1], value: text(a[2].replace(/[\t\n]/g, " ")) }));
      if (new Set(attributes.map((a) => a.name)).size !== attributes.length) throw new Error("attribute twice");
      const el = new El(m[3], attributes);
      top.children.push(el);
      if (!m[5]) stack.push(el);
    } else if (m[6]) { if (m[6].includes("]]>")) throw new Error("]]>"); add(text(m[6])); }
  }
  if (stack.length !== 1 || doc.children.length !== 1) throw new Error("not closed");
  doc.documentElement = doc.children[0];
  return doc;
}

// ── The page ───────────────────────────────────────────────────────────────
const REL = { design: "design/main.sgendesign", ess: "scene/default.ess", bundle: "scene/default.esui" };
const HOST_FIELDS = { root: ["format", "formatVersion", "meta", "nodes", "selection", "product_pass"], meta: ["title", "updatedAt", "targetStack", "gridSize", "formSize", "guides"], node: ["id", "type", "parentId", "props", "properties", "bddHint", "tddHint", "behaviorHints", "scope", "uiExclusive"] };
const unknownTo = (fields, o, at) => { for (const k of Object.keys(o)) if (!fields.includes(k)) throw "settings: DESIGN_CODEC_UNKNOWN_FIELD:" + at + "/" + k; };
function hostCheck(doc) {
  if (doc.format !== "sgenaxis.design") throw `settings: invalid design format "${doc.format}" — expected sgenaxis.design`;
  if (doc.formatVersion !== 1) throw `settings: unsupported formatVersion ${doc.formatVersion} — expected 1`;
  if (doc.product_pass) throw "settings: design artifact must not set product_pass=true";
  unknownTo(HOST_FIELDS.root, doc, "");
  unknownTo(HOST_FIELDS.meta, doc.meta, "/meta");
  doc.nodes.forEach((n, i) => unknownTo(HOST_FIELDS.node, n, "/nodes/" + i));
}
function fields() {
  const made = {};
  const element = () => ({ value: "", classList: { toggle() {} }, style: { setProperty() {} }, setAttribute(k, v) { this[k] = v; }, getAttribute(k) { return this[k] ?? null; }, addEventListener() {}, appendChild(c) { (this.kids ||= []).push(c); }, set innerHTML(v) { this.kids = []; } });
  // An <input> keeps no line ends, a <textarea> only one kind.
  const field = (el, clean) => { let v = ""; Object.defineProperty(el, "value", { get: () => v, set: (x) => { v = clean(String(x)); } }); return el; };
  const line = (el) => field(el, (x) => x.replace(/[\r\n]/g, ""));
  const ids = ["desName", "desX", "desY", "desW", "desH", "desZ", "desBehavior", "desBdd", "desTdd", "desKindProps"];
  for (const id of ids) made[id] = /Bdd|Tdd/.test(id) ? field(element(), (x) => x.replace(/\r\n?/g, "\n")) : line(element());
  return {
    made,
    document: {
      getElementById: (id) => made[id] || null,
      createElement: (tag) => (tag === "input" ? line(element()) : element()), createTextNode: () => ({}),
      querySelectorAll: () => (made.desKindProps.kids || []).flatMap((l) => l.kids || []).filter((e) => e["data-ui-prop"]),
      body: { classList: { toggle() {} } },
    },
  };
}
function page(files = {}, { answer = "save" } = {}) {
  const f = fields(), asked = [], said = [];
  const box = {
    console, JSON, TextEncoder, TextDecoder, document: f.document, cachedProjectRoot: "P", lastBoard: null, boardFilter: "", sgsPathHint: "", sgbPathHint: "", UIDESIGN_STANDALONE: null, activeRunId: null,
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} }, UidesignRecovery: { createHistory: () => ({}) },
    toast: (m) => said.push(m), setStatus: (m) => said.push(m), setUidesignStatus: (m) => said.push(m), setUidesignStatusBadge() {}, setUidesignPathDisplay() {}, setUidesignMode() {}, isUiDesignStandalone: () => false,
    archDoc: {}, archDocToXml: () => '<?xml version="1.0"?>\n<eluslotArch/>\n', archDocFromXml: () => ({}), applyArchDoc() {}, persistArchDraft() {}, writeArchRecord() {}, readArchRecord: () => null, renderBoard() {}, requireBoundProjectRoot: () => "P", renderUserGuides() {}, updateSceneDirtyChrome() {},
    DOMParser: class { parseFromString(t) { try { return parseXml(t); } catch { const d = new El("#document", []); d.children.push(new El("parsererror", [])); d.documentElement = d.children[0]; return d; } } },
    XMLSerializer: class { serializeToString() { return "<eluslotArch/>"; } },
    UnsavedChanges: { choose: async (q) => { asked.push(q); return answer; }, confirm: async () => ({ answer: "clean" }) },
    invoke: async (name, { args }) => {
      const has = args.rel_path in files;
      if (name === "scene_load") { if (!has) throw "settings: read scene file: not found: x"; return { text: files[args.rel_path] }; }
      if (name === "uidesign_load_design") {
        if (!has) throw "settings: read .sgendesign: not found: x";
        const text = files[args.rel_path];
        let doc;
        try { doc = JSON.parse(text); } catch { throw "settings: .sgendesign JSON parse error: unexpected end of input at byte 9"; }
        hostCheck(doc);
        return { doc, text, product_pass: false, path: args.rel_path };
      }
      if ((files[args.rel_path] ?? null) !== (args.expected_text ?? null)) throw "settings: 檔案已變更，沒有寫入。";
      if (name === "scene_save") { files[args.rel_path] = args.text; return { path: args.rel_path }; }
      if (name === "uidesign_save_design") { hostCheck(args.doc); const text = JSON.stringify(args.doc, null, 2); files[args.rel_path] = text; return { path: args.rel_path, text, product_pass: false }; }
      throw new Error(name);
    },
  };
  box.window = box;
  vm.createContext(box);
  vm.runInContext(read("scene-files-ui.js"), box);
  if (read("design-files-ui.js")) vm.runInContext(read("design-files-ui.js"), box);
  const line = (re) => (APP.match(re) || [""])[0];
  vm.runInContext(
    line(/  const SCENE_SGS_REL[\s\S]*?const SCENE_SGUI_REL = .*;/) + line(/\n  let designLeftOut = .*;/) + line(/\n  let designNotes = .*;/) + line(/  let sceneDirty = false;[\s\S]*?let designDirty = false;/) +
      'const ARCH_LS_KEY = "k"; const SGS_DEFAULT_NAME = ""; const SGB_ENTRY_DESIGN = "default.esui"; const UIDESIGN_DESIGN_REL = "design/main.sgendesign";' +
      part("  const UI_BHV_SECTIONS = [", "  /** 顯示 Widget Box") + part("  const DESIGN_GRID_DEFAULT = 8;", "  let designDrag = null;") + "let designDoc = blankDesignDoc();" +
      part("  const DESIGN_FORM_SIZE_PRESETS = [", "  function syncDesFormSizeSelect(") + "function syncDesFormSizeSelect() {} function syncDesignSelectionToInspector() {}" +
      part("  function applyPropsFromInputs(", "  function addPaletteNode(") + part("  const UI_KIND_PROP_RULES = {", "  // 單一欄位型別化") +
      line(/  const sceneFiles = [\s\S]*?\n  \}\);\n/) + line(/  const designFiles = [\s\S]*?\n  \}\);\n/) +
      ["renderUiKindPropertyFields", "retainUiExclusiveNodes", "setDesignFormSize", "setDesignGridPx", "blankDesignDoc", "formRootNode", "selectedDesignNode", "childDesignNodes", "clampDesignNodeInForm", "applyDesignSnap", "collectDesignAlignGuides", "snapNodeToGuides", "nearestDesignGuide", "snapDesignValue", "getDesignGridPx", "ensureDesignGuidesMeta", "fillDesignProps", "parseUiPropField", "uiPropNumber", "applyValidatedKindProps", "touchDesignDirty",
        "markSceneDirty", "clearSceneDirty", "withSceneDirtySuppressed", "invokeSceneSaveText", "invokeSceneLoadText", "readSceneFile", "confirmSceneOverwrite", "boardForScene", "backupNote", "escapeXml", "archAttr", "archXmlAttr", "xmlTextEl", "stripXmlDeclaration", "tagsToXml", "parseTagsFromXml", "boardTaskToXml", "boardFromSgsWork",
        "buildWorkSgJson", "buildDesignSguiJson", "sceneFromBundleTexts", "applySceneSgsXml", "saveSceneBundleToProject", "loadSceneBundleFromProject", "designNodeToXml", "sceneDocToSgsXml", "designFromSgsDesign", "sceneDocFromSgsXml", "saveSceneSgsToProject", "loadSceneSgsFromProject", "downloadSceneSgs", "readProjectScene", "restoreProjectScene",
        "adoptDesign", "announceDesignNotes", "askAboutLosses", "designWasSaved", "cmdUidesignSave", "saveUidesign", "readDesignFile", "cmdUidesignLoad"].map(fn).join("\n") +
      "function renderDesignCanvas() { retainUiExclusiveNodes(designDoc); ensureDesignGuidesMeta(); }" +
      `; this.api = {
        doc: () => designDoc, set: (d) => { designDoc = d; fillDesignProps(); }, dirty: () => designDirty, select: (id) => { designDoc.selection = id; fillDesignProps(); }, apply: applyPropsFromInputs,
        ready: () => { sceneFiles.keep("ess"); },
        kinds: UI_BHV_PROPS, types: UI_NODE_TYPES, blank: blankDesignDoc, toXml: sceneDocToSgsXml, restore: restoreProjectScene,
        design: { save: cmdUidesignSave, load: cmdUidesignLoad }, ess: { save: () => saveSceneSgsToProject({}), load: () => loadSceneSgsFromProject({}) }, bundle: { save: () => saveSceneBundleToProject({}), load: () => loadSceneBundleFromProject({}) } };`,
    box
  );
  return { box, files, asked, said, made: f.made, ...box.api };
}
const plain = (v) => JSON.parse(JSON.stringify(v));
const content = (doc) => { const d = plain(doc); delete d.meta.updatedAt; return d; };
/** Where two designs are not the same; short, unlike the message of deepEqual. */
function unequal(a, b, at = "") {
  if (!a || !b || typeof a !== "object" || typeof b !== "object") return Object.is(a, b) ? [] : [`${at}: ${JSON.stringify(a)} ≠ ${JSON.stringify(b)}`];
  return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((k) => unequal(a[k], b[k], at + "/" + k));
}
const same = (a, b, message) => assert.deepEqual(unequal(a, b).slice(0, 5), [], message);
const FORMATS = ["design", "ess", "bundle"];

const VALUES = ["", "5", "1e3", "true", "null", " a ", "a\r\n\tb", "]]>", "</prop><b>&\"'", "中文😀", "\u0001\ufffe", "\\u0041", 0, -3.5, 1e21, 9007199254740991, true, false];
/** One component of each type; the properties get the special values in turn. */
function design(p, shift) {
  const doc = plain(p.blank());
  doc.meta = { title: " 標題 & <1>\n", updatedAt: "", targetStack: "x\ty", gridSize: shift % 2 ? 0 : 16, formSize: "900x700", guides: { v: [3, 2.5, 3], h: shift % 3 ? [] : [7] } };
  Object.assign(doc.nodes[0].props, { w: 900, h: 700 });
  doc.nodes[0].properties = Object.fromEntries(p.kinds.Form.map((name, i) => [name, VALUES[(i + shift) % VALUES.length]]));
  p.types.forEach((type, at) => {
    if (type === "Form") return;
    const properties = {};
    (p.kinds[{ LineEdit: "TextInput", CheckBox: "Checkbox", Select: "Dropdown" }[type] || type] || []).forEach((name, i) => { properties[name] = VALUES[(at + i + shift) % VALUES.length]; });
    const v = VALUES[(at + shift) % VALUES.length];
    doc.nodes.push({ id: "n" + at, type, scope: "ui", uiExclusive: true, parentId: "node-form-root", props: { name: type, x: 1, y: 2.5, w: 8, h: 9, zIndex: -1, own: v, "a b": v, xmlns: v, list: [v, { k: v }], none: null, ["__proto__"]: v }, properties, bddHint: String(v), tddHint: "a\nb", behaviorHints: [String(v), "a, b"] });
  });
  doc.selection = "n" + (shift + 3);
  return doc;
}

test("the table of kinds is there", () => {
  const p = page();
  assert.ok(Object.keys(p.kinds).length > 70);
  assert.ok(Object.values(p.kinds).flat().length > 300);
});

for (const format of FORMATS) {
  test(`.${format}: every value of every kind is the same after load, save and load`, async () => {
    for (let shift = 0; shift < VALUES.length; shift += 1) {
      const p = page(), original = design(p, shift);
      p.ready();
      p.set(plain(original));
      await p[format].save();
      assert.ok(REL[format] in p.files, p.said.join());
      assert.deepEqual(p.asked, []);
      const again = page({ ...p.files });
      await again[format].load();
      same(content(again.doc()), content(original), format + " " + shift);
      const first = again.files[REL[format]];
      await again[format].save();
      assert.deepEqual(again.asked, []);
      const third = page({ ...again.files });
      await third[format].load();
      same(content(third.doc()), content(original));
      assert.equal(typeof first, "string");
    }
  });
}

test("from each format to each other nothing changes, and .sgendesign takes what .ess and .esui had", async () => {
  for (const from of FORMATS) for (const to of FORMATS) {
    const p = page(), original = design(p, 4);
    p.ready();
    p.set(plain(original));
    await p[from].save();
    const q = page({ ...p.files });
    await q[from].load();
    if (from !== to) q.ready();
    await q[to].save();
    const r = page({ ...q.files });
    await r[to].load();
    same(content(r.doc()), content(original), from + " → " + to + " " + q.said);
  }
});

test("grid 0 stays off; a missing or damaged grid is 8", async () => {
  const at = (grid) => { const p = page(); return p.toXml().replace(' gridSize="8"', grid); };
  for (const [grid, want] of [[' gridSize="0"', 0], [' gridSize="1"', 2], [' gridSize="64"', 64], [' gridSize="65"', 64], ["", 8], [' gridSize=""', 8], [' gridSize="abc"', 8], [' gridSize="-1"', 8]]) {
    const p = page({ [REL.ess]: at(grid) });
    await p.ess.load();
    assert.equal(p.doc().meta.gridSize, want, grid);
  }
});

test("a design file never brings product_pass=true into the editor", async () => {
  const xml = page().toXml().replace("<product_pass>false", "<product_pass>true");
  assert.match(xml, />true</);
  const p = page({ [REL.ess]: xml });
  await p.ess.load();
  assert.equal(p.doc().product_pass, false);
  assert.match(p.said.join(), /未驗收/);
  await p.design.save();
  assert.equal(JSON.parse(p.files[REL.design]).product_pass, false);
  const q = page();
  q.ready();
  await q.bundle.save();
  q.files[REL.bundle] = q.files[REL.bundle].replace('"product_pass": false', '"product_pass": true');
  await q.bundle.load();
  assert.equal(q.doc().product_pass, false);
});

test("a file of an earlier version opens with the same values", async () => {
  const old = `<?xml version="1.0" encoding="UTF-8"?>
<eluslotScene format="eluslot.ess" formatVersion="1" encoding="xml">
  <meta savedAt="x" /><architecture encoding="xml"><eluslotArch/></architecture>
  <design format="eluslot.esui" encoding="xml">
    <meta title="Sample" updatedAt="u" targetStack="vanilla-tauri" gridSize="8" formSize="800x600" />
    <nodes>
      <node id="node-form-root" type="Form"><props name="Form" x="0" y="0" w="800" h="600" /></node>
      <node id="a" type="Slider" parentId="node-form-root">
        <props name="A&amp;B" x="1" y="2.5" w="90" h="30" on="true" />
        <prop name="o" encoding="json"><![CDATA[{"k":[1]}]]></prop>
        <bddHint>
          Given
        </bddHint>
        <behaviorHints><hint>click</hint></behaviorHints>
      </node>
    </nodes>
    <selection>a</selection>
    <product_pass>false</product_pass>
  </design>
</eluslotScene>`;
  for (const xml of [old, old.replace(/eluslotScene/g, "sgenaxisScene").replace("eluslot.esui", "sgenaxis.sgui")]) {
    const p = page({ [REL.ess]: xml });
    await p.ess.load();
    const node = plain(p.doc()).nodes[1];
    assert.deepEqual([node.props, node.bddHint, node.behaviorHints, p.doc().selection], [{ name: "A&B", x: 1, y: 2.5, w: 90, h: 30, on: true, o: { k: [1] } }, "Given", ["click"], "a"]);
  }
  for (const name of ["sample.ess", "sample.sgs"]) {
    const p = page({ [REL.ess]: fs.readFileSync(path.join(__dirname, "../../../fixtures/sgenaxis-scene", name), "utf8") });
    await p.ess.load();
    assert.equal(p.doc().meta.title, "Sample");
  }
  const fixture = fs.readFileSync(path.join(__dirname, "../../../fixtures/sgenaxis-design/sample.sgendesign"), "utf8");
  const p = page({ [REL.design]: fixture });
  await p.design.load();
  assert.equal(p.doc().nodes.length, JSON.parse(fixture).nodes.length);
});

test("what this version does not know is refused in words, and the file stays", async () => {
  const good = async (format) => { const p = page(); p.ready(); p.set(design(p, 0)); await p[format].save(); return p.files; };
  const edit = (change) => (text) => { const d = JSON.parse(text); change(d); return JSON.stringify(d); };
  const inJson = [[(d) => { d.later = 1; }, /不認得.*later/], [(d) => { d.meta.later = 1; }, /不認得.*meta\/later/], [(d) => { d.nodes[1].later = 1; }, /不認得.*nodes\/1\/later/], [(d) => { d.formatVersion = 2; }, /格式版本是 2/]];
  const more = [[(d) => { d.meta.guides.later = 1; }, /不認得/], [(d) => { d.nodes[1].properties.a = null; }, /損毀.*properties\/a/], [(d) => { d.nodes[1].properties = []; }, /損毀.*properties/], [(d) => { d.nodes[1].behaviorHints = [1]; }, /損毀/], [(d) => { d.nodes[1] = null; }, /損毀/], [(d) => { delete d.nodes[1].id; }, /損毀/], [(d) => { delete d.nodes; }, /損毀/], [(d) => { d.meta.guides.v = ["1"]; }, /損毀/], [(d) => { d.format = "later"; }, /不認得/]];
  const cases = {
    design: [...inJson.map(([c, why]) => [edit(c), why]), [(t) => t.slice(0, 40), /損毀/], [edit((d) => { d.product_pass = true; }), /不能代表驗收/]],
    bundle: [...[...inJson, ...more].map(([c, why]) => [edit(c), why]), [(t) => t.slice(0, 40), /損毀/]],
    ess: [
      [(t) => t.replace("<nodes>", "<later/><nodes>"), /不認得.*later/], [(t) => t.replace(/<node id="n1"/, '<node id="n1" later="1"'), /不認得.*later/], [(t) => t.replace("<bddHint>", "<later/><bddHint>"), /不認得/],
      [(t) => t.replace(' formatVersion="1"', ' formatVersion="2"'), /格式版本是 2/], [(t) => t.replace('<design format="eluslot.esui"', '<design format="later"'), /不認得/], [(t) => t.replace('<design format="eluslot.esui"', '<design formatVersion="3" format="eluslot.esui"'), /格式版本是 3/],
      [(t) => t.replace(/(<properties encoding="json"><!\[CDATA\[)\{/, "$1"), /損毀.*properties/], [(t) => t.replace(/(<prop name="list" encoding="json"><!\[CDATA\[)\[/, "$1"), /損毀.*prop/], [(t) => t.replace(/<node id="n1"/, "<node"), /損毀/],
      [(t) => t.replace("</nodes>", "</nodes><nodes></nodes>"), /損毀/], [(t) => t.slice(0, -30), /無法解析/], [(t) => t.replace(/("v":)\[/, '$1["x",'), /損毀/],
    ],
  };
  for (const format of FORMATS) {
    const files = await good(format);
    for (const [change, why] of cases[format]) {
      const text = change(files[REL[format]]);
      assert.notEqual(text, files[REL[format]], String(why));
      const p = page({ ...files, [REL[format]]: text }), before = plain(p.doc());
      const err = await p[format].load().then(() => p.said.join("\n"), (e) => e.message);
      assert.match(err, why, format);
      assert.match(err.replace(/^開啟失敗：/, ""), /^[\u4e00-\u9fff]/, "starts in Chinese: " + err);
      assert.equal(p.files[REL[format]], text);
      assert.deepEqual(plain(p.doc()), before, "the editor keeps what it had");
    }
  }
});

test("a scene with a damaged design cannot be saved over", async () => {
  const files = { [REL.ess]: page().toXml().replace("<nodes>", "<later/><nodes>") }, before = files[REL.ess];
  const p = page(files);
  assert.match(await p.restore(), /不認得.*later/);
  await assert.rejects(p.ess.save(), /不認得/);
  assert.equal(files[REL.ess], before);
});

test("components that are not for this editor are named, and a save asks first", async () => {
  for (const format of FORMATS) for (const answer of ["cancel", "save"]) {
    const p = page();
    p.ready();
    p.set(design(p, 1));
    await p[format].save();
    const text = p.files[REL[format]], other = text.replace(/"type": "Button"/, '"type": "API"').replace(/(<node id="n\d+") type="Button"/, '$1 type="API"');
    assert.notEqual(text, other);
    const q = page({ ...p.files, [REL[format]]: other }, { answer });
    await q[format].load();
    assert.equal(q.doc().nodes.some((n) => n.type === "API"), false);
    assert.match(q.said.join(), /Button.*API/, format);
    await q[format].save().catch((e) => assert.match(e.message, /已取消/));
    assert.equal(q.asked.length, 1);
    assert.match(q.asked[0].items.join(), /Button.*API/);
    assert.equal(q.asked[0].focus, "cancel");
    assert.equal(q.files[REL[format]] === other, answer === "cancel", format);
    if (answer === "save") { await q[format].save(); assert.equal(q.asked.length, 1, "asked once"); }
  }
});

test("a scene with the earlier file name stays as it is, so its save asks nothing", async () => {
  const sgs = "scene/default.sgs", p = page();
  p.set(design(p, 1));
  const text = p.toXml().replace(/(<node id="n\d+") type="Button"/, '$1 type="API"'), q = page({ [sgs]: text });
  await q.ess.load();
  assert.match(q.said.join(), /API/);
  await q.ess.save();
  assert.deepEqual([q.asked, q.files[sgs], REL.ess in q.files], [[], text, true]);
});

test("what a format cannot hold is listed before the save", async () => {
  const p = page({}, { answer: "cancel" }), doc = design(p, 0);
  p.ready();
  doc.meta.title = "a\u0001b";
  doc.nodes[2].props["k\u0002"] = 1;
  p.set(doc);
  await assert.rejects(p.ess.save(), /已取消/);
  assert.equal(p.asked[0].items.length, 2);
  assert.match(p.asked[0].items.join(), /標題.*屬性 k/);
  assert.deepEqual(p.files, {});
  p.doc().nodes[3].props.own = NaN;
  await assert.rejects(p.bundle.save(), /已取消/);
  assert.match(p.asked[1].items.join(), /屬性 own/);
  await p.design.save();
  assert.match(p.asked[2].items.join(), /屬性 own/);
  assert.deepEqual(p.files, {});
});

test("properties that this version has no field for stay, and are mentioned", async () => {
  for (const format of FORMATS) {
    const p = page(), doc = design(p, 0);
    p.ready();
    doc.nodes[1].properties.later = "x";
    p.set(doc);
    await p[format].save();
    const q = page({ ...p.files });
    await q[format].load();
    assert.equal(q.doc().nodes[1].properties.later, "x");
    assert.match(q.said.join(), /later/);
  }
});

test("a save without an edit leaves the selected component as it is; an edit changes only its field", async () => {
  for (const edit of [false, true]) {
    const p = page(), doc = design(p, 5);
    const at = doc.nodes.findIndex((n) => n.type === "Slider");
    Object.assign(doc.nodes[at], { bddHint: "a\r\nb", behaviorHints: ["a, b"], properties: { value: "5", min: "abc", max: "10", step: "", orientation: "a\nb", showValue: true } });
    Object.assign(doc.nodes[at].props, { name: "a\nb", x: 3, w: 4 });
    doc.selection = doc.nodes[at].id;
    p.set(doc);
    if (edit) p.made.desKindProps.kids.flatMap((l) => l.kids || []).find((e) => e["data-ui-prop"] === "max").value = "20";
    const before = plain(p.doc()).nodes[at];
    await p.design.save();
    const after = JSON.parse(p.files[REL.design]).nodes[at];
    if (!edit) assert.deepEqual(after, before);
    else assert.deepEqual([after.properties, after.props.name, after.behaviorHints, after.bddHint], [{ ...before.properties, max: 20 }, "a\nb", ["a, b"], "a\r\nb"]);
  }
});

test("a loaded scene keeps to the limits of the form, and nothing else moves", async () => {
  for (const format of ["ess", "bundle"]) for (const [w, h, x, want] of [[800.5, 600, 10.25, [800.5, 600, 10.25]], [63, 4321, 10, [800, 4320, 10]], [800, 600, 5000, [800, 600, 780]], [800, 600, -1, [800, 600, 0]]]) {
    const p = page(), doc = plain(p.blank());
    p.ready();
    Object.assign(doc.nodes[0].props, { w, h });
    doc.nodes.push({ id: "b", type: "Button", parentId: "node-form-root", props: { name: "b", x, y: 1, w: 20, h: 10 } });
    p.set(doc);
    await p[format].save();
    const q = page({ ...p.files });
    await q[format].load();
    const [form, b] = q.doc().nodes;
    assert.deepEqual([form.props.w, form.props.h, b.props.x], want, format);
  }
});

test("a scene that could not be read back is not written", async () => {
  const p = page();
  p.ready();
  p.box.archDocToXml = () => "<eluslotArch a='\u0001'/>";
  await assert.rejects(p.ess.save(), /特殊字元.*沒有存檔/);
  assert.deepEqual(p.files, {});
});

test("the scene file has no namespace, which other readers refuse", () => {
  const p = page();
  p.set(design(p, 3));
  assert.doesNotMatch(p.toXml(), / xmlns/);
});

test("the page loads the module before app.js", () => {
  const html = read("index.html");
  assert.ok(html.includes('src="design-files-ui.js"') && html.indexOf('src="design-files-ui.js"') < html.indexOf('src="app.js"'));
});
