// PD-P1-M01-WIZARD-RECOVER-01: what the wizard shows and offers when the project cannot be
// created, or when nobody knows whether it was.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const wizard = require("./project-wizard-ui.js");
// A page loads the wizard once and has one at a time; every test is a new page.
function newPage() {
  delete require.cache[require.resolve("./project-wizard-ui.js")];
  return require("./project-wizard-ui.js");
}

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

// A host that remembers its wizards: the location comes from the parent of the token.
async function open(t, reply = {}) {
  const calls = [];
  const parents = {};
  let dialog;
  global.document = { createElement: (tag) => new El(tag), body: { appendChild: (d) => { dialog = d; } } };
  global.alert = (text) => calls.push({ name: "alert", args: text });
  global.__TAURI__ = { core: { invoke: async (name, payload) => {
    const args = payload && payload.args;
    calls.push({ name, args });
    if (reply[name]) {
      const answer = await reply[name](args, calls.filter((c) => c.name === name).length);
      if (answer !== undefined) return answer;
    }
    if (name === "wizard_begin") {
      const token = `t${Object.keys(parents).length + 1}`;
      parents[token] = { first: "C:\\first", second: "D:\\other" }[args.selection];
      return { token };
    }
    if (name === "wizard_apply_step") {
      return { validation: { ok: true }, view: { name: "Demo", locationPreview: `${parents[args.token]}\\Demo` } };
    }
    if (name === "wizard_commit") return { projectRoot: `${parents[args.token]}\\Demo` };
    if (name === "host_pick_project_directory") return { status: "ok", path: "D:\\other", selection: "second" };
    return {};
  } } };
  t.after(() => { delete global.document; delete global.__TAURI__; delete global.alert; });
  const outcome = { state: "pending" };
  newPage().run({ selection: "first", name: "Demo" }).then(
    (value) => Object.assign(outcome, { state: "resolved", value }),
    (error) => Object.assign(outcome, { state: "rejected", error })
  );
  await settle();
  const part = (name) => dialog.parts[name];
  const w = {
    calls, outcome, part,
    status: () => part("status").textContent,
    count: (name) => calls.filter((c) => c.name === name).length,
    field: (name) => dialog.querySelector(`[data-field="${name}"]`),
    click: async (name) => { part(name).onclick(); await settle(); },
    toLast: async () => { for (let i = 0; i < 5; i += 1) await w.click("next"); },
  };
  return w;
}

const failure = (code, message) => () => Promise.reject({ code, message });
const plain = (text) => assert.doesNotMatch(text, /Error|undefined|\[object|步驟失敗/);

test("recover: a failure of the host is shown as it is, and creating again works", async (t) => {
  const said = "磁碟空間不足。\n這次建立的都已清除。";
  const w = await open(t, { wizard_commit: (_, n) => (n === 1 ? failure("failed", said)() : undefined) });
  await w.toLast();
  await w.click("next");
  assert.equal(w.status(), said);
  assert.equal(w.outcome.state, "pending");
  assert.equal(w.part("next").disabled, false);
  assert.equal(w.count("wizard_commit"), 1, "never sent again by itself");
  await w.click("next");
  assert.deepEqual(w.outcome, { state: "resolved", value: { status: "ok", path: "C:\\first\\Demo" } });
});

test("recover: an unusable name shows what is wrong with it", async (t) => {
  const message = "專案名稱不能包含這些字元：/。";
  const w = await open(t, {
    wizard_apply_step: () => ({ validation: { ok: false, invalidField: "name", message }, view: {} }),
  });
  await w.click("next");
  assert.equal(w.status(), message);
  assert.match(w.part("title").textContent, /^1／6/);
});

for (const [what, reply] of [
  ["the connection fails", () => Promise.reject(new Error("ipc closed"))],
  ["the connection fails with a text", () => Promise.reject("ipc closed")],
  ["the host has finished with this wizard", failure("session-ended", "這次的精靈已經結束。")],
]) {
  test(`recover: ${what}: the project may exist, and nothing is sent again`, async (t) => {
    const w = await open(t, { wizard_commit: reply });
    await w.toLast();
    await w.click("next");
    assert.match(w.status(), /專案可能已經建立/);
    assert.ok(w.status().includes("C:\\first\\Demo"), w.status());
    assert.equal(w.count("wizard_commit"), 1);
    assert.equal(w.outcome.state, "pending");
    // Leaving now is not "cancelled": the caller gets to know where to look.
    await w.click("cancel");
    assert.equal(w.outcome.state, "rejected");
    assert.match(String(w.outcome.error), /^專案可能已經建立/);
    assert.ok(String(w.outcome.error).includes("C:\\first\\Demo"));
  });
}

test("recover: no answer for a minute counts as a lost answer", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const w = await open(t, { wizard_commit: () => new Promise(() => {}) });
  await w.toLast();
  await w.click("next");
  t.mock.timers.tick(59_000);
  await settle();
  assert.equal(w.part("next").disabled, true);
  t.mock.timers.tick(1_000);
  await settle();
  assert.match(w.status(), /專案可能已經建立/);
  assert.equal(w.part("next").disabled, false);
  assert.equal(w.count("wizard_commit"), 1);
});

