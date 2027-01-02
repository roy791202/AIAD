// PD-DESIGN-FILE-LOSS-01: a design keeps every value through .sgendesign, .esui and .ess.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { page, design, plain, content, same, read, REL, FORMATS, VALUES } = require("./design-files-harness.cjs");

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

test("a damaged or newer .sgendesign is refused in words, and the file stays", async () => {
  const p0 = page();
  p0.set(design(p0, 0));
  await p0.design.save();
  const good = p0.files[REL.design], edit = (change) => (text) => { const d = JSON.parse(text); change(d); return JSON.stringify(d); };
  for (const [change, why] of [
    [edit((d) => { d.later = 1; }), /不認得.*later/], [edit((d) => { d.meta.later = 1; }), /不認得.*meta\/later/], [edit((d) => { d.nodes[1].later = 1; }), /不認得.*nodes\/1\/later/],
    [edit((d) => { d.formatVersion = 2; }), /格式版本是 2/], [(t) => t.slice(0, 40), /損毀/], [edit((d) => { d.product_pass = true; }), /不能代表驗收/],
  ]) {
    const text = change(good), p = page({ [REL.design]: text }), before = plain(p.doc());
    await p.design.load();
    const err = p.said.join("\n");
    assert.match(err, why);
    assert.match(err, /^開啟失敗：[\u4e00-\u9fff]/);
    assert.equal(p.files[REL.design], text);
    assert.deepEqual(plain(p.doc()), before, "the editor keeps what it had");
  }
});

test("a scene that is no XML any more cannot be opened or saved over", async () => {
  const text = page().toXml().slice(0, -30), p = page({ [REL.ess]: text });
  assert.match(await p.restore(), /無法解析/);
  await assert.rejects(p.ess.save(), /無法解析/);
  assert.equal(p.files[REL.ess], text);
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
