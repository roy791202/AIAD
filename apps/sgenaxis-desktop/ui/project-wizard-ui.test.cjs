// R-M01-01 (REQ-03, DEC-8): the six wizard steps carry the REQ-03 names, in order,
// wherever the UI shows them. Internal step keys and patch shape stay unchanged.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const wizard = require("./project-wizard-ui.js");

const REQ03_NAMES = ["基本資料", "交付環境", "運作方式", "工具需求", "技術與 UI UX", "預覽與建立"];
const STEP_KEYS = ["basics", "delivery", "topology", "requirements", "technology-ui", "preview"];
const EXPECTED_TITLES = REQ03_NAMES.map((name, i) => `${i + 1}／6 ${name}`);
const VIEW = { name: "Demo", purpose: "p", deliveryCount: 1, topology: "single-crate", requirementCount: 2 };

// Minimal DOM: only what presentWizard touches.
class El {
  constructor(tag) {
    this.tag = tag;
    this.style = {};
    this.dataset = {};
    this.attrs = {};
    this.children = [];
    this.parts = {};
    this.textContent = "";
    this.value = "";
  }
  setAttribute(k, v) { this.attrs[k] = v; }
  addEventListener() {}
  appendChild(c) { this.children.push(c); }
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

async function openWizard(t, view = () => VIEW) {
  const calls = [];
  let dialog;
  global.document = {
    createElement: (tag) => new El(tag),
    body: { appendChild: (el) => { dialog = el; } },
  };
  global.__TAURI__ = {
    core: {
      invoke: async (name, { args }) => {
        calls.push({ name, args });
        if (name === "wizard_begin") return { token: "t" };
        if (name === "wizard_apply_step") return { validation: { ok: true }, view: view(args) };
        return {};
      },
    },
  };
  t.after(() => { delete global.document; delete global.__TAURI__; });
  const done = wizard.run({ selection: "place-1", name: "Demo" });
  await new Promise(setImmediate);
  return { calls, done, part: (name) => dialog.parts[name], dialog };
}

test("R-M01-01 step titles match the REQ-03 names in order", () => {
  assert.deepEqual(wizard.STEPS.map((s) => s.title), EXPECTED_TITLES);
});

test("R-M01-01 the dialog heading shows the REQ-03 name on every step, forward and back", async (t) => {
  const { calls, done, part } = await openWizard(t);
  const forward = [part("title").textContent];
  for (let i = 1; i < 6; i += 1) {
    await part("next").onclick();
    forward.push(part("title").textContent);
  }
  assert.deepEqual(forward, EXPECTED_TITLES);

  const back = [part("title").textContent];
  for (let i = 1; i < 6; i += 1) {
    part("back").onclick();
    back.push(part("title").textContent);
  }
  assert.deepEqual(back, [...EXPECTED_TITLES].reverse());

  await part("cancel").onclick();
  assert.equal(await done, null);
  assert.deepEqual(
    calls.filter((c) => c.name === "wizard_apply_step").map((c) => c.args.step),
    STEP_KEYS.slice(0, 5)
  );
});

test("R-M01-01 the preview summary labels steps 2 to 4 with the REQ-03 names", () => {
  const lines = wizard.previewText(VIEW).split("\n");
  assert.deepEqual(lines.slice(2, 5), ["交付環境：1 個", "運作方式：single-crate", "工具需求：2 項"]);
});

test("R-M01-01 renaming keeps the internal step keys and patch fields", () => {
  assert.deepEqual(wizard.STEPS.map((s) => s.key), STEP_KEYS);
  assert.deepEqual(wizard.buildPatch("topology", { topology: "single-crate" }), { topology: "single-crate" });
  assert.deepEqual(wizard.buildPatch("requirements", { requirementIntent: "i", requirementAcceptance: "a" }), {
    requirementIntent: "i",
    requirementAcceptance: "a",
  });
});

test("PD-P1-M01-WIZARD-RENAME-01 the confirm page shows the folder of the last name", async (t) => {
  // Like the host: the folder is a fact of its answer, the UI does not put it together.
  let name = "Demo";
  const host = ({ patch }) => {
    if (patch.name !== undefined) name = patch.name;
    return { ...VIEW, name, locationPreview: `C:\\from-host\\${name}` };
  };
  const { calls, done, part, dialog } = await openWizard(t, host);
  for (const [i, wanted] of ["Demo", "Second", "Third", "Demo"].entries()) {
    if (i) for (let n = 0; n < 5; n += 1) part("back").onclick();
    dialog.querySelector('[data-field="name"]').value = ` ${wanted} `;
    for (let n = 0; n < 5; n += 1) await part("next").onclick();
    const shown = part("preview").textContent.split("\n");
    assert.ok(shown.includes(`名稱：${wanted}`), shown.join("|"));
    assert.ok(shown.includes(`建立位置：C:\\from-host\\${wanted}`), shown.join("|"));
  }
  const names = calls.filter((c) => c.args.step === "basics").map((c) => c.args.patch.name);
  assert.deepEqual(names, ["Demo", "Second", "Third", "Demo"]);
  await part("cancel").onclick();
  await done;
});

test("PD-P1-M01-WIZARD-RENAME-01 the name field says that it also names the folder", () => {
  const field = wizard.STEPS[0].fields.find((f) => f.name === "name");
  assert.match(field.label, /專案名稱.*必填/);
  assert.match(field.label, /資料夾/);
});
