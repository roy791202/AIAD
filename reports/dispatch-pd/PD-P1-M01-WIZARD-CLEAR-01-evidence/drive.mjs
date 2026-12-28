import puppeteer from "puppeteer-core";
import { mkdir } from "node:fs/promises";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";

const evidence = dirname(fileURLToPath(import.meta.url));
await mkdir(evidence, { recursive: true });

const browser = await puppeteer.launch({
  executablePath: "/usr/bin/google-chrome-stable",
  headless: "new",
  args: ["--no-sandbox", "--disable-gpu", "--window-size=900,800"],
  defaultViewport: { width: 900, height: 800 },
});
const page = await browser.newPage();
page.setDefaultTimeout(15000);
await page.goto("http://127.0.0.1:8765/reports/dispatch-pd/PD-P1-M01-WIZARD-CLEAR-01-evidence/harness.html", {
  waitUntil: "domcontentloaded",
});

const shot = async (name) => {
  await page.screenshot({ path: `${evidence}/${name}.png`, fullPage: true });
};

const field = (name) => page.$(`[data-field="${name}"]`);
const wiz = (name) => page.$(`[data-wiz="${name}"]`);
const title = async () => page.$eval('[data-wiz="title"]', (el) => el.textContent);
const status = async () => page.$eval('[data-wiz="status"]', (el) => el.textContent);
const clickNext = async () => {
  const btn = await wiz("next");
  await btn.click();
  await new Promise((r) => setTimeout(r, 80));
};
const clickBack = async () => {
  const btn = await wiz("back");
  await btn.click();
  await new Promise((r) => setTimeout(r, 80));
};

await page.evaluate(() => {
  void window.ProjectWizardUI.run({ selection: "first", name: "Demo" });
});
await page.waitForSelector("#project-wizard-dialog[open]");
await shot("01-step1-basics-empty");

const purpose = await field("purpose");
await purpose.click({ clickCount: 3 });
await purpose.type("old-purpose");
await shot("02-step1-purpose-filled");
await clickNext();

await (await field("deliveryForm")).type("desktop");
await (await field("deliveryPlatform")).type("windows");
await (await field("deliveryLanguage")).type("rust");
await (await field("deliveryFramework")).type("tauri");
await (await field("deliveryHasUi")).click();
await shot("03-step2-delivery-filled");
await clickNext();
await clickNext();

await (await field("requirementAcceptance")).type("a\nb");
await shot("04-step4-acceptance-without-intent");
const before = await title();
await clickNext();
const after = await title();
const msg = await status();
if (after !== before) throw new Error(`left step 4: ${before} -> ${after}`);
if (!msg.includes("驗收標準") || !msg.includes("需求意圖")) {
  throw new Error(`missing intent message: ${msg}`);
}
await shot("05-step4-stopped-with-message");

await (await field("requirementIntent")).type("i");
await clickNext();
await clickNext();
await shot("06-step6-preview-with-values");

await clickBack();
await clickBack();
await clickBack();
await clickBack();
await clickBack();
const purpose2 = await field("purpose");
await purpose2.click({ clickCount: 3 });
await page.keyboard.press("Backspace");
await shot("07-step1-purpose-cleared");
await clickNext();
await clickNext();
await clickNext();
await clickNext();
await clickNext();
const preview = await page.$eval('[data-wiz="preview"]', (el) => el.textContent);
if (preview.includes("old-purpose")) throw new Error(`preview still has old purpose:\n${preview}`);
await shot("08-step6-preview-purpose-gone");

const lastPatch = await page.evaluate(() => {
  const calls = window.__CLEAR_HARNESS__.calls.filter((c) => c.name === "wizard_apply_step");
  return calls.filter((c) => c.args.step === "basics").at(-1).args.patch;
});
if (lastPatch.purpose !== "") throw new Error(`cleared purpose not sent: ${JSON.stringify(lastPatch)}`);

await browser.close();
console.log("HARNESS_OK");
console.log("last basics patch", JSON.stringify(lastPatch));
console.log("intent stop", JSON.stringify({ before, after, msg }));
console.log("preview", preview);
