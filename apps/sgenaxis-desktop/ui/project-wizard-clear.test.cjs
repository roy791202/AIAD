// PD-P1-M01-WIZARD-CLEAR-01: what the user takes back in the wizard is taken back at the host.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const wizard = require("./project-wizard-ui.js");

const settle = async () => { for (let i = 0; i < 6; i += 1) await new Promise(setImmediate); };

// Minimal DOM: only what presentWizard touches.
class El {
  constructor(tag) {
    Object.assign(this, { tagName: tag.toUpperCase(), style: {}, dataset: {}, listeners: {} });
    Object.assign(this, { children: [], parts: {}, textContent: "", value: "", className: "" });
  }
  setAttribute() {}
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  appendChild(c) { this.children.push(c); }
  focus() {}
  set innerHTML(html) {
    this.children = [];
    for (const m of html.matchAll(/data-wiz="([^"]+)"/g)) this.parts[m[1]] = new El(m[1]);
  }
  querySelector(sel) {
    const wiz = /data-wiz="([^"]+)"/.exec(sel);
    if (wiz) return this.parts[wiz[1]];
    const name = /data-field="([^"]+)"/.exec(sel)[1];
    return this.parts.fields.children.flatMap((r) => r.children).find((e) => e.dataset.field === name) || null;
  }
  showModal() {}
  close() {}
  remove() {}
}

const NEED_INTENT = "已填驗收標準，但沒有填需求意圖。";

// Like the host: it only changes what it is sent, for each wizard on its own.
async function open(t, reply = {}) {
  const drafts = {};
  const calls = [];
  let dialog;
  global.document = { createElement: (tag) => new El(tag), body: { appendChild: (d) => { dialog = d; } } };
  global.alert = () => {};
  global.__TAURI__ = { core: { invoke: async (name, payload) => {
    const args = payload && payload.args;
    calls.push({ name, args });
    if (reply[name]) return reply[name](args);
    if (name === "wizard_begin") {
      const token = `t${Object.keys(drafts).length + 1}`;
      drafts[token] = {};
      return { token };
    }
    if (name === "wizard_apply_step") {
      const draft = Object.assign(drafts[args.token], args.patch);
      const lost = args.step === "requirements" && draft.requirementAcceptance && !draft.requirementIntent;
      const validation = lost ? { ok: false, invalidField: "requirementIntent", message: NEED_INTENT } : { ok: true };
      return { validation, view: { ...draft, locationPreview: "C:\\x" } };
    }
    if (name === "host_pick_project_directory") return { status: "ok", path: "D:\\other", selection: "second" };
    return { projectRoot: "C:\\x" };
  } } };
  t.after(() => { delete global.document; delete global.__TAURI__; delete global.alert; });
  const outcome = {};
  wizard.run({ selection: "first", name: "Demo" }).then((value) => Object.assign(outcome, { value }), (error) => Object.assign(outcome, { error }));
  await settle();
  const part = (name) => dialog.parts[name];
  const click = async (name) => { part(name).onclick(); await settle(); };
  const go = async (key) => {
    const at = () => wizard.STEPS.findIndex((s) => s.title === part("title").textContent);
    const to = wizard.STEPS.findIndex((s) => s.key === key);
    while (at() > to) await click("back");
    while (at() < to) await click("next");
  };
  const set = async (name, value) => {
    await go(wizard.STEPS.find((s) => s.fields.some((f) => f.name === name)).key);
    const el = dialog.querySelector(`[data-field="${name}"]`);
    if (typeof value === "boolean") el.checked = value;
    else el.value = value;
  };
  const token = () => calls.filter((c) => c.name === "wizard_apply_step").at(-1).args.token;
  return { drafts, calls, outcome, part, click, go, set, draft: () => drafts[token()], title: () => part("title").textContent };
}

const FIELDS = wizard.STEPS.flatMap((s) => s.fields).filter((f) => f.name !== "name");
const isBox = (f) => f.type === "checkbox";
const old = (f) => (isBox(f) ? true : `old ${f.name}`);
const empty = (f) => (isBox(f) ? false : "");
const unset = (f) => (isBox(f) ? null : "");
const fill = async (w) => { for (const f of FIELDS) await w.set(f.name, old(f)); };
const FULL = Object.fromEntries([["name", "Demo"], ...FIELDS.map((f) => [f.name, old(f)])]);

for (const f of FIELDS.filter((f) => f.name !== "requirementIntent")) {
  test(`clear: ${f.name} is taken back, changed and filled again`, async (t) => {
    const w = await open(t);
    await fill(w);
    await w.go("preview");
    assert.deepEqual(w.draft(), FULL);
    const steps = [[empty(f), unset(f)], [isBox(f) ? true : "again", isBox(f) ? true : "again"], [isBox(f) ? false : "  ", unset(f)]];
    for (const [shown, sent] of steps) {
      await w.set(f.name, shown);
      await w.go("preview");
      assert.deepEqual(w.draft(), { ...FULL, [f.name]: sent });
    }
    await w.click("next");
    assert.equal(w.outcome.value.status, "ok");
  });
}

test("clear: everything taken back, and it stays so in another place", async (t) => {
  let fail = true;
  const w = await open(t, { wizard_commit: () => (fail ? Promise.reject({ code: "failed", message: "滿了" }) : { projectRoot: "D:\\other" }) });
  await fill(w);
  await w.go("preview");
  for (const f of [...FIELDS].reverse()) await w.set(f.name, empty(f));
  await w.go("preview");
  const nothing = Object.fromEntries([["name", "Demo"], ...FIELDS.map((f) => [f.name, unset(f)])]);
  assert.deepEqual(w.draft(), nothing);
  await w.click("next");
  assert.equal(w.part("status").textContent, "滿了");
  await w.click("relocate");
  assert.deepEqual(Object.keys(w.drafts), ["t1", "t2"]);
  assert.deepEqual(w.draft(), nothing);
  // Back and forward again changes nothing.
  await w.go("basics");
  await w.go("preview");
  assert.deepEqual(w.draft(), nothing);
  fail = false;
  await w.click("next");
  assert.equal(w.outcome.value.path, "D:\\other");
});

test("clear: acceptance without intent stops at its step and keeps the text", async (t) => {
  const w = await open(t);
  await w.set("requirementAcceptance", "a\nb");
  const title = w.title();
  await w.click("next");
  assert.equal(w.title(), title);
  assert.equal(w.part("status").textContent, NEED_INTENT);
  // Elsewhere it does not get in the way.
  await w.go("basics");
  await w.go("requirements");
  await w.click("next");
  assert.equal(w.title(), title);
  assert.equal(w.part("fields").children[1].children[0].value, "a\nb");
  await w.set("requirementIntent", "i");
  await w.go("preview");
  assert.equal(w.draft().requirementIntent, "i");
  assert.equal(w.draft().requirementAcceptance, "a\nb");
  // Or without both.
  await w.set("requirementIntent", "");
  await w.set("requirementAcceptance", "");
  await w.go("preview");
  assert.equal(w.draft().requirementIntent + w.draft().requirementAcceptance, "");
});
