// PD-UI-WIZARD-ENTER-CLOSE-01: Enter in a single-line field means "next step", and the
// wizard ends run() and releases the host session exactly once however it is closed.
const { test } = require("node:test");
const assert = require("node:assert/strict");
// A page loads the wizard once and has one at a time; every test is a new page.
function newPage() {
  delete require.cache[require.resolve("./project-wizard-ui.js")];
  return require("./project-wizard-ui.js");
}

const tick = () => new Promise(setImmediate);
const FIRST_FIELD = ["name", "deliveryForm", "topology", "requirementIntent", "deliveryHost"];

// Minimal DOM: only what presentWizard touches, plus listeners and focus.
class El {
  constructor(tag, page) {
    Object.assign(this, { page, tagName: tag.toUpperCase(), style: {}, dataset: {}, className: "" });
    Object.assign(this, { children: [], parts: {}, listeners: {}, textContent: "", value: "", open: false });
  }
  setAttribute() {}
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  emit(type, event = {}) { for (const fn of this.listeners[type] || []) fn(event); }
  appendChild(c) { this.children.push(c); }
  focus() { this.page.focused = this; }
  set innerHTML(html) {
    this.html = html;
    this.children = [];
    for (const m of html.matchAll(/data-wiz="([^"]+)"/g)) {
      this.parts[m[1]] = Object.assign(new El("x", this.page), { dataset: { wiz: m[1] } });
    }
  }
  querySelector(sel) {
    const wiz = /data-wiz="([^"]+)"/.exec(sel);
    if (wiz) return this.parts[wiz[1]];
    const all = (this.parts.fields || this).children.flatMap((r) => r.children);
    const name = /data-field="([^"]+)"/.exec(sel);
    return (name ? all.find((e) => e.dataset.field === name[1]) : all[0]) || null;
  }
  showModal() { this.open = true; }
  // Like the browser: the close event comes later, and only if the dialog was open.
  close() {
    if (!this.open) return;
    this.open = false;
    setImmediate(() => this.emit("close"));
  }
  remove() {}
}

async function openWizard(t, reply = {}) {
  const calls = [];
  const page = {};
  let dialog;
  global.document = { createElement: (tag) => new El(tag, page), body: { appendChild: (d) => { dialog = d; } } };
  global.__TAURI__ = { core: { invoke: async (name, { args }) => {
    calls.push(name === "wizard_apply_step" ? args.step : name);
    if (reply[name]) return reply[name](args);
    if (name === "wizard_begin") return { token: "t" };
    if (name === "wizard_apply_step") return { validation: { ok: true }, view: {} };
    if (name === "wizard_commit") return { projectRoot: "C:/tmp/Demo" };
    return {};
  } } };
  t.after(() => { delete global.document; delete global.__TAURI__; });
  const outcome = { state: "pending" };
  newPage().run({ selection: "place-1", name: "Demo" }).then(
    (value) => Object.assign(outcome, { state: "resolved", value }),
    (error) => Object.assign(outcome, { state: "rejected", error })
  );
  await tick();
  calls.length = 0; // drop wizard_begin
  const field = (name) => dialog.querySelector(`[data-field="${name}"]`);
  const press = async (target, extra = {}) => {
    const event = { key: "Enter", target, prevented: false, preventDefault() { this.prevented = true; }, ...extra };
    dialog.emit("keydown", event);
    await tick();
    return event;
  };
  const part = (name) => dialog.parts[name];
  return { calls, page, outcome, dialog, field, press, part, step: () => Number(part("title").textContent[0]) };
}
const count = (calls, name) => calls.filter((c) => c === name).length;
function deferred() {
  const d = {};
  d.promise = new Promise((resolve, reject) => Object.assign(d, { resolve, reject }));
  return d;
}

test("wizard Enter: the markup has no form the browser could submit by itself", async (t) => {
  const { dialog } = await openWizard(t);
  assert.doesNotMatch(dialog.html, /<form/);
});

test("wizard Enter: walks steps 1 to 5 like the next button, focus follows, never creates", async (t) => {
  const w = await openWizard(t);
  for (let i = 0; i < 5; i += 1) {
    assert.equal(w.step(), i + 1);
    const event = await w.press(w.field(FIRST_FIELD[i]));
    assert.equal(event.prevented, true);
    if (i < 4) assert.equal(w.page.focused, w.field(FIRST_FIELD[i + 1]));
  }
  assert.equal(w.step(), 6);
  assert.equal(w.page.focused, w.part("preview"));
  assert.deepEqual(w.calls, ["basics", "delivery", "topology", "requirements", "technology-ui"]);
  // Even a text field on the last step must not create the project.
  await w.press(Object.assign(new El("input", w.page), { type: "text" }));
  assert.equal(w.calls.length, 5);
});