test("recover: an answer in time leaves no timer behind", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const w = await open(t, { wizard_commit: failure("failed", "磁碟空間不足。") });
  await w.toLast();
  await w.click("next");
  t.mock.timers.tick(120_000);
  await settle();
  assert.equal(w.status(), "磁碟空間不足。");
});

test("recover: before anything can be created, no answer means there is no project", async (t) => {
  for (const command of ["wizard_apply_step", "wizard_prepare_preferences"]) {
    const w = await open(t, { [command]: (_, n) => (n === 1 ? Promise.reject(new Error("ipc")) : undefined) });
    for (let i = 0; i < 7 && !w.status(); i += 1) await w.click("next");
    plain(w.status());
    assert.match(w.status(), /還沒有建立專案/);
    assert.equal(w.count("wizard_commit"), 0);
    await w.click("cancel");
    assert.deepEqual(w.outcome, { state: "resolved", value: null });
  }
});

test("recover: a wizard that cannot start says why", async (t) => {
  const w = await open(t, { wizard_begin: failure("failed", "系統無法產生識別碼。") });
  assert.deepEqual(w.calls.at(-1), { name: "alert", args: "無法開始新專案精靈：系統無法產生識別碼。" });
});

test("recover: another place can be chosen on the last step, everything filled in stays", async (t) => {
  const w = await open(t, { wizard_commit: ({ token }) => (token === "t1" ? failure("folder-taken", "已經存在。")() : undefined) });
  assert.equal(w.part("relocate").style.display, "none");
  w.field("name").value = " Demo ";
  await w.click("next");
  w.field("deliveryForm").value = "desktop";
  await w.click("next");
  w.field("topology").value = "single-crate";
  await w.click("next");
  await w.click("next");
  await w.click("next");
  assert.notEqual(w.part("relocate").style.display, "none");
  await w.click("next");
  const from = w.calls.length;
  await w.click("relocate");
  const calls = w.calls.slice(from).map(({ name, args }) => [name, args]);
  const step = (key, patch) => ["wizard_apply_step", { token: "t2", step: key, patch }];
  assert.deepEqual(calls, [
    ["host_pick_project_directory", undefined],
    ["wizard_begin", { locationKind: "new", selection: "second", name: "Demo", purpose: "" }],
    step("basics", { name: "Demo", purpose: "" }),
    step("delivery", { deliveryForm: "desktop", deliveryPlatform: "", deliveryLanguage: "", deliveryFramework: "", deliveryHasUi: null }),
    step("topology", { topology: "single-crate" }),
    step("requirements", { requirementIntent: "", requirementAcceptance: "" }),
    step("technology-ui", { deliveryHost: "", deliveryHostVersion: "", deliveryToolchain: "" }),
    ["wizard_cancel", { token: "t1" }],
  ]);
  assert.match(w.part("preview").textContent, /建立位置：D:\\other\\Demo/);
  assert.equal(w.status(), "");
  await w.click("next");
  assert.deepEqual(w.outcome.value, { status: "ok", path: "D:\\other\\Demo" });
});

