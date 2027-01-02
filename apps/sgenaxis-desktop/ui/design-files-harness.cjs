// PD-DESIGN-FILE-LOSS-01: the design files of app.js without a window, for the tests.
// The kinds, their properties and the code are the ones of app.js; the files live in memory.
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
  constructor(tagName, attributes = [], namespaceURI = null) {
    Object.assign(this, { nodeType: 1, tagName, attributes, namespaceURI, childNodes: [], localName: tagName.split(":").pop(), prefix: tagName.includes(":") ? tagName.split(":")[0] : null });
  }
  get children() { return this.childNodes.filter((c) => c.nodeType === 1); }
  get textContent() { return this.childNodes.map((c) => (c.nodeType === 8 || c.nodeType === 7 ? "" : c.textContent ?? c.nodeValue)).join(""); }
  getAttribute(n) { const a = this.attributes.find((x) => x.name === n); return a ? a.value : null; }
  hasAttribute(n) { return this.getAttribute(n) !== null; }
  all() { return this.children.flatMap((c) => [c, ...c.all()]); }
  querySelectorAll(sel) {
    const match = (el, s) => { const m = /^([\w-]+)(?:\[([\w-]+)="([^"]*)"\])?$/.exec(s); assert.ok(m, "selector " + s); return el.localName === m[1] && (!m[2] || el.getAttribute(m[2]) === m[3]); };
    if (!sel.startsWith(":scope > ")) return this.all().filter((e) => match(e, sel));
    return sel.slice(9).split(" > ").reduce((els, s) => els.flatMap((e) => e.children.filter((c) => match(c, s))), [this]);
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
}
const NAME = "[A-Za-z_\\u00c0-\\uffff][\\w.\\u00b7-\\uffff-]*(?::[A-Za-z_\\u00c0-\\uffff][\\w.\\u00b7-\\uffff-]*)?";
const ATTR = `(${NAME})\\s*=\\s*("[^"<]*"|'[^'<]*')`;
function parseXml(src) {
  src = src.replace(/\r\n?/g, "\n");
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/.test(src) || !src.isWellFormed()) throw new Error("character");
  const text = (s) => {
    assert.doesNotMatch(s, /&(?!(amp|lt|gt|quot|apos|#\d+|#x[\da-f]+);)/i);
    return s.replace(/&(amp|lt|gt|quot|apos|#\d+|#x[\da-f]+);/gi, (_, e) => ({ amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" })[e] ?? String.fromCodePoint(Number(e.slice(1).replace(/^x/i, "0x"))));
  };
  const doc = new El("#document"), stack = [doc], scopes = [{ xml: "http://www.w3.org/XML/1998/namespace" }];
  doc.nodeType = 9;
  const token = new RegExp(`<\\?([\\s\\S]*?)\\?>|<!--((?:(?!--)[\\s\\S])*)-->|<!\\[CDATA\\[([\\s\\S]*?)\\]\\]>|(<!DOCTYPE[^>[]*(?:\\[[^\\]]*\\])?\\s*>)|</(${NAME})\\s*>|<(${NAME})((?:\\s+${ATTR})*)\\s*(/?)>|([^<]+)`, "y");
  while (token.lastIndex < src.length) {
    const m = token.exec(src);
    if (!m) throw new Error("not well formed");
    const top = stack[stack.length - 1];
    const add = (nodeType, nodeValue) => top.childNodes.push({ nodeType, nodeValue });
    if (m[1] !== undefined) { if (!/^xml\s/.test(m[1])) add(7, m[1]); }
    else if (m[2] !== undefined) add(8, m[2]);
    else if (m[3] !== undefined) add(4, m[3]);
    else if (m[4]) { if (top !== doc || doc.children.length) throw new Error("doctype"); }
    else if (m[5]) { scopes.pop(); if (stack.pop().tagName !== m[5]) throw new Error("end tag"); }
    else if (m[6]) {
      const attributes = [...m[7].matchAll(new RegExp(ATTR, "g"))].map((a) => ({ name: a[1], value: text(a[2].slice(1, -1).replace(/[\t\n]/g, " ")) }));
      if (new Set(attributes.map((a) => a.name)).size !== attributes.length) throw new Error("attribute twice");
      const scope = { ...scopes[scopes.length - 1] };
      for (const a of attributes) if (a.name === "xmlns") scope[""] = a.value; else if (a.name.startsWith("xmlns:")) scope[a.name.slice(6)] = a.value;
      const uri = (n) => { const p = n.includes(":") ? n.split(":")[0] : ""; if (p && p !== "xmlns" && !scope[p]) throw new Error("prefix " + p); return scope[p] ?? null; };
      attributes.forEach((a) => Object.assign(a, { prefix: a.name.includes(":") ? a.name.split(":")[0] : null, namespaceURI: a.name.includes(":") ? uri(a.name) : null }));
      const el = new El(m[6], attributes, uri(m[6]));
      top.childNodes.push(el);
      if (!m[m.length - 2]) { stack.push(el); scopes.push(scope); }
    } else if (m[m.length - 1]) { if (m[m.length - 1].includes("]]>")) throw new Error("]]>"); if (top !== doc) add(3, text(m[m.length - 1])); else if (m[m.length - 1].trim()) throw new Error("text outside"); }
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
/** The code of the page, compiled once. */
const compiled = new Map();
function scripts(earlier) {
  if (!compiled.has(earlier)) compiled.set(earlier, ["scene-files-ui.js", "design-files-ui.js"].map(read).concat(pageCode(earlier)).map((code) => new vm.Script(code)));
  return compiled.get(earlier);
}
function pageCode(earlier) {
  const line = (re) => (APP.match(re) || [""])[0];
  return (
    line(/  const SCENE_SGS_REL[\s\S]*?const SCENE_SGUI_REL = .*;/) + line(/\n  let designLeftOut = .*;/) + line(/\n  let designNotes = .*;/) + line(/\n  let designBlocked = .*;/) + line(/  let sceneDirty = false;[\s\S]*?let designDirty = false;/) +
      'const ARCH_LS_KEY = "k"; const SGS_DEFAULT_NAME = ""; const SGB_ENTRY_DESIGN = "default.esui"; const UIDESIGN_DESIGN_REL = "design/main.sgendesign";' +
      part("  const UI_BHV_SECTIONS = [", "  /** 顯示 Widget Box") + part("  const DESIGN_GRID_DEFAULT = 8;", "  let designDrag = null;") + "let designDoc = blankDesignDoc();" +
      part("  const DESIGN_FORM_SIZE_PRESETS = [", "  function syncDesFormSizeSelect(") + "function syncDesFormSizeSelect() {} function syncDesignSelectionToInspector() {}" +
      part("  function applyPropsFromInputs(", "  function addPaletteNode(") + part("  const UI_KIND_PROP_RULES = {", "  // 單一欄位型別化") +
      line(/  const blockedNote = [\s\S]*?\n  \};\n/) + line(/  const sceneFiles = [\s\S]*?\n  \}\);\n/) + line(/  const designFiles = [\s\S]*?\n  \}\);\n/) +
      ["renderUiKindPropertyFields", "retainUiExclusiveNodes", "setDesignFormSize", "setDesignGridPx", "blankDesignDoc", "formRootNode", "selectedDesignNode", "childDesignNodes", "clampDesignNodeInForm", "applyDesignSnap", "collectDesignAlignGuides", "snapNodeToGuides", "nearestDesignGuide", "snapDesignValue", "getDesignGridPx", "ensureDesignGuidesMeta", "fillDesignProps", "parseUiPropField", "uiPropNumber", "applyValidatedKindProps", "touchDesignDirty",
        "markSceneDirty", "clearSceneDirty", "withSceneDirtySuppressed", "invokeSceneSaveText", "invokeSceneLoadText", "readSceneFile", "confirmSceneOverwrite", "boardForScene", "backupNote", "escapeXml", "archAttr", "archXmlAttr", "xmlTextEl", "stripXmlDeclaration", "tagsToXml", "parseTagsFromXml", "boardTaskToXml", "boardFromSgsWork",
        "buildWorkSgJson", "buildDesignSguiJson", "sceneFromBundleTexts", "applySceneSgsXml", "saveSceneBundleToProject", "loadSceneBundleFromProject", "designNodeToXml", "sceneDocToSgsXml", "designToXml", "sceneDocFromSgsXml", "saveSceneSgsToProject", "loadSceneSgsFromProject", "downloadSceneSgs", "readProjectScene", "restoreProjectScene", "tryLoadProjectSceneQuiet",
        "adoptDesign", "blankForBlockedDesign", "askAboutBlockedDesign", "sceneWasSaved", "announceDesignNotes", "askAboutLosses", "designWasSaved", "cmdUidesignSave", "saveUidesign", "readDesignFile", "cmdUidesignLoad"].map(fn).join("\n") + "\n" + earlier +
      "function renderDesignCanvas() { retainUiExclusiveNodes(designDoc); ensureDesignGuidesMeta(); }" +
      `; this.api = {
        doc: () => designDoc, set: (d) => { designDoc = d; fillDesignProps(); }, dirty: () => designDirty, select: (id) => { designDoc.selection = id; fillDesignProps(); }, apply: applyPropsFromInputs,
        ready: () => { sceneFiles.keep("ess"); },
        kinds: UI_BHV_PROPS, types: UI_NODE_TYPES, blank: blankDesignDoc, toXml: sceneDocToSgsXml, toJson: buildDesignSguiJson, edit: touchDesignDirty, sceneDirty: () => sceneDirty, saved: () => savedDesign, quiet: tryLoadProjectSceneQuiet, blocked: () => typeof designBlocked !== "undefined" && !!designBlocked, restore: restoreProjectScene,
        design: { save: cmdUidesignSave, load: cmdUidesignLoad }, ess: { save: () => saveSceneSgsToProject({}), load: () => loadSceneSgsFromProject({}) }, bundle: { save: () => saveSceneBundleToProject({}), load: () => loadSceneBundleFromProject({}) } };`
  );
}

/** `earlier`: the functions of an earlier version that take the place of today's. */
function page(files = {}, { answer = "save", earlier = "" } = {}) {
  const f = fields(), asked = [], said = [], p = { answer };
  const box = {
    console, JSON, TextEncoder, TextDecoder, document: f.document, cachedProjectRoot: "P", lastBoard: null, boardFilter: "", sgsPathHint: "", sgbPathHint: "", UIDESIGN_STANDALONE: null, activeRunId: null,
    localStorage: { getItem: () => null, setItem() {}, removeItem() {} }, UidesignRecovery: { createHistory: () => ({}) },
    toast: (m) => said.push(m), setStatus: (m) => said.push(m), setUidesignStatus: (m, bad) => { said.push(m); if (bad) p.bad = m; }, setUidesignStatusBadge() {}, setUidesignPathDisplay() {}, setUidesignMode() {}, isUiDesignStandalone: () => false,
    archDoc: {}, archDocToXml: () => '<?xml version="1.0"?>\n<eluslotArch/>\n', archDocFromXml: () => ({}), applyArchDoc() {}, persistArchDraft() {}, writeArchRecord() {}, readArchRecord: () => null, renderBoard() {}, requireBoundProjectRoot: () => "P", renderUserGuides() {}, updateSceneDirtyChrome() {},
    DOMParser: class { parseFromString(t) { try { return parseXml(t); } catch { const d = new El("#document"); d.childNodes.push(new El("parsererror")); d.documentElement = d.children[0]; return d; } } },
    XMLSerializer: class { serializeToString() { return "<eluslotArch/>"; } },
    UnsavedChanges: { choose: async (q) => { asked.push(q); return p.answer === "cancel" ? "cancel" : q.buttons.at(-1).id; }, confirm: async () => ({ answer: "clean" }) },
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
  for (const script of scripts(earlier)) script.runInContext(box);
  return Object.assign(p, { box, files, asked, said, made: f.made, ...box.api });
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

module.exports = { page, design, plain, content, unequal, same, parseXml, read, REL, FORMATS, VALUES };
