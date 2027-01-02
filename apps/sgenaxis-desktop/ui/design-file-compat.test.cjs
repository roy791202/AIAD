// PD-DESIGN-FILE-LOSS-01: every design file that opened before opens now, with what it had. Only what is
// really damaged or has a newer formatVersion is refused, and then the rest of the scene still opens.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { page, design, plain, content, same, parseXml, REL, VALUES } = require("./design-files-harness.cjs");

const ROOT = path.join(__dirname, "../../..");
const file = (rel) => fs.readFileSync(path.join(ROOT, rel), "utf8");
const earlier = file("fixtures/design-corpus/earlier-editor.js").replace(/\r\n/g, "\n");
const SAMPLES = [
  "apps/sgenaxis-desktop/crates/sgenaxis-host/tests/fixtures/module_packet.ess",
  "apps/sgenaxis-desktop/ui/review-results/xml-packet-review/literal-dtd.ess",
  "fixtures/design-corpus/literal-dtd-reports.ess", // was reports/rust-improvements/xml-packet-review/literal-dtd.ess
  "fixtures/sgenaxis-design/sample.sgendesign",
  "fixtures/sgenaxis-scene/sample.ess",
  "fixtures/sgenaxis-scene/sample.sgs",
  "fixtures/sgenaxis-verify-default/scene/default.ess",
];
const kindOf = (rel) => (/\.sgendesign$/.test(rel) ? "design" : /\.esui$/.test(rel) ? "bundle" : "ess");
const filesFor = (kind, text) => ({ "scene/default.es": '{"format":"eluslot.es","board":{"tasks":[]}}', "scene/default.esml": "<eluslotArch/>", [REL[kind]]: text });

async function open(kind, text, options) {
  const p = page(filesFor(kind, text), options), blank = JSON.stringify(p.doc());
  let error = "";
  await p[kind].load().catch((e) => { error = String((e && e.message) || e); });
  if (/^開啟失敗|^契約/.test(p.said[0] || "")) error = p.said[0];
  return { ...p, error, blank, opened: !error && !p.blocked(), said: p.said };
}
/** What an earlier version had in the editor and this one does not. */
function missing(was, is, said) {
  const lost = [];
  const look = (a, b, at) => {
    if (a == null || a === "") return;
    if (Array.isArray(a) && Array.isArray(b) && a.every((x) => x === null || typeof x !== "object")) { a.forEach((x) => look(x, b.find((y) => String(y) === String(x)), at)); return; }
    if (typeof a === "object" && said.includes("（" + JSON.stringify(a) + "）")) return;
    if (typeof a === "object") for (const k of Object.keys(a)) look(a[k], b == null ? undefined : b[k], at + "/" + k);
    else if (!(String(b) === String(a) || (typeof b === "string" && b.includes(String(a))) || said.includes(" 的 " + a))) lost.push(`${at}: ${a} → ${b}`);
  };
  const { meta, nodes } = was;
  delete meta.encoding;
  delete meta.updatedAt;
  if (is.meta.gridSize === 0) delete meta.gridSize; // an earlier version read 0 as 8
  look(meta, is.meta, "meta");
  look(was.selection, is.selection, "selection");
  nodes.forEach((n, i) => look(n, n.id ? is.nodes.find((m) => m.id === String(n.id)) : is.nodes[i], "node " + (n.id || i)));
  return lost;
}
/** Opens now if it opened before, and has at least the same. */
async function stillOpens(kind, text, name) {
  const before = await open(kind, text, { earlier });
  const now = await open(kind, text);
  if (!before.opened) return { before, now };
  assert.equal(now.opened, true, name + ": " + now.error + now.said);
  assert.deepEqual(missing(plain(before.doc()), plain(now.doc()), now.said.join()).slice(0, 5), [], name);
  return { before, now };
}

const edit = (change) => (text) => { const d = JSON.parse(text); change(d); return JSON.stringify(d); };
const X = (from, to) => (text) => { const r = text.replace(from, to); assert.notEqual(r, text, String(from)); return r; };
const NODE = /<node id="n1"/;
const inNode = (xml) => X(/(<node id="n1"[^>]*>\s*<props[^>]*\/>)/, "$1" + xml);
/** Only in the component n1. */
const X1 = (from, to) => (text) => { const at = text.search(NODE); return text.slice(0, at) + X(from, to)(text.slice(at)); };

