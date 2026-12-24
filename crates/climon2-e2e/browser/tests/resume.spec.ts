// WLOSS-10 at the Page layer (#1388): what a page shows once it is connected
// again by itself. Every expectation is written from that row, from
// resolutions #1015 (items 7, 21 and 22), #239 (items 3 and 6) and #916
// (item 13), from the words of the take control screen and from the web view
// protocol. What a page shows is read from the browser.
//
// The web monitor, its sessions and the pairings are real, and its clock is
// the test's. That no other client loses its session by it, and what two
// tabs get that come back at once, is held at the Web layer
// (`tests/web_resume.rs`). A page that is hidden is told so by the test: no
// headless browser hides a page.
import type { BrowserContext, Page } from "@playwright/test";
import { DELAYS, after, connected, cut, heard, made, seen, settled, waits, watched } from "../attempts";
import { FRAME, drawing, shows } from "../drawn";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { signedIn } from "../pairing";
import { drags, seen as rows, wheel } from "../scrolling";
import { shown } from "../shown";
import { waitFor } from "../web-monitor";

declare global {
  /** How often the sessions list opened since the test began to count. */
  var lists: number;
}

/** The web monitor's time for a lost web view, in ms. */
const GRACE = 15_000;
const SIZES = { wide: { width: 1280, height: 800 }, phone: { width: 390, height: 844 } };

const NOT_CONTROLLED = "This session is not controlled here.";
const ELSEWHERE = "This session is being viewed elsewhere.";

/** What is drawn behind the text that is selected. */
const marked = (page: Page) => page.locator("#terminal .xterm-selection > div");
const placeholder = (page: Page) => page.locator("#take-control");

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** The connection of `page` is lost, and it is not connected again before `connects`. */
async function loses(page: Page, context: BrowserContext): Promise<void> {
  await context.setOffline(true);
  await cut(page);
  await waits(page);
}

async function connects(page: Page, context: BrowserContext): Promise<void> {
  await context.setOffline(false);
  await connected(page);
}

/** `page` is hidden from now on, or seen. */
function hides(page: Page, state: "hidden" | "visible"): Promise<void> {
  return page.evaluate((state) => {
    Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  }, state);
}

for (const [layout, size] of Object.entries(SIZES)) {
  test(`WLOSS-10: connected again, a page has its session back by itself, at the bottom and with no text selected, in the ${layout} layout @all`, async ({ page, context, web, clocks, used }, info) => {
    await page.setViewportSize(SIZES.wide);
    const sent = new Frames(page);
    await watched(page);
    const program = await shown(page, web, clocks, used);
    await page.setViewportSize(size);
    await expect(page.locator(layout === "wide" ? "#header" : "#strip")).toBeVisible();
    // The page has the picture at its new size.
    await drawing(clocks, "a picture of its size", async () => (layout === "wide" || sent.latest.columns < 80 ? true : undefined));
    await program.writes(numbered(1, 200));
    await shows(page, clocks, "row 200.");
    await wheel(page, -600);
    const back = await drawing(clocks, "older rows", async () => {
      const seen = await rows(page);
      return seen.includes("row 200.") ? undefined : seen;
    });
    const text = back.find((one) => one.startsWith("row ")) as string;
    await drags(page, text);
    await clocks.advance(FRAME);
    await expect(marked(page)).not.toHaveCount(0);
    await page.evaluate(() => {
      globalThis.lists = 0;
      const list = document.getElementById("list") as HTMLElement;
      new MutationObserver(() => {
        lists += Number(list.offsetParent !== null);
      }).observe(list, { attributes: true });
    });
    const before = { shows: sent.shows.length, requests: sent.requests.length };

    await loses(page, context);
    await program.writes(numbered(201, 202));
    await page.locator("#terminal .xterm-screen").click();
    await page.keyboard.type("lost");
    await page.screenshot({ path: info.outputPath("lost.png") });
    await connects(page, context);
    await shows(page, clocks, "row 202.");
    await page.screenshot({ path: info.outputPath("back.png") });
    await expect(placeholder(page)).toBeHidden();
    expect((await rows(page)).filter((row) => row !== "").pop()).toBe("row 202.");
    await expect(marked(page)).toHaveCount(0);
    // One new picture, for no request, and the sessions list was not opened on the way.
    expect(sent.shows.length).toBe(before.shows + 1);
    expect(sent.latest.restoration).toBe(1);
    expect(sent.requests.length).toBe(before.requests);
    expect(await page.evaluate(() => lists)).toBe(0);
    await page.keyboard.type("z");
    await program.gets("z");
  });
}

