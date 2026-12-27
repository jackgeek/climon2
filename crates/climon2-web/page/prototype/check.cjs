// After building, run with Node, playwright-core on NODE_PATH and CHROMIUM set if needed.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");
const url = process.argv[2] ?? pathToFileURL(resolve(__dirname, "../../../../target/climon2-poc.html")).href;

async function startupFailure(browser) {
  const page = await browser.newPage();
  await page.clock.install();
  await page.addInitScript(() => {
    if (window !== top) window.TextEncoder = undefined;
  });
  await page.goto(url);
  assert.match(await page.locator("#startup").innerText(), /Restart demo/);
  assert.ok(await page.locator("#try").isDisabled());
  assert.ok(await page.locator("#skip").isDisabled());
  assert.ok(await page.locator("#restart").isEnabled());
  await page.close();
}

async function check(browser, touch) {
  const page = await browser.newPage({
    hasTouch: touch, viewport: { width: touch ? 360 : 1280, height: 800 },
  });
  page.setDefaultTimeout(180000);
  await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
  await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
  if (touch) await page.addInitScript(() => { Element.prototype.requestFullscreen = undefined; });
  await page.goto(url);
  const step = ms => page.clock.runFor(ms);
  await step(500);
  const press = async id => {
    const button = page.locator(`#${id}`);
    assert.ok(await button.isVisible(), id);
    if (touch) await button.tap();
    else await button.press("Enter");
  };
  const frame = page.frames()[1];
  const field = frame.locator(".xterm-helper-textarea");
  const screen = () => frame.locator(".xterm-rows").innerText();
  await press("try");
  await press("open");
  await step(500);
  await field.focus();
  await page.keyboard.insertText("y");
  await press("expand");
  await step(500);
  assert.equal(await page.locator("#expand").innerText(), "Exit fullscreen");
  assert.equal(await page.evaluate(() => !!document.fullscreenElement), !touch);
  assert.equal(await page.locator("section").evaluate(el => el.getBoundingClientRect().bottom), 800);
  await press("layout");
  await step(500);
  assert.match(await screen(), /Run the tests\?[\s\S]*> y/);
  if (touch) await press("expand");
  else {
    await field.focus();
    await page.keyboard.press("Alt+Shift+F");
  }
  await step(500);
  assert.equal(await page.locator("#expand").innerText(), "Fullscreen");
  assert.equal(await page.evaluate(() => document.activeElement.id), "expand");
  await field.focus();
  await page.keyboard.press("Enter");
  await step(2200);
  assert.match(await screen(), /42 passed/);
  await page.close();
}

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM || "/usr/bin/chromium" });
  try {
    await startupFailure(browser);
    for (const touch of [false, true]) {
      await check(browser, touch);
      console.log(touch ? "touch fallback passed" : "keyboard fullscreen passed");
    }
  } finally {
    await browser.close();
  }
})();
