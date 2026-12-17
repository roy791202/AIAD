#!/usr/bin/env node
// Native WebView2 verification of project preferences (SET08-SET14 subset) without screen coordinates.
// Drives the REAL Tauri window through WebView2 remote debugging (CDP) and the REAL IPC/FS.
// Isolated: temp LOCALAPPDATA + WebView2 user-data folder + temp project dirs. Writes nothing to the repo
// except the evidence files under --out. Usage:
//   node scripts/native_cdp_prefs_verify.cjs --exe <path-to-exe> --out <evidence-dir> [--port 9333]
"use strict";
const fs = require("fs");
const os = require("os");
const path = require("path");
const crypto = require("crypto");
const { spawn, spawnSync } = require("child_process");

const arg = (name, dflt) => { const i = process.argv.indexOf("--" + name); return i > 0 ? process.argv[i + 1] : dflt; };
const EXE = arg("exe"), OUT = arg("out"), PORT = Number(arg("port", "9333"));
if (!EXE || !OUT) { console.error("usage: --exe <exe> --out <dir> [--port N]"); process.exit(2); }
fs.mkdirSync(OUT, { recursive: true });

const TMP = fs.mkdtempSync(path.join(os.tmpdir(), "sgenaxis-native-"));
const LOCAL = path.join(TMP, "localappdata"), WV2 = path.join(TMP, "wv2"), PA = path.join(TMP, "projectA"), PB = path.join(TMP, "projectB");
for (const d of [LOCAL, WV2, PA, PB]) fs.mkdirSync(d, { recursive: true });

const results = [];
const record = (id, pass, detail) => { results.push({ id, pass: pass === null ? "INCONCLUSIVE" : pass ? "PASS" : "FAIL", detail }); console.log(`${pass === null ? "????" : pass ? "PASS" : "FAIL"}  ${id}  ${detail}`); };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const sha = p => fs.existsSync(p) ? crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex") : null;
const prefFile = root => path.join(root, ".sgenaxis", "preferences.json");

let ws, nextId = 1; const pending = new Map();
async function connect() {
  let target;
  for (let i = 0; i < 60 && !target; i++) {
    try { const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json(); target = list.find(t => t.type === "page"); } catch { /* app not ready */ }
    if (!target) await sleep(500);
  }
  if (!target) throw new Error("no WebView2 page target on CDP port " + PORT);
  ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = () => rej(new Error("ws error")); });
  ws.onmessage = ev => { const m = JSON.parse(ev.data); if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); } };
}
function cdp(method, params) { return new Promise(res => { const id = nextId++; pending.set(id, res); ws.send(JSON.stringify({ id, method, params })); }); }
async function js(expr) {
  const r = await cdp("Runtime.evaluate", { expression: `(async()=>{${expr}})()`, awaitPromise: true, returnByValue: true });
  if (r.result.exceptionDetails) throw new Error("page js: " + JSON.stringify(r.result.exceptionDetails.exception?.description || r.result.exceptionDetails.text));
  return r.result.result.value;
}
const ipc = (name, args) => js(`try{return {ok:true,v:await window.__TAURI__.core.invoke(${JSON.stringify(name)},${JSON.stringify(args || {})})}}catch(e){return {ok:false,e:String(e)}}`);
async function bind(root) {
  const cur = (await ipc("host_get_settings")).v;
  const r = await ipc("host_set_settings", { uiTheme: cur.ui_theme, locale: cur.locale, projectRoot: root });
  if (!r.ok) throw new Error("bind failed: " + r.e);
}
const panel = (id) => `document.querySelector('#project-policy-panel [data-policy="${id}"]')`;
async function clickRefresh() { await js(`window.confirm=()=>true;${panel("refresh")}.click();`); await sleep(600); }
const statusText = () => js(`return ${panel("status")}.textContent`);
const field = (id) => js(`return ${panel(id)}.value`);
async function setFields(o) { for (const [k, v] of Object.entries(o)) await js(`const e=${panel(k)};e.value=${JSON.stringify(String(v))};e.dispatchEvent(new Event('input',{bubbles:true}));`); }
async function clickSave() { await js(`${panel("save")}.click();`); await sleep(700); }

