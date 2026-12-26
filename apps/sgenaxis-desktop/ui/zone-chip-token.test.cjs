// S-UIPARAM-FIX-B2-02B: 看板 zone-chip 藍色改用設計 token --status-running
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const CSS = fs.readFileSync(path.join(__dirname, "styles.css"), "utf8");

function ruleBody(selector) {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const matches = [...CSS.matchAll(new RegExp("(^|\\n)" + escaped + "\\s*\\{([^}]*)\\}", "g"))];
  assert.ok(matches.length, "styles.css 找不到規則 " + selector);
  return matches.map((match) => match[2]).join("\n");
}

function decl(body, prop) {
  const match = new RegExp("(^|[;\\s])" + prop + "\\s*:\\s*([^;]+);").exec(body);
  return match ? match[2].trim() : null;
}

const chipRule = (zone) => ruleBody(`.zone-chip[data-zone="${zone}"] b`);

test("S-UIPARAM-FIX-B2-02B-1 blue chip uses token", () => {
  const body = chipRule("blue");
  assert.equal(decl(body, "color"), "var(--status-running)");
  assert.doesNotMatch(body, /#[0-9a-f]{3,8}\b/i);
});

test("S-UIPARAM-FIX-B2-02B-2 --status-running value", () => {
  assert.equal(decl(ruleBody(":root"), "--status-running")?.toLowerCase(), "#56a8ff");
});

test("S-UIPARAM-FIX-B2-02B-3 other zone colors regression", () => {
  for (const zone of ["gray", "yellow", "red", "green"]) {
    assert.equal(decl(chipRule(zone), "color"), `var(--${zone})`, zone);
  }
});
