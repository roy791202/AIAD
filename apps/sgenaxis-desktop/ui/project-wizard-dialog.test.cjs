// PD-UI-WIZARD-DIALOG-FIX-01: the wizard dialog takes its look from the design tokens in
// styles.css. Colours are resolved to real values, so a missing token or a colour left to
// the browser default (black on white) shows up as a contrast failure.
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
// A page loads the wizard once and has one at a time; every test is a new page.
function newPage() {
  delete require.cache[require.resolve("./project-wizard-ui.js")];
  return require("./project-wizard-ui.js");
}

const JS = fs.readFileSync(path.join(__dirname, "project-wizard-ui.js"), "utf8");
const CSS = fs.readFileSync(path.join(__dirname, "styles.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const ID = "#project-wizard-dialog";
const MIN_CONTRAST = 4.5;

const declarations = (text) =>
  Object.fromEntries(
    text.split(";").filter((d) => d.includes(":")).map((d) => {
      const at = d.indexOf(":");
      return [d.slice(0, at).trim(), d.slice(at + 1).trim()];
    })
  );
const RULES = [...CSS.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
  selectors: m[1].split(",").map((s) => s.trim()),
  body: declarations(m[2]),
}));
const TOKENS = RULES.find((r) => r.selectors.includes(":root")).body;

