// NODE_PATH=<directory containing playwright-core> node site/prototype-scroll/check.cjs
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
const { pathToFileURL } = require("node:url");
const { resolve } = require("node:path");

const root = process.argv[2] ?? pathToFileURL(resolve(__dirname, "index.html")).href;
async function main() {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM ?? "/usr/bin/chromium", headless: true });
  try {
    for (const width of [390, 1440]) {
      for (const variant of ["A", "B", "C"]) {
        const page = await browser.newPage({ viewport: { width, height: 900 }, hasTouch: width < 600 });
        page.setDefaultTimeout(180000);
        const errors = [];
        page.on("pageerror", error => errors.push(error.message));
        await page.clock.install({ time: new Date("2026-01-01T00:00:00Z") });
        await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
        await page.goto(`${root}?variant=${variant}`);
        const story = page.locator("#position");
        const setStory = async value => {
          await story.fill(String(value));
          await story.dispatchEvent("input");
          await page.clock.runFor(100);
          await page.waitForFunction(value => Math.abs(window.sketch.position - value / 100) < 0.003, value);
        };
        await page.waitForFunction(() => window.sketch?.ready);
        assert.equal(await page.locator("body").getAttribute("data-variant"), variant);
        assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
        await setStory(65);
        const phone = page.frameLocator("#phone-frame");
        const selectSession = async index => {
          await phone.locator("#strip-sessions").click();
          const button = phone.locator(`#list-rows [data-session='${index}']`);
          assert.ok(await button.isVisible(), "Session reached through the actual phone sheet");
          await button.click();
        };
        assert.equal(await phone.locator("#sidebar").isVisible(), false, "Phone is not a miniature wide layout");
        const history = phone.locator("#sketch-history");
        assert.ok(await history.evaluate(el => el.clientHeight > 150), "Transcript gets the terminal's space");
        assert.equal(await history.evaluate(el => getComputedStyle(el).position), "static");
        await phone.locator("#enter-terminal").waitFor();
        const before = await page.locator("#clock").innerText();
        await page.clock.runFor(3600000);
        assert.equal(await page.locator("#clock").innerText(), before, "No autonomous story playback");
        await phone.locator("#enter-terminal").focus();
        assert.equal(await page.locator("#interaction").innerText(), "Story");
        await phone.locator("#enter-terminal").press("Enter");
        assert.equal(await page.locator("#interaction").innerText(), "Your experiment");
        await phone.locator("#draft").fill("no");
        await phone.locator("#draft").press("Enter");
        assert.match(await phone.locator("#transcript").innerText(), /No files changed/);
        await selectSession(1);
        await phone.locator("#enter-terminal").press("Enter");
        await phone.locator("#draft").fill("keep my draft");
        await phone.locator("#draft").press("Control+5");
        await phone.locator("#draft").press("Tab");
        assert.equal(await phone.locator("#draft").evaluate(el => el === document.activeElement), false);
        await selectSession(0);
        await selectSession(1);
        assert.equal(await phone.locator("#draft").inputValue(), "keep my draft");
        await history.evaluate(el => el.dispatchEvent(new WheelEvent("wheel", {
          deltaY: 200, bubbles: true, cancelable: true,
        })));
        assert.equal(await page.locator("#clock").innerText(), before, "History is not story scrolling");
        await page.mouse.move(4, 160);
        await page.mouse.wheel(0, 120);
        await page.clock.runFor(100);
        await page.waitForFunction(() => !window.sketch.experiment);
        assert.equal(await page.locator("#interaction").innerText(), "Story");
        assert.ok(await page.evaluate(() => window.sketch.position > .65), "Real page scrolling advances story time");
        await selectSession(1);
        assert.equal(await phone.locator("#draft").inputValue(), "", "Story scroll clears every session draft");
        await phone.locator("#enter-terminal").press("Enter");
        await phone.locator("#draft").fill("rm -rf /");
        await phone.locator("#draft").press("Enter");
        assert.match(await phone.locator("#transcript").innerText(), /Not supported/);
        await phone.locator("#draft").fill("rm -rf .cache/search-build");
        await phone.locator("#draft").press("Enter");
        await selectSession(0);
        await phone.locator("#enter-terminal").press("Enter");
        await phone.locator("#draft").fill("retry verification");
        await phone.locator("#draft").press("Enter");
        assert.match(await phone.locator("#transcript").innerText(), /Verification passed/);
        assert.equal(await page.evaluate(() => window.sketch.position < .78), true, "Experimental results do not advance the authored day");
        const strip = phone.locator("#strip");
        await strip.evaluate(el => {
          const begin = new Touch({ identifier: 1, target: el, clientX: 200, clientY: 20 });
          const end = new Touch({ identifier: 1, target: el, clientX: 100, clientY: 20 });
          el.dispatchEvent(new TouchEvent("touchstart", { touches: [begin], changedTouches: [begin], bubbles: true }));
          el.dispatchEvent(new TouchEvent("touchend", { touches: [], changedTouches: [end], bubbles: true }));
        });
        assert.equal(await page.evaluate(() => window.sketch.selected), 1, "Phone strip swipe switches session, not story time");
        await setStory(0);
        assert.equal(await page.locator("#clock").innerText(), "10:40");
        const desk = page.frameLocator("#desk-frame");
        assert.ok(await desk.locator("#sidebar").isVisible(), "Opening is the wide web monitor");
        await desk.locator("#enter-terminal").press("Enter");
        await desk.locator("#draft").fill("no");
        await desk.locator("#draft").press("Enter");
        assert.match(await desk.locator("#transcript").innerText(), /No files changed/);
        await setStory(65);
        assert.doesNotMatch(await phone.locator("#transcript").innerText(), /Verification passed|No files changed/, "Rewind restores authored sessions");
        await page.locator("#reduced").check();
        const transform = await page.locator("#phone-device").evaluate(el => getComputedStyle(el).transform);
        assert.ok(transform === "none" || transform === "matrix(1, 0, 0, 1, 0, 0)");
        await page.locator("#next-variant").focus();
        await page.keyboard.press("ArrowRight");
        assert.equal(new URL(page.url()).searchParams.get("variant"), variant === "C" ? "A" : variant === "A" ? "B" : "C");
        assert.deepEqual(errors, [], "No browser errors");
        console.log(`PASS ${variant} at ${width}px: real scroll, wide/phone input, cleanup/retry, swipe, reset, keyboard, reduced motion`);
        await page.close();
      }
    }
  } finally {
    await browser.close();
  }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