/** Files that an earlier version opened: what is changed, and what must be said about it. */
const ESS = {
  "attribute of a component": [X(NODE, '$& later="1"'), /「.*later/],
  "attribute of the design": [X("<design ", '<design later="1" '), /later/],
  "attribute of meta": [X('<meta title=', '<meta later="1" title='), /later/],
  "attribute of nodes": [X("<nodes>\n      <node id=\"node-form-root\"", '<nodes later="1">\n      <node id="node-form-root"'), /later/],
  "element in the design": [X(/(<design[^>]*>)/, "$1<later a='1'>x<b/> y</later>"), /later/],
  "element in a component": [inNode("<later><deep x=\"&lt;&amp;\">1 &lt; 2</deep></later>"), /later/],
  "element between components": [X(/<node id="n2"/, '<later/>$&'), /later/],
  "element in props": [X1(/<props ([^>]*)\/>/, "<props $1><later/></props>"), /later/],
  "comment": [inNode("<!-- note -->"), /註解/],
  "comment between components": [X(/<node id="n2"/, '<!-- note -->$&'), /註解/],
  "comment in a text": [X1(/<bddHint>/, "$&<!-- note -->"), /註解/],
  "stray text": [inNode("stray"), /文字/],
  "namespace of the design": [X("<design ", '<design xmlns="urn:x" '), /xmlns/],
  "prefix": [X(NODE, '$& xmlns:k="urn:k" k:later="1"'), /k:later/],
  "prefix from outside": [(t) => inNode("<k:later k:a=\"1\"/>")(X(/<(eluslotScene)/, '<$1 xmlns:k="urn:k"')(t)), /k:later/],
  "prefixed design": [(t) => X(/<design /, '<k:design xmlns:k="urn:k" ')(X("</design>", "</k:design>")(t)), /xmlns:k/],
  "design version 1.0": [X("<design ", '<design formatVersion="1.0" '), null],
  "design version in words": [X("<design ", '<design formatVersion="first" '), /格式版本/],
  "scene version 1.0": [X('formatVersion="1"', 'formatVersion="1.0"'), null],
  "scene version empty": [X('formatVersion="1"', 'formatVersion=""'), null],
  "other format": [X('<design format="eluslot.esui"', '<design format="later"'), /格式.*later/],
  "no type": [X1(/(<node id="n1") type="\w+"/, "$1"), /「.*類型/],
  "no id": [X(NODE, "<node"), /識別碼/],
  "two bddHints": [X1(/<bddHint>/, "<bddHint>FIRST</bddHint>$&"), /BDD/],
  "two meta": [X("<nodes>\n      <node id=\"node-form-root\"", '<meta title="Other" later="1"/><nodes>\n      <node id="node-form-root"'), /Other|標題/],
  "two nodes": [X(/<node id="n2"/, '</nodes><nodes>$&'), null],
  "two selections": [X("<selection>", "<selection>n6</selection>$&"), /選取/],
  "two props": [inNode('<props name="other" added="1"/>'), /name/],
  "bad prop": [X1(/(<prop name="list" encoding="json"><!\[CDATA\[)\[/, "$1"), /list/],
  "prop without a name": [inNode('<prop encoding="json">1</prop>'), /prop/],
  "prop that is not JSON": [inNode('<prop name="plain">text</prop>'), /plain/],
  "bad properties": [X1(/(<properties encoding="json"><!\[CDATA\[)\{/, "$1"), /屬性/],
  "bad guides": [X(/("v":)\[/, "$1["+"[,"), /參考線/],
  "bad extra": [inNode('<extra encoding="json">{</extra>'), /extra/],
  "accepted": [X("<product_pass>false", "<product_pass>true"), /未驗收/],
  "two designs": [X("</eluslotScene>", "<design><nodes/></design></eluslotScene>"), /design/],
  "unknown in the scene": [X("</eluslotScene>", "<later/><!-- c --></eluslotScene>"), /later/],
  "no design": [X(/<design[\s\S]*<\/design>/, ""), null],
};
const ESUI = {
  "unknown fields": [edit((d) => { d.later = { a: [1, null] }; d.meta.later = "x"; d.meta.guides.later = 1; d.nodes[1].later = [1]; }), /later/],
  "__proto__ as a field": [(t) => t.replace('"nodes":', '"__proto__": {"x": 1}, "nodes":'), /__proto__/],
  "other format": [edit((d) => { d.format = "later"; }), /格式.*later/],
  "version as text": [edit((d) => { d.formatVersion = "1.0"; }), null],
  "version null": [edit((d) => { d.formatVersion = null; }), null],
  "version 0": [edit((d) => { d.formatVersion = 0; }), /格式版本/],
  "no version": [edit((d) => { delete d.formatVersion; }), null],
  "list in a property": [edit((d) => { d.nodes[1].properties.options = ["a", "b"]; d.nodes[1].properties.o = { k: [1] }; }), /options/],
  "null everywhere": [edit((d) => { d.nodes[1].bddHint = d.nodes[1].tddHint = d.nodes[1].behaviorHints = d.nodes[1].properties = d.nodes[1].props = d.meta.title = d.meta.formSize = d.meta.gridSize = d.meta.guides = d.selection = d.product_pass = null; }), null],
  "no meta": [edit((d) => { delete d.meta; }), null],
  "meta null": [edit((d) => { d.meta = null; }), null],
  "meta is a list": [edit((d) => { d.meta = [1]; }), /meta/],
  "numbers as texts": [edit((d) => { d.meta.title = 5; d.nodes[1].bddHint = 7; d.nodes[1].behaviorHints = [1, null, "b"]; }), /標題/],
  "one hint": [edit((d) => { d.nodes[1].behaviorHints = "click"; }), null],
  "bad texts": [edit((d) => { d.nodes[1].tddHint = { a: 1 }; d.nodes[1].props = [1]; d.nodes[1].properties = "x"; }), /TDD/],
  "bad guides": [edit((d) => { d.meta.guides = { v: ["1", "x", 2], h: 5 }; }), /參考線/],
  "guides without h": [edit((d) => { delete d.meta.guides.h; }), null],
  "a component that is none": [edit((d) => { d.nodes.splice(1, 0, null, 5); }), /5/],
  "no id": [edit((d) => { delete d.nodes[1].id; }), /識別碼/],
  "no type": [edit((d) => { delete d.nodes[1].type; }), /類型/],
  "id as a number": [edit((d) => { d.nodes[1].id = 7; }), /識別碼/],
  "accepted": [edit((d) => { d.product_pass = true; }), /未驗收/],
  "no components": [edit((d) => { d.nodes = []; d.meta.formSize = null; }), null],
};
const REFUSED = {
  ess: {
    "newer design": [X("<design ", '<design formatVersion="2" '), /格式版本是 2/],
    "newer scene": [X('formatVersion="1"', 'formatVersion="2"'), /格式版本是 2/],
    "a real DTD": [X(/<eluslotScene/, "<!DOCTYPE eluslotScene>\n$&"), /DTD/],
    "entities": [X(/<eluslotScene/, '<!-- a --><!DOCTYPE eluslotScene [<!ENTITY a "b">]>\n$&'), /DTD/],
  },
  bundle: { "newer design": [edit((d) => { d.formatVersion = 1.1; }), /格式版本是 1.1/], "newer, as text": [edit((d) => { d.formatVersion = "2"; }), /格式版本是 2/] },
};

/** Ordinary values, which an earlier version could write too. */
function ordinary(p) {
  const doc = design(p, 2), flat = ["", "5", "Text", "中文", 3, -2.5, true];
  doc.nodes.forEach((n, i) => { n.properties = Object.fromEntries(Object.keys(n.properties).map((k, at) => [k, flat[(i + at) % flat.length]])); if (i) { n.props = { name: n.type, x: 1, y: 2, w: 8, h: 9, zIndex: i, on: true, o: { k: [1] }, list: [1] }; n.bddHint = "Given"; n.tddHint = "a b"; n.behaviorHints = ["click"]; } });
  return doc;
}
function written(kind, options) {
  const p = page({}, options);
  p.set(ordinary(p));
  return kind === "ess" ? p.toXml() : p.toJson();
}

test("all design files of the repository are in the list", () => {
  const names = execFileSync("git", ["ls-files"], { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 26 }).split("\n").filter((n) => /\.(ess|sgs|esui|sgui|sgendesign)$/.test(n));
  assert.deepEqual(names.filter((n) => !SAMPLES.includes(n)), []);
});

for (const rel of SAMPLES) test("the sample opens: " + rel, async () => {
  const { before, now } = await stillOpens(kindOf(rel), file(rel), rel);
  assert.equal(before.opened, true);
  assert.equal(now.opened, true);
});

test("what an earlier version wrote opens with everything it had", async () => {
  for (let shift = 0; shift < VALUES.length; shift += 1) for (const [kind, writer] of [["ess", "toXml"], ["bundle", "toJson"]]) {
    const p = page({}, { earlier });
    p.set(design(p, shift));
    await stillOpens(kind, p[writer](), kind + " " + shift);
  }
  for (const kind of ["ess", "bundle"]) assert.equal((await stillOpens(kind, written(kind, { earlier }), kind)).before.opened, true);
});

for (const [kind, cases] of [["ess", ESS], ["bundle", ESUI]]) for (const [name, [change, notice]] of Object.entries(cases)) {
  test(`.${kind}: ${name}: opens, says so, and keeps it or asks before the save`, async () => {
    for (const options of [{}, { earlier }]) {
      let text;
      try { text = change(written(kind, options)); } catch (e) { if (options.earlier) continue; throw e; }
      const { before, now } = await stillOpens(kind, text, name);
      assert.equal(before.opened, true, "opened before: " + before.error);
      const said = now.said.join("\n");
      if (notice) assert.match(said, notice); else assert.doesNotMatch(said, /介面設計：/);
      // Saved and opened again: the same, or it was in the list of the question.
      const first = content(now.doc());
      await now[kind].save();
      const asked = now.asked.flatMap((q) => q.items).join("\n");
      const again = await open(kind, now.files[REL[kind]]);
      assert.equal(again.opened, true, again.error);
      same(content(again.doc()), first, name);
      await again[kind].save();
      assert.deepEqual(again.asked, [], "nothing more to ask");
      if (/later|k:later|xmlns|註解|文字/.test(String(notice)) && !/格式/.test(String(notice))) {
        assert.ok(asked || /later|note|stray|urn:/.test(now.files[REL[kind]]), "kept or asked");
      }
    }
  });
}

test("the unknown parts of a .ess are in the file again, as they were", async () => {
  const changes = ["attribute of a component", "attribute of the design", "attribute of meta", "attribute of nodes", "element in the design", "element in a component", "element between components", "comment", "comment between components", "stray text", "namespace of the design", "prefix", "prefix from outside"];
  const wanted = { "attribute of a component": /<node id="n1"[^>]* later="1"/, "attribute of the design": /<design[^>]* later="1"/, "attribute of meta": /<meta title=[^>]* later="1"/, "attribute of nodes": /<nodes later="1">/, "element in the design": /<later a="1">x<b\/> y<\/later>/, "element in a component": /<later><deep x="&lt;&amp;">1 &lt; 2<\/deep><\/later>/, "element between components": /<later\/>/, comment: /<!-- note -->/, "comment between components": /<!-- note -->/, "stray text": /stray/, "namespace of the design": /<design[^>]* xmlns="urn:x"/, prefix: /<node id="n1"[^>]* k:later="1"/, "prefix from outside": /<k:later[^>]* k:a="1"/ };
  for (const name of changes) {
    const now = await open("ess", ESS[name][0](written("ess")));
    await now.ess.save();
    assert.deepEqual(now.asked, [], name);
    assert.match(now.files[REL.ess], wanted[name], name);
    parseXml(now.files[REL.ess]);
    // The other formats: .esui keeps it too, .sgendesign asks.
    delete now.files["scene/default.es"];
    delete now.files["scene/default.esml"];
    await now.bundle.save();
    assert.deepEqual(now.asked, [], name);
    const esui = await open("bundle", now.files[REL.bundle]);
    await esui.ess.save();
    assert.match(esui.files[REL.ess], wanted[name], name + " through .esui");
    now.asked.length = 0;
    await now.design.save();
    assert.equal(now.asked.length, 1, name);
    assert.match(now.asked[0].items.join(), /不認得/, name);
    assert.ok(REL.design in now.files, now.said.join());
  }
});

test("unknown fields of .esui survive .ess, and .sgendesign lists them", async () => {
  const now = await open("bundle", ESUI["unknown fields"][0](written("bundle")));
  await now.ess.save();
  const ess = await open("ess", now.files[REL.ess]);
  const doc = plain(ess.doc());
  assert.deepEqual([doc.later, doc.meta.later, doc.meta.guides.later, doc.nodes[1].later], [{ a: [1, null] }, "x", 1, [1]]);
  await ess.design.save();
  assert.match(ess.asked[0].items.join("\n"), /整份設計的 later[\s\S]*整份設計的 later[\s\S]*參考線[\s\S]*的 later/);
  assert.doesNotMatch(ess.files[REL.design], /later/);
  const refused = await open("design", edit((d) => { d.later = 1; })(ess.files[REL.design]));
  assert.match(refused.error, /不認得.*later/);
});

test("content that only looks like kept XML cannot change the file", async () => {
  const evil = [
    { attrs: { 'a="1"><product_pass>true</product_pass><x b': "1" }, inside: [] }, { attrs: { id: "other" }, inside: [] }, { attrs: {}, inside: [{ tag: "props", attrs: { name: "x" }, inside: [] }] },
    { attrs: {}, inside: [{ tag: "a><b", attrs: {}, inside: [] }] }, { attrs: {}, inside: [{ comment: "--><b/><!--" }] }, { attrs: {}, inside: [{ tag: "q:a", attrs: {}, inside: [] }] }, { attrs: {}, inside: "x" }, [1], "x", 5, null,
    { attrs: {}, inside: [{ tag: 'x/><selection>n9</selection><nodes><node id="evil"/></nodes><x', attrs: {}, inside: [] }] }, { attrs: {}, inside: [{ comment: '--><nodes><node id="evil"/></nodes><!--' }] }, { attrs: {}, inside: [{ tag: "nodes", attrs: {}, inside: [{ tag: "node", attrs: { id: "evil" }, inside: [] }] }] },
    { attrs: { a: "\u0001" }, inside: [] }, { attrs: {}, inside: [{ comment: "a", more: 1 }] }, { attrs: {}, inside: [{ tag: "a", attrs: {}, inside: [], more: 1 }] }, { attrs: {}, inside: [], nodes: { attrs: {}, inside: [] } },
    { attrs: {}, inside: ["\u0001"] }, { attrs: {}, inside: [{ tag: "a", attrs: {}, inside: [null] }] }, { attrs: {}, inside: [], more: 1 },
  ];
  for (const xmlExtra of evil) for (const inNode of [true, false]) {
    const p = page(), doc = ordinary(p);
    p.ready();
    (inNode ? doc.nodes[1] : doc).xmlExtra = xmlExtra;
    p.set(doc);
    await p.ess.save();
    const q = await open("ess", p.files[REL.ess]);
    assert.equal(q.opened, true);
    const node = plain(q.doc()).nodes[1], owner = inNode ? node : plain(q.doc());
    assert.deepEqual([q.doc().selection, q.doc().nodes.length], [doc.selection, doc.nodes.length]);
    assert.deepEqual([node.id, node.props.name, plain(q.doc()).product_pass], [doc.nodes[1].id, doc.nodes[1].props.name, false]);
    if (JSON.stringify(owner.xmlExtra) !== JSON.stringify(xmlExtra)) assert.match((p.asked[0] || { items: [] }).items.join(), /不認得/, JSON.stringify(xmlExtra));
  }
});

test("the rest of a component stays when one part is bad", async () => {
  const at = (doc) => plain(doc).nodes.find((n) => n.id === "n1");
  const good = at((await open("ess", written("ess"))).doc());
  for (const [name, left] of [["bad prop", (n) => { delete n.props.list; }], ["bad properties", (n) => { for (const k of Object.keys(n.properties)) n.properties[k] = ""; }]]) {
    const now = await open("ess", ESS[name][0](written("ess"))), want = plain(good);
    left(want);
    same(at(now.doc()), want, name);
    await now.ess.save();
    assert.equal(now.asked.length, 1, name);
  }
  const two = await open("ess", ESS["two bddHints"][0](written("ess")));
  assert.equal(at(two.doc()).bddHint, "FIRST\nGiven");
  const noId = plain((await open("ess", ESS["no id"][0](written("ess")))).doc());
  const ids = noId.nodes.map((n) => n.id);
  assert.equal(new Set(ids).size, ids.length);
  assert.ok(ids.every(Boolean));
  assert.equal(noId.nodes.length, plain((await open("ess", written("ess"))).doc()).nodes.length);
  const guides = plain((await open("bundle", ESUI["bad guides"][0](written("bundle")))).doc()).meta.guides;
  assert.deepEqual(guides, { v: [1, 2], h: [] });
  const options = plain((await open("bundle", ESUI["list in a property"][0](written("bundle")))).doc()).nodes[1].properties;
  assert.deepEqual([options.options, options.o], [["a", "b"], { k: [1] }]);
});

test("a list in a property of the editor is shown as JSON and kept without an edit", async () => {
  const p = page(), doc = ordinary(p), at = doc.nodes.findIndex((n) => n.type === "Dropdown");
  const key = p.kinds.Dropdown[0];
  doc.nodes[at].properties[key] = ["a", "b"];
  doc.selection = doc.nodes[at].id;
  p.set(doc);
  const el = p.made.desKindProps.kids.flatMap((l) => l.kids || []).find((e) => e["data-ui-prop"] === key);
  assert.equal(el.value, '["a","b"]');
  await p.design.save();
  assert.deepEqual(JSON.parse(p.files[REL.design]).nodes[at].properties[key], ["a", "b"]);
});

// ── A design that cannot be used, in a scene that can ───────────────────────
const BLOCKED = { ess: [REFUSED.ess["newer design"]], bundle: [...Object.values(REFUSED.bundle), [(t) => t.slice(0, 60), /損毀/], [() => "", /損毀/], [() => "[]", /損毀/], [edit((d) => { d.nodes = {}; }), /損毀/]] };

for (const kind of ["ess", "bundle"]) test(`.${kind}: a newer or damaged design leaves the rest of the scene usable and itself untouched`, async () => {
  for (const [change, why] of BLOCKED[kind]) {
    const text = change(written(kind)), section = (t) => (kind === "ess" ? /<design[\s\S]*<\/design>/.exec(t)[0] : t);
    const p = page({ ...filesFor(kind, text) });
    let arch = 0;
    p.box.applyArchDoc = () => { arch += 1; };
    await p[kind].load();
    assert.equal(arch, 1);
    assert.equal(p.blocked(), true);
    assert.match(p.said.join("\n"), why);
    assert.match(p.said.at(-1), /^介面設計/);
    assert.equal(JSON.stringify(content(p.doc()).nodes.map((n) => n.type)), '["Form"]');
    // A save of the rest: the design in the file is what it was, to the letter.
    await p[kind].save();
    assert.deepEqual(p.asked, []);
    assert.equal(section(p.files[REL[kind]]), section(text));
    assert.match(p.said.at(-1), /介面設計.*沒有/);
    assert.match(p.bad, why);
    // With changes in the editor: a question; cancel writes nothing.
    p.doc().nodes[0].props.name = "mine";
    p.edit();
    for (const answer of ["cancel", "rest"]) {
      const files = { ...p.files };
      p.answer = answer;
      await p[kind].save().then(() => assert.equal(answer, "rest"), (e) => { assert.equal(answer, "cancel"); assert.match(e.message, /已取消/); });
      assert.equal(p.asked.at(-1).focus, "cancel");
      assert.equal(section(p.files[REL[kind]]), section(text));
      if (answer === "cancel") assert.deepEqual(p.files, files);
      assert.deepEqual([p.dirty(), p.sceneDirty()], [true, true], "the changes are still not saved");
      assert.doesNotMatch(p.saved(), /mine/);
    }
    // The other form of the scene would have no design.
    const other = kind === "ess" ? "bundle" : "ess", files = { ...p.files };
    await assert.rejects(p[other].save(), /介面設計/);
    assert.deepEqual(p.files, files);
    // Its own file is free.
    await p.design.save();
    assert.ok(REL.design in p.files);
    // Repaired outside: everything works again.
    p.files[REL[kind]] = written(kind);
    await p[kind].load();
    assert.equal(p.blocked(), false);
    await p[other].save();
  }
});

test("the untouched design keeps prefixes that the scene declares", async () => {
  const text = X(/<eluslotScene/, '$& xmlns:k="urn:k"')(inNode("<k:later/><!-- <design> --><![CDATA[</design>]]>")(REFUSED.ess["newer design"][0](written("ess"))));
  const p = await open("ess", text);
  assert.equal(p.blocked(), true);
  await p.ess.save();
  parseXml(p.files[REL.ess]);
  const cut = (t) => t.slice(t.indexOf("<design "), t.lastIndexOf("</design>"));
  assert.equal(cut(p.files[REL.ess]), cut(text));
});

test("at the start of the App a scene with a newer design loads too", async () => {
  const p = page(filesFor("ess", REFUSED.ess["newer design"][0](written("ess"))));
  assert.equal(await p.restore(), "");
  assert.equal(p.blocked(), true);
});

test("a newer scene and a real DTD are refused, and the file stays", async () => {
  for (const name of ["newer scene", "a real DTD", "entities"]) {
    const [change, why] = REFUSED.ess[name], text = change(written("ess"));
    const p = await open("ess", text);
    assert.match(p.error, why);
    assert.equal(p.files[REL.ess], text);
    assert.equal(JSON.stringify(p.doc()), p.blank);
  }
  const inText = X(/<bddHint>[^<]*/, "<bddHint><![CDATA[<!DOCTYPE a>]]>")(written("ess"));
  const p = await open("ess", X(/<eluslotScene/, "<!-- <!DOCTYPE b> -->$&")(inText));
  assert.equal(p.opened, true, p.error);
});

/** The notice of a .ess or .esui, without what the unchanged file says. */
async function notice(kind, change) {
  const p = await open(kind, change(written(kind)));
  assert.equal(p.opened, true, p.error);
  p.answer = "cancel";
  await p[kind].save().catch(() => {});
  return { text: (p.said.find((m) => m.startsWith("介面設計：")) || ""), asked: p.asked.flatMap((q) => q.items), doc: plain(p.doc()) };
}
const KEPT = (what) => "介面設計：這一版不認得、會原樣保留的內容：" + what + "。";
const LEFT = (what) => "介面設計：沒有放進編輯器、存檔前會再詢問：" + what + "。";

test("every odd part is named once and exactly, and only what is lost is asked about", async () => {
  const W = "「Page」的", meta2 = (attrs, inside = "") => (t) => X(/(<meta title=[^>]*)>/, '$1 later="1">')(t).replace("<nodes>\n      <node id=\"node-form-root", "<meta" + attrs + ">" + inside + '</meta><nodes>\n      <node id="node-form-root');
  const cases = [
    ["ess", inNode("<later>a<![CDATA[b]]>&#13;</later>"), KEPT(W + " later")],
    ["ess", inNode("<later>{\"a\":1}</later><extra>{\"a\":1}</extra>"), KEPT(W + " later、" + W + " extra")],
    ["ess", inNode('<extra encoding="json">{"id":"x"}</extra>'), KEPT(W + " extra")],
    ["ess", inNode('<extra encoding="json">{"xmlExtra":1}</extra>'), KEPT(W + " extra")],
    ["ess", inNode('<extra encoding="json">{"a":1}</extra><extra encoding="json">{"a":2}</extra>'), KEPT(W + " extra、" + W + " a")],
    ["ess", X("</nodes>\n    <selection", '<extra encoding="json">{"a":1}</extra></nodes>\n    <selection'), KEPT("元件清單的 extra")],
    ["ess", (t) => inNode("<k:later/>")(X(/<eluslotScene/, '$& xmlns:k="urn:k"')(t)), KEPT(W + " k:later")],
    ["ess", (t) => inNode('<later k:a="1"/>')(X(/<eluslotScene/, '$& xmlns:k="urn:k"')(t)), KEPT(W + " later")],
    ["ess", (t) => inNode("<later/>")(X(/<eluslotScene/, '$& xmlns="urn:k"')(t)), KEPT(W + " later")],
    ["ess", inNode("<?later x?>"), LEFT(W + " 處理指令"), [W + " 處理指令"]],
    ["ess", X1("<behaviorHints>", '<behaviorHints later="1">'), LEFT(W + "行為提示的 later"), [W + "行為提示的 later"]],
    ["ess", X1('<prop name="list"', '<prop later="1" name="list"'), LEFT(W + " prop 的 later"), [W + " prop 的 later"]],
    ["ess", X("<selection>", '<selection later="1">'), LEFT("selection 的 later"), ["selection 的 later"]],
    ["ess", X(/<eluslotScene/, '$& later="1"'), LEFT("場景檔的 later"), ["場景檔的 later"]],
    ["ess", X('<meta savedAt', '<meta later="1" savedAt'), LEFT("場景檔的 meta 的 later"), ["場景檔的 meta 的 later"]],
    ["ess", X('formatVersion="1"', 'formatVersion="first"'), "介面設計：格式版本「first」看不懂，當成版本 1。"],
    ["ess", inNode("<properties>null</properties>"), ""],
    ["ess", inNode("<properties>[1]</properties>"), LEFT(W + "種類屬性（[1]）"), [W + "種類屬性（[1]）"]],
    ["ess", X1("</node>", '<bddHint/><bddHint encoding="json">null</bddHint></node>'), ""],
    ["ess", inNode('<extra encoding="json">{"scope":"x"}</extra>'), KEPT(W + " extra")],
    ["ess", inNode('<props on="false" name="Page"/>'), LEFT(W + "屬性 on（false）"), [W + "屬性 on（false）"]],
    ["ess", inNode('<prop name="on" encoding="json">5</prop>'), LEFT(W + "屬性 on（true）"), [W + "屬性 on（true）"]],
    ["ess", meta2(' later="2"'), "介面設計：沒有放進編輯器、存檔前會再詢問：整份設計的 later（2）；這一版不認得、會原樣保留的內容：整份設計的 later、整份設計的 later。", ["整份設計的 later（2）"]],
    ["ess", meta2("", '<guides encoding="json">{"v":[1],"h":[]}</guides>'), "介面設計：沒有放進編輯器、存檔前會再詢問：第二組參考線；這一版不認得、會原樣保留的內容：整份設計的 later。", ["第二組參考線"]],
    ["ess", meta2("", '<guides encoding="json">{</guides>'), "介面設計：沒有放進編輯器、存檔前會再詢問：參考線（不是完整的 JSON）；這一版不認得、會原樣保留的內容：整份設計的 later。", ["參考線（不是完整的 JSON）"]],
    ["ess", (t) => X(NODE, "<node")(X(/<node id="n2"/, "<node")(t)), "介面設計：「Page」沒有識別碼，已補上 node-1、「Dialog」沒有識別碼，已補上 node-2。"],
    ["bundle", edit((d) => { d.later = 1; }), KEPT("整份設計的 later")],
    ["bundle", edit((d) => { d.meta.later = 1; }), KEPT("整份設計的 later")],
    ["bundle", edit((d) => { d.meta.guides.later = 1; }), KEPT("參考線的 later")],
    ["bundle", edit((d) => { d.nodes[2].later = 1; }), KEPT(W + " later")],
    ["bundle", edit((d) => { d.nodes[2].xmlExtra = { attrs: {}, inside: ["x"] }; }), KEPT(W + " XML 內容")],
    ["bundle", edit((d) => { d.meta.guides = { v: [" ", "3", null], h: 5 }; }), LEFT("參考線 v 的  、參考線 h（5）"), ["參考線 v 的  ", "參考線 h（5）"]],
    ["bundle", edit((d) => { d.nodes[2].behaviorHints = { a: 1 }; }), LEFT(W + " 行為提示（{\"a\":1}）"), [W + " 行為提示（{\"a\":1}）"]],
    ["bundle", edit((d) => { d.nodes[2].behaviorHints = ["a", ["b"]]; }), LEFT(W + " 行為提示（[\"b\"]）"), [W + " 行為提示（[\"b\"]）"]],
    ["bundle", edit((d) => { d.nodes[2].type = "API"; d.nodes[2].properties.later = 1; }), LEFT("「Page」（API，不是介面元件）"), ["「Page」（API，不是介面元件）"]],
  ];
  const wrong = [];
  for (const [kind, change, text, asked = []] of cases) {
    const found = await notice(kind, change);
    if (JSON.stringify([found.text, found.asked]) !== JSON.stringify([text, asked])) wrong.push([found.text, found.asked, text, asked]);
  }
  assert.deepEqual(wrong, []);
  const hints = (await notice("bundle", edit((d) => { d.nodes[2].behaviorHints = [1, null, "b", true]; }))).doc.nodes[2].behaviorHints;
  assert.deepEqual(hints, ["1", "b", "true"]);
});

test("a design that is nested without end does not open; the rest does", async () => {
  const deep = (n) => edit((d) => { let v = 1; for (let i = 0; i < n; i += 1) v = [v]; d.nodes[1].props.deep = v; })(written("bundle"));
  assert.equal((await open("bundle", deep(150))).opened, true);
  const p = await open("bundle", deep(300));
  assert.equal(p.blocked(), true);
  assert.match(p.said.join(), /層數太多/);
});

test("the place of the design in the file is found in spite of quotes, comments and unfinished text", async () => {
  const blocked = REFUSED.ess["newer design"][0](inNode(`<later a='>"' b=">'"/>`)(written("ess")));
  const p = await open("ess", blocked);
  await p.ess.save();
  const cut = (t) => t.slice(t.indexOf("<design "), t.lastIndexOf("</design>"));
  assert.equal(cut(p.files[REL.ess]), cut(blocked));
  for (const text of ["<!-- open", "before <!-- open", "before <![CDATA[", "<a", "<![CDATA[", "<?xml ", "x"]) assert.match((await open("ess", text)).error, /無法解析/);
});

test("a design that is not loaded does not stay for the next scene", async () => {
  const text = REFUSED.ess["newer design"][0](written("ess"));
  for (const next of ["restore", "quiet"]) {
    const p = await open("ess", text);
    assert.equal(p.blocked(), true);
    for (const rel of Object.keys(p.files)) delete p.files[rel];
    if (next === "quiet") p.edit();
    await p[next]();
    assert.equal(p.blocked(), false, next);
  }
});

test("the host's reasons are shown in words", () => {
  const { reason } = page().box.DesignFiles;
  for (const [host, want] of [["DESIGN_CODEC_DUPLICATE_KEY:/a", /損毀（\/a 出現兩次/], ["DESIGN_CODEC_INVALID_FIELD:/a", /損毀（\/a）/], ["DESIGN_CODEC_RESOURCE_LIMIT:/a", /超過檔案能存的大小（\/a/], ["DESIGN_NUMBER_UNREPRESENTABLE:/a", /無法精確保存的數字（\/a/], ['invalid design format "x"', /不是設計檔/]]) assert.match(reason("settings: " + host), want);
  assert.equal(reason("other"), "other");
});

test("what a save would lose is in the list", async () => {
  const load = async () => { const p = page(); p.ready(); p.set(ordinary(p)); await p.ess.save(); return open("ess", p.files[REL.ess], { answer: "cancel" }); };
  const cases = [
    [(d) => { delete d.nodes[2].properties; }, /的屬性 /], [(d) => { d.nodes.pop(); }, /元件「/], [(d) => { d.nodes = []; }, /元件「/], [(d) => { delete d.selection; }, /選取/], [(d) => { d.nodes[2].tddHint = ""; }, /TDD 註記/],
    [(d) => { d.nodes[2].bddHint = "x"; }, /BDD 註記/], [(d) => { d.nodes[2].behaviorHints = []; }, /行為提示/], [(d) => { d.nodes[2].id = "x"; }, /識別碼/], [(d) => { d.nodes[2].type = "Label"; }, /類型/], [(d) => { d.nodes[2].parentId = null; }, /上層/],
    [(d) => { d.meta.guides.v = []; }, /參考線/], [(d) => { d.meta.guides.h = [9]; }, /參考線/], [(d) => { d.meta.gridSize = 8; }, /格距/], [(d) => { d.meta.formSize = "1x1"; }, /表單尺寸/], [(d) => { d.meta.targetStack = "x"; }, /目標技術/], [(d) => { d.meta.title = "x"; }, /標題/],
  ];
  for (const [change, want] of cases) {
    const p = await load(), lost = plain(p.doc());
    change(lost);
    assert.match(p.box.DesignFiles.differences(plain(p.doc()), lost).join("\n"), want);
  }
});

test("an edit of the TDD note and an unset grid", async () => {
  const p = page(), doc = ordinary(p);
  doc.selection = "n5";
  p.set(doc);
  p.made.desTdd.value = "changed\nnote";
  p.apply();
  const node = plain(p.doc()).nodes.find((n) => n.id === "n5");
  assert.deepEqual([node.tddHint, node.bddHint], ["changed\nnote", "Given"]);
  assert.equal(p.dirty(), true);
  const q = await open("bundle", edit((d) => { d.meta.gridSize = null; })(written("bundle")));
  assert.equal(q.doc().meta.gridSize, 8);
  const r = page(), blank = plain(r.blank());
  blank.meta.gridSize = null;
  assert.equal("gridSize" in r.box.DesignFiles.adopt(r.box.DesignFiles.take(blank), () => true, () => []).doc.meta, false);
});