test("wizard Enter: a failed check stays on the step and shows the error", async (t) => {
  const w = await openWizard(t, {
    wizard_apply_step: () => ({ validation: { ok: false, invalidField: "name" }, view: {} }),
  });
  await w.press(w.field("name"));
  assert.equal(w.step(), 1);
  assert.match(w.part("status").textContent, /驗證未通過（name）/);
  assert.equal(w.calls.length, 1);
});

test("wizard Enter: textarea, checkbox, buttons, other keys and IME composition are left alone", async (t) => {
  const w = await openWizard(t);
  const name = w.field("name");
  const button = Object.assign(new El("button", w.page), { type: "button" });
  const checkbox = Object.assign(new El("input", w.page), { type: "checkbox" });
  const events = [
    await w.press(w.field("purpose")),
    await w.press(button),
    await w.press(checkbox),
    await w.press(name, { key: "a" }),
    await w.press(name, { isComposing: true }),
    await w.press(name, { keyCode: 229 }),
  ];
  assert.deepEqual(events.map((e) => e.prevented), events.map(() => false));
  assert.equal(w.calls.length, 0);
  await w.press(name); // composition finished
  assert.deepEqual(w.calls, ["basics"]);
});

test("wizard Enter: repeated presses during a request and a held key send nothing more", async (t) => {
  const gate = deferred();
  const w = await openWizard(t, {
    wizard_apply_step: () => gate.promise.then(() => ({ validation: { ok: true }, view: {} })),
  });
  const name = w.field("name");
  await w.press(name);
  await w.press(name);
  assert.deepEqual(w.calls, ["basics"]);
  gate.resolve();
  await tick();
  assert.equal(w.step(), 2);
  await w.press(w.field("deliveryForm"), { repeat: true });
  assert.deepEqual(w.calls, ["basics"]);
});

test("wizard close: any unexpected close ends run() and cancels once", async (t) => {
  const w = await openWizard(t);
  w.dialog.close();
  await tick();
  await tick();
  assert.deepEqual(w.outcome, { state: "resolved", value: null });
  assert.deepEqual(w.calls, ["wizard_cancel"]);
});

test("wizard close: cancel button and Esc still cancel once", async (t) => {
  for (const act of [(w) => w.part("cancel").onclick(), (w) => w.dialog.emit("cancel", { preventDefault() {} })]) {
    const w = await openWizard(t);
    act(w);
    act(w);
    await tick();
    await tick();
    assert.deepEqual(w.outcome, { state: "resolved", value: null });
    assert.deepEqual(w.calls, ["wizard_cancel"]);
  }
});

test("wizard close: closed while a step is being checked, it cancels afterwards and does not go on", async (t) => {
  const gate = deferred();
  const w = await openWizard(t, {
    wizard_apply_step: () => gate.promise.then(() => ({ validation: { ok: true }, view: {} })),
  });
  await w.press(w.field("name"));
  w.dialog.close();
  await tick();
  assert.equal(count(w.calls, "wizard_cancel"), 0);
  gate.resolve();
  await tick();
  await tick();
  assert.deepEqual(w.outcome, { state: "resolved", value: null });
  assert.deepEqual(w.calls, ["basics", "wizard_cancel"]);
});

async function toCreate(t, reply) {
  const w = await openWizard(t, reply);
  for (let i = 0; i < 5; i += 1) await w.part("next").onclick();
  w.calls.length = 0;
  w.part("next").onclick();
  await tick();
  return w;
}

test("wizard close: a finished creation reports the project and never cancels", async (t) => {
  for (const closeEarly of [false, true]) {
    const gate = deferred();
    const w = await toCreate(t, { wizard_commit: () => gate.promise });
    if (closeEarly) w.dialog.close();
    await tick();
    gate.resolve({ projectRoot: "C:/tmp/Demo" });
    await tick();
    await tick();
    assert.deepEqual(w.outcome, { state: "resolved", value: { status: "ok", path: "C:/tmp/Demo" } });
    assert.deepEqual(w.calls, ["preview", "wizard_prepare_preferences", "wizard_commit"]);
  }
});

test("wizard close: closed before the commit is sent, nothing is created", async (t) => {
  const gate = deferred();
  const w = await toCreate(t, { wizard_prepare_preferences: () => gate.promise });
  w.dialog.close();
  await tick();
  gate.resolve({});
  await tick();
  await tick();
  assert.deepEqual(w.outcome, { state: "resolved", value: null });
  assert.deepEqual(w.calls, ["preview", "wizard_prepare_preferences", "wizard_cancel"]);
});

test("wizard close: a creation that fails after the close is reported, not shown as cancelled", async (t) => {
  const gate = deferred();
  const w = await toCreate(t, { wizard_commit: () => gate.promise });
  w.dialog.close();
  await tick();
  gate.reject(new Error("PartialProjectCreated"));
  await tick();
  await tick();
  assert.equal(w.outcome.state, "rejected");
  assert.match(String(w.outcome.error), /PartialProjectCreated/);
  assert.equal(count(w.calls, "wizard_cancel"), 1);
});