test("WLOSS-10: a page that was gone for longer than the web monitor waits has its session back if nobody took it", async ({ page, context, web, clocks, used }) => {
  await watched(page);
  const program = await shown(page, web, clocks, used);
  expect(await web.controlled(program.session)).toBe(true);
  await loses(page, context);
  for (let passed = 0; passed <= GRACE; passed += 1000) {
    await clocks.advance(1000);
  }
  await waitFor("the web monitor to let go of the session", async () => ((await web.controlled(program.session)) ? undefined : true));
  await program.writes("\r\nmeanwhile");
  await connects(page, context);
  await shows(page, clocks, "meanwhile");
  await page.keyboard.type("z");
  await program.gets("z");
});

test("WLOSS-10: a session that another tab took meanwhile shows the take control screen, and being seen again takes nothing @all", async ({ page, context, web, clocks, used }, info) => {
  await watched(page);
  const program = await shown(page, web, clocks, used);
  await loses(page, context);
  // The page has failed for so long that it waits for 30 seconds, and does
  // not hear that its browser is back on the network.
  for (const delay of DELAYS.slice(0, 5)) {
    await after(page, delay);
    await waits(page);
  }
  await page.evaluate(() => {
    window.addEventListener("online", (event) => event.stopImmediatePropagation(), { capture: true, once: true });
  });
  await context.setOffline(false);
  const second = await context.newPage();
  await second.goto(web.address);
  await signedIn(second);
  await shows(second, clocks, "ready");
  await page.bringToFront();
  await seen(page);
  await connected(page);
  await expect(page.locator("#take-control-says")).toHaveText(NOT_CONTROLLED);
  await page.clock.runFor(FRAME);
  await expect(page.locator("#terminal .xterm-rows")).not.toContainText("ready");
  await page.screenshot({ path: info.outputPath("taken.png") });

  // Seen again, it takes nothing.
  await settled(page);
  await expect(placeholder(page)).toBeVisible();
  await expect(placeholder(second)).toBeHidden();
  await second.keyboard.type("a");
  await program.gets("a");

  await page.getByRole("button", { name: "Take control" }).click();
  await shows(page, clocks, "ready");
  await page.keyboard.type("b");
  await program.gets("ab");
  await expect(second.locator("#take-control-says")).toHaveText(ELSEWHERE);
});

test("WLOSS-10: a hidden tab stays connected and keeps its session, and takes none when it is seen again @all", async ({ page, context, web, clocks, used }) => {
  const sent = new Frames(page);
  await watched(page);
  const program = await shown(page, web, clocks, used);
  await hides(page, "hidden");
  await expect.poll(() => sent.visible).toBe(false);
  // Five minutes, in steps in which each side hears of the other.
  for (let passed = 0; passed < 300_000; passed += 5000) {
    const { answers } = await heard(page);
    await clocks.advance(5000);
    await expect.poll(async () => (await heard(page)).answers).toBeGreaterThan(answers);
  }
  await program.writes("\r\nmeanwhile");
  await shows(page, clocks, "meanwhile");
  expect((await made(page)).length).toBe(1);
  await hides(page, "visible");
  await page.keyboard.type("a");
  await program.gets("a");
  expect(sent.shows.length).toBe(1);

  await hides(page, "hidden");
  const second = await context.newPage();
  await second.goto(web.address);
  await signedIn(second);
  await shows(second, clocks, "meanwhile");
  await expect(page.locator("#take-control-says")).toHaveText(ELSEWHERE);
  const { length } = sent.requests;
  await hides(page, "visible");
  await settled(page);
  await expect(placeholder(page)).toBeVisible();
  expect(sent.requests.length).toBe(length);
  await second.keyboard.type("b");
  await program.gets("ab");
});

test("WLOSS-10: a session that comes back under an open confirmation of a Delete stays covered, and its keys go to neither", async ({ page, context, web, clocks, used }) => {
  const sent = new Frames(page);
  await watched(page);
  const program = await shown(page, web, clocks, used);
  await page.locator(`#sessions [data-session="${program.session}"]`).focus();
  await page.keyboard.press("Delete");
  const confirmation = page.locator("#delete-panel");
  await expect(confirmation).toBeVisible();
  await loses(page, context);
  await connects(page, context);
  await shows(page, clocks, "ready");
  await expect(confirmation).toBeVisible();
  await settled(page);
  expect(sent.presence).toBe("covered");
  await page.keyboard.type("x");
  await page.keyboard.press("Escape");
  await expect(confirmation).toBeHidden();
  await page.locator("#terminal .xterm-screen").click();
  await page.keyboard.type("z");
  await program.gets("z");
  expect(sent.requests).not.toContain("session_delete");
});

test("WLOSS-10: a session that ended while its page was gone comes back as its history", async ({ page, context, web, clocks, used }) => {
  await watched(page);
  const program = await shown(page, web, clocks, used);
  await loses(page, context);
  await program.writes("\r\nlast words");
  await program.runs(`rm "$HOME/Fixture.told"; kill $!; wait; exit`);
  await connects(page, context);
  await shows(page, clocks, "last words");
  await expect(page.locator("#banner")).toContainText("read-only history");
});