// Settings > accent colour rewrites --accent on :root at run time, so every value it can
// take has to work, not only the one in styles.css.
const SETTINGS_JS = fs.readFileSync(path.join(__dirname, "settings-ux-mock.js"), "utf8");
const ACCENTS = /const colors=\{([^}]+)\};document\.documentElement\.style\.setProperty\('--accent'/
  .exec(SETTINGS_JS)[1].match(/#[0-9a-f]{6}/gi);
function forEachAccent(run) {
  const original = TOKENS["--accent"];
  try {
    for (const accent of [original, ...ACCENTS]) {
      TOKENS["--accent"] = accent;
      run(accent);
    }
  } finally {
    TOKENS["--accent"] = original;
  }
}

// Later selectors win: pass them from least to most specific, inline style last.
const cascade = (selectors, inline = "") =>
  Object.assign(
    {},
    ...selectors.flatMap((s) => RULES.filter((r) => r.selectors.includes(s)).map((r) => r.body)),
    declarations(inline)
  );

function resolve(value) {
  const m = /^var\((--[\w-]+)(?:,\s*(.+))?\)$/.exec(value);
  if (!m) return value;
  return resolve(TOKENS[m[1]] ?? m[2] ?? "unset");
}
function luminance(hex) {
  let h = hex.replace("#", "");
  assert.match(h, /^([0-9a-f]{3}|[0-9a-f]{6})$/i, "not an opaque hex colour: " + hex);
  if (h.length === 3) h = [...h].map((c) => c + c).join("");
  const [r, g, b] = [0, 2, 4]
    .map((i) => parseInt(h.slice(i, i + 2), 16) / 255)
    .map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a, b) {
  const [hi, lo] = [luminance(resolve(a)), luminance(resolve(b))].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

// The markup the wizard really builds: class and inline style of the dialog and its parts.
function markup(t) {
  let dialog;
  const el = () => ({
    style: {}, dataset: {}, className: "", setAttribute() {}, addEventListener() {}, appendChild() {},
    querySelector: () => el(), showModal() {}, close() {}, remove() {},
  });
  global.document = {
    createElement: (tag) => Object.assign(el(), { tag }),
    body: { appendChild: (d) => { dialog = d; } },
  };
  global.__TAURI__ = { core: { invoke: async () => ({ token: "t" }) } };
  t.after(() => { delete global.document; delete global.__TAURI__; });
  newPage().run({ selection: "place-1", name: "Demo" });
  return new Promise(setImmediate).then(() => {
    const classes = (list) => list.split(/\s+/).filter(Boolean).map((c) => "." + c);
    const part = (name) => {
      const tag = new RegExp("<[^>]*data-wiz=\"" + name + "\"[^>]*>").exec(dialog.innerHTML)[0];
      const attr = (k) => (new RegExp(k + "=\"([^\"]*)\"").exec(tag) || [, ""])[1];
      return { classes: classes(attr("class")), inline: attr("style") };
    };
    return { classes: classes(dialog.className), inline: dialog.style.cssText || "", part };
  });
}

const dialogStyle = (m) => cascade([...m.classes, ID], m.inline);
const bg = (style, fallback) => style.background || style["background-color"] || fallback;

test("wizard dialog: every CSS variable it uses is defined in styles.css", async (t) => {
  const m = await markup(t);
  const wizardCss = RULES.filter((r) => r.selectors.some((s) => s.startsWith(ID) || m.classes.includes(s)))
    .map((r) => Object.values(r.body).join(";")).join(";");
  const used = [...(JS + wizardCss).matchAll(/var\((--[\w-]+)/g)].map((x) => x[1]);
  assert.ok(used.length > 0, "the wizard uses no design token");
  assert.deepEqual([...new Set(used)].filter((name) => !(name in TOKENS)), []);
});

test("wizard dialog: sets its own text and background colour, readable together", async (t) => {
  const style = dialogStyle(await markup(t));
  assert.ok(style.color, "dialog has no text colour");
  assert.ok(bg(style), "dialog has no background");
  assert.ok(contrast(style.color, bg(style)) >= MIN_CONTRAST);
});

test("wizard dialog: summary, status, fields and buttons reach 4.5:1", async (t) => {
  const m = await markup(t);
  const dialog = dialogStyle(m);
  const text = dialog.color || "#000";
  const back = bg(dialog, "#fff");
  const low = [];
  const check = (name, style) => {
    const ratio = contrast(style.color || text, bg(style, back));
    if (ratio < MIN_CONTRAST) low.push(`${name} ${ratio.toFixed(2)}:1`);
  };
  for (const tag of ["input", "textarea"]) {
    const style = cascade([`${ID} ${tag}`]);
    if (!style.color || !bg(style)) low.push(`${tag} is left to the browser colours`);
  }
  assert.equal(ACCENTS.length, 6);
  forEachAccent((accent) => {
    for (const [name, own] of [["preview", ".project-wizard-preview"], ["status", ".project-wizard-status"]]) {
      const p = m.part(name);
      check(`${name} (accent ${accent})`, cascade([...p.classes, `${ID} ${own}`], p.inline));
    }
    for (const tag of ["input", "textarea"]) check(tag, cascade([`${ID} ${tag}`]));
    for (const name of ["cancel", "back", "next"]) {
      const { classes } = m.part(name);
      const compound = classes.join("");
      const rest = [...classes, compound, `${ID} ${compound}`];
      check(`${name} (accent ${accent})`, cascade(rest));
      check(`${name} hover (accent ${accent})`, cascade([...rest, ...rest.map((x) => x + ":hover")]));
    }
  });
  assert.deepEqual(low, []);
});

test("wizard dialog: centred, inside the window, scrolls when long, focus ring visible", async (t) => {
  const style = dialogStyle(await markup(t));
  assert.equal(style.margin, "auto");
  assert.match(style.width || "", /^min\(.*100vw/);
  assert.match(style["max-height"] || "", /vh/);
  assert.equal(style.overflow, "auto");
  assert.equal(cascade([`${ID} .project-wizard-preview`])["overflow-wrap"], "anywhere");
  for (const tag of ["input", "textarea", "button"]) {
    const outline = cascade([`${ID} ${tag}:focus-visible`]).outline || "";
    assert.match(outline, /^2px solid var\(--/);
    forEachAccent(() => assert.ok(contrast(outline.replace("2px solid ", ""), bg(style)) >= 3));
  }
});