(async () => {
  const env = { ...process.env, LOCALAPPDATA: LOCAL, WEBVIEW2_USER_DATA_FOLDER: WV2, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}` };
  const app = spawn(EXE, [], { env, stdio: "ignore", detached: false });
  const cleanup = () => { try { spawnSync("taskkill", ["/PID", String(app.pid), "/T", "/F"]); } catch { /* gone */ } };
  process.on("exit", cleanup);
  try {
    await connect();
    await sleep(1500);
    const hasPanel = await js(`return !!document.querySelector('#project-policy-panel')`);
    record("ENV-01 native WebView panel present via real Tauri window", hasPanel, `panel=${hasPanel}`);
    if (!hasPanel) throw new Error("panel missing; cannot continue");

    // SET10 unbound
    await clickRefresh();
    const unboundSave = await js(`return ${panel("save")}.disabled`);
    record("SET10 unbound project: save disabled + hint", unboundSave && /先開啟專案/.test(await statusText()), `disabled=${unboundSave} status=${await statusText()}`);

    // Project A: preset draft + save
    await bind(PA); await clickRefresh();
    record("SET09a project A unconfigured on first open", /尚未配置/.test(await statusText()), await statusText());
    await js(`${panel("preset")}.value='balanced';${panel("apply")}.click();`); await sleep(500);
    record("SET01a preset draft loaded (balanced 4/2)", (await field("tasks")) === "4" && (await field("concurrent")) === "2", `tasks=${await field("tasks")} concurrent=${await field("concurrent")}`);
    await setFields({ modelIds: "model-a1, model-a2", preferred: "model-a1", input: "1000" });
    await clickSave();
    const stSave = await statusText(); const hashA1 = sha(prefFile(PA));
    record("SET03a save writes .sgenaxis/preferences.json in project A", /已保存/.test(stSave) && !!hashA1, `status=${stSave} file=${!!hashA1}`);

    // Project B different values, isolation
    await bind(PB); await clickRefresh();
    record("SET08a project B does not show A's values", (await field("modelIds")) === "" && /尚未配置/.test(await statusText()), `modelIds='${await field("modelIds")}'`);
    await setFields({ modelIds: "model-b1", preferred: "model-b1", tasks: 8, concurrent: 4 }); await clickSave();
    const hashB1 = sha(prefFile(PB));
    record("SET08b project B saved independently", !!hashB1 && hashB1 !== hashA1 && sha(prefFile(PA)) === hashA1, `A unchanged=${sha(prefFile(PA)) === hashA1}`);
    await bind(PA); await clickRefresh();
    record("SET09b reopen A restores A values (not B / not default)", (await field("modelIds")) === "model-a1, model-a2" && (await field("input")) === "1000", `modelIds='${await field("modelIds")}' input=${await field("input")}`);

    // SET02 invalid
    await setFields({ tasks: -3 }); await clickSave();
    record("SET02 invalid (negative) rejected, file preserved", /未保存/.test(await statusText()) && sha(prefFile(PA)) === hashA1, `status=${await statusText()}`);
    await clickRefresh();

    // SET05 stale digest (real IPC)
    const view = (await ipc("host_project_preferences_load", { expectedProjectRoot: PA })).v;
    const draft = JSON.stringify(view.preferences);
    const ok1 = await ipc("host_project_preferences_save", { expectedProjectRoot: PA, expectedDigest: view.digest, draftJson: draft.replace('"maxTasks":4', '"maxTasks":3') });
    const stale = await ipc("host_project_preferences_save", { expectedProjectRoot: PA, expectedDigest: view.digest, draftJson: draft });
    record("SET05 stale digest save rejected (no overwrite of newer)", ok1.ok && !stale.ok, `first.ok=${ok1.ok} stale.ok=${stale.ok} err=${stale.e}`);

    // wrong project expected (cross-project guard)
    const wrong = await ipc("host_project_preferences_load", { expectedProjectRoot: PB });
    record("SET08c load with mismatched expected root rejected", !wrong.ok, wrong.e || "accepted!");

    // SET06 IO failure: read-only target
    const target = prefFile(PA); const before = sha(target);
    fs.chmodSync(target, 0o444);
    const v2 = (await ipc("host_project_preferences_load", { expectedProjectRoot: PA })).v;
    const ro = await ipc("host_project_preferences_save", { expectedProjectRoot: PA, expectedDigest: v2.digest, draftJson: JSON.stringify(v2.preferences).replace('"maxConcurrent":2', '"maxConcurrent":1') });
    fs.chmodSync(target, 0o666);
    if (ro.ok) record("SET06 save IO failure keeps original", null, "read-only attribute did not cause failure (atomic rename replaced file); IO-failure case NOT demonstrated here");
    else record("SET06 save IO failure keeps original", sha(target) === before, `err=${ro.e}`);

    // SET11/14 dialog
    for (const [choice, button, expect] of [["skip", "apply", { presetId: null, importedJson: null }], ["balanced", "apply", { presetId: "balanced", importedJson: null }], ["conservative", "cancel", null]]) {
      const r = await js(`const p=window.ProjectPreferencesUI.chooseNewProject();await new Promise(r=>setTimeout(r,200));const d=document.querySelector('dialog[aria-label="新專案偏好設定"]');d.querySelector('select').value=${JSON.stringify(choice)};d.querySelector('button[value=${JSON.stringify(button)}]').click();return await p;`);
      record(`SET11/14 new-project dialog choice=${choice}/${button}`, JSON.stringify(r) === JSON.stringify(expect), `got=${JSON.stringify(r)}`);
    }
    // create with preset / skip / import valid / import invalid via real IPC
    const mk = (name, extra) => ipc("host_create_project_with_preferences", { args: { parent: TMP, name, ...extra } });
    const cSkip = await mk("newSkip", { presetId: null, importedJson: null });
    record("SET14 skip: project created, no preferences silently applied", cSkip.ok && !fs.existsSync(prefFile(path.join(TMP, "newSkip"))), JSON.stringify(cSkip).slice(0, 160));
    const cPre = await mk("newPreset", { presetId: "conservative", importedJson: null });
    record("SET11 preset applied on new project", cPre.ok && fs.existsSync(prefFile(path.join(TMP, "newPreset"))), JSON.stringify(cPre).slice(0, 160));
    const src = fs.readFileSync(prefFile(PA), "utf8"); const srcHash = sha(prefFile(PA));
    const cImp = await mk("newImport", { presetId: null, importedJson: src });
    const impFile = prefFile(path.join(TMP, "newImport"));
    record("SET12 import creates independent copy; source unchanged", cImp.ok && fs.existsSync(impFile) && sha(prefFile(PA)) === srcHash, JSON.stringify(cImp).slice(0, 160));
    const cBad = await mk("newBad", { presetId: null, importedJson: "{not json" });
    record("SET13 malformed import rejected, no success claimed", !cBad.ok, cBad.e || "accepted!");

    record("NOT-COVERED native file-picker dialog (pick_import)", null, "rfd native dialog not automated; import covered via IPC importedJson only");
  } catch (e) {
    record("RUNNER-ERROR", false, String(e && e.stack || e));
  } finally {
    try { ws && ws.close(); } catch { /* ok */ }
    cleanup();
    const summary = { generatedAt: new Date().toISOString(), exe: EXE, tmp: TMP, cdpPort: PORT, method: "WebView2 remote-debugging (CDP), real Tauri IPC + FS, isolated LOCALAPPDATA", results,
      counts: { pass: results.filter(r => r.pass === "PASS").length, fail: results.filter(r => r.pass === "FAIL").length, inconclusive: results.filter(r => r.pass === "INCONCLUSIVE").length } };
    fs.writeFileSync(path.join(OUT, "native-cdp-prefs-result.json"), JSON.stringify(summary, null, 2));
    console.log(JSON.stringify(summary.counts));
    process.exit(summary.counts.fail ? 1 : 0);
  }
})();