test("recover: a place that was not chosen or does not work leaves the wizard as it was", async (t) => {
  const bad = { code: "failed", message: "這個位置不能用。" };
  for (const [reply, said] of [
    [{ host_pick_project_directory: () => ({ status: "cancelled", path: "" }) }, /^$/],
    [{ host_pick_project_directory: () => ({ status: "error", path: "", message: "不是有效目錄" }) }, /不是有效目錄/],
    [{ host_pick_project_directory: () => Promise.reject(new Error("ipc")) }, /位置沒有改變/],
    [{ wizard_begin: (_, n) => (n === 2 ? Promise.reject(bad) : undefined) }, /這個位置不能用/],
    [{ wizard_apply_step: ({ token }) => (token === "t2" ? Promise.reject(bad) : undefined) }, /這個位置不能用/],
  ]) {
    const w = await open(t, reply);
    await w.toLast();
    await w.click("relocate");
    assert.match(w.status(), said);
    plain(w.status());
    assert.match(w.part("preview").textContent, /建立位置：C:\\first\\Demo/);
    const dropped = w.calls.filter((c) => c.name === "wizard_cancel").map((c) => c.args.token);
    assert.deepEqual(dropped, reply.wizard_apply_step ? ["t2"] : []);
    await w.click("next");
    assert.deepEqual(w.outcome.value, { status: "ok", path: "C:\\first\\Demo" });
  }
});

test("recover: a second click while the project is being created does nothing", async (t) => {
  let finish;
  const w = await open(t, { wizard_commit: () => new Promise((resolve) => { finish = resolve; }) });
  await w.toLast();
  await w.click("next");
  for (const button of ["next", "relocate", "cancel", "back"]) {
    assert.equal(w.part(button).disabled, true, button);
    await w.click(button);
  }
  assert.equal(w.count("wizard_commit"), 1);
  assert.equal(w.count("host_pick_project_directory"), 0);
  finish({ projectRoot: "C:\\first\\Demo" });
  await settle();
  assert.equal(w.outcome.value.path, "C:\\first\\Demo");
});

test("session: the hint about a possible project stays until the host clearly says something else", async (t) => {
  const ended = failure("session-ended", "這次的精靈已經結束。");
  for (const later of [ended, () => Promise.reject(new Error("ipc")), failure("failed", "磁碟空間不足。")]) {
    let sent = 0;
    const w = await open(t, {
      wizard_commit: () => { sent += 1; return Promise.reject(new Error("ipc closed")); },
      wizard_apply_step: () => (sent ? later() : undefined),
    });
    await w.toLast();
    await w.click("next");
    const hint = w.status();
    assert.match(hint, /^專案可能已經建立在「C:\\first\\Demo」/);
    await w.click("next");
    if (later === ended || !/磁碟/.test(w.status())) assert.equal(w.status(), hint);
    else assert.equal(w.status(), "磁碟空間不足。");
    // Also with another name in the first step: the place is the one that was asked for.
    for (let i = 0; i < 5; i += 1) await w.click("back");
    w.field("name").value = "Second";
    await w.click("next");
    assert.equal(/C:\\first\\Demo/.test(w.status()), !/磁碟/.test(w.status()));
    assert.equal(sent, 1);
    await w.click("cancel");
    await w.click("discard"); // the changed name is something filled in
    assert.equal(String(w.outcome.error), hint);
  }
});

test("session: a hint also survives a place that could not be changed", async (t) => {
  const w = await open(t, {
    wizard_commit: () => Promise.reject(new Error("ipc closed")),
    host_pick_project_directory: () => Promise.reject(new Error("ipc closed")),
  });
  await w.toLast();
  await w.click("next");
  const hint = w.status();
  await w.click("relocate");
  assert.equal(w.status(), "位置沒有改變。" + hint);
});

test("session: a creation that answers late keeps the first hint", async (t) => {
  let sent = 0;
  const w = await open(t, {
    wizard_commit: () => { sent += 1; return sent === 1 ? Promise.reject(new Error("ipc closed")) : failure("session-ended", "這次的精靈已經結束。")(); },
  });
  await w.toLast();
  await w.click("next");
  const hint = w.status();
  for (let i = 0; i < 5; i += 1) await w.click("back");
  w.field("name").value = "Second";
  for (let i = 0; i < 6; i += 1) await w.click("next");
  assert.equal(sent, 2);
  assert.equal(w.status(), hint);
});

test("session: without a selection there is no wizard", async (t) => {
  const w = await open(t, { host_pick_project_directory: () => ({ status: "ok", path: "D:\\other", message: "已選取目錄", selection: null }) });
  await w.toLast();
  await w.click("relocate");
  assert.equal(w.status(), "這個位置不能用。請再選一次。");
  assert.equal(w.count("wizard_begin"), 1);
  assert.equal(await wizard.run({ parent: "C:\\first", name: "Demo" }), null);
  assert.equal(w.count("wizard_begin"), 1);
  assert.match(w.calls.at(-1).args, /選擇資料夾/);
});
