// The page keeps the screen awake while a session is watched (#1934). The
// expectations are written from that ticket and from what the page's README
// says "a session is shown" means.
//
// The lock is the browser's own in all three, each with the permission given
// that a headless browser otherwise refuses, or is not asked for. The test
// only keeps what the browser gave. What no headless browser does is hide a
// page: that it is hidden is said by the test in the browser's place.
import type { Page } from "@playwright/test";
import { shows } from "../drawn";
import { tell } from "../fed";
import { given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** Every lock that the browser gave the page, in order. */
  var locks: WakeLockSentinel[];
  /** How often the page asked for one, and what for. */
  var requests: string[];
}

/** Has every document that `page` loads keep the locks it is given. A browser that `refuses` one, or has none, is a stand-in. */
async function keepsLocks(page: Page, browser: "gives" | "refuses" | "has none" = "gives"): Promise<void> {
  await page.context().grantPermissions(["screen-wake-lock"]);
  await page.addInitScript((browser) => {
    globalThis.locks = [];
    globalThis.requests = [];
    if (browser === "has none") {
      Object.defineProperty(navigator, "wakeLock", { value: undefined });
      return;
    }
    // On the prototype: WebKit may forget what is set on `navigator.wakeLock` itself.
    const { request } = WakeLock.prototype;
    WakeLock.prototype.request = async function (type) {
      requests.push(`${type}`);
      if (browser === "refuses") {
        throw new DOMException("refused", "NotAllowedError");
      }
      const lock = await request.call(this, type);
      locks.push(lock);
      return lock;
    };
  }, browser);
}

/** For each lock the page was given, whether it is still held. */
function held(page: Page): Promise<boolean[]> {
  return page.evaluate(() => locks.map(({ released }) => !released));
}

/** The page asked `times` times in all, was given a lock each time, and holds the last one alone, or none. */
async function holds(page: Page, times: number, last: boolean): Promise<void> {
  const each = Array.from({ length: times }, (_, at) => last && at === times - 1);
  await expect.poll(() => held(page)).toEqual(each);
  expect(await page.evaluate(() => requests)).toEqual(each.map(() => "screen"));
}

/** Has `page` find itself hidden or not, as its browser would say. */
function hides(page: Page, hidden: boolean): Promise<void> {
  return page.evaluate((hidden) => {
    Object.defineProperty(document, "visibilityState", { configurable: true, value: hidden ? "hidden" : "visible" });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
}

/** The web monitor tells that the page shows `view`. */
function selects(page: Page, view: string): Promise<void> {
  const session = view === "none" ? null : "1";
  return tell(page, [{ type: "selection", session, view, control: null, message: "words", older_omitted: false }]);
}

/** A page that shows a live session, on a socket of the test's. */
async function live(page: Page, web: WebMonitor, clocks: Clocks): Promise<void> {
  await given(page, web, "text");
  await shows(page, clocks, "text");
}

test("#1934: the screen is kept awake only while a live session is shown @all", async ({ page, web, clocks }) => {
  await keepsLocks(page);
  await live(page, web, clocks);
  await holds(page, 1, true);
  // Output, a panel over the session and the keyboard elsewhere change nothing.
  await page.evaluate(() => gives("\r\nmore"));
  await shows(page, clocks, "more");
  await page.locator("#settings").click();
  await expect(page.locator("#settings-panel")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+s");
  await holds(page, 1, true);

  // The take control screen, a history, one too large and no session at all.
  let times = 1;
  for (const view of ["placeholder", "history", "too_large", "empty", "none"]) {
    await selects(page, view);
    await holds(page, times, false);
    await selects(page, "live");
    times += 1;
    await holds(page, times, true);
  }
});

test("#1934: a hidden page holds no lock, and asks again when it can be seen @all", async ({ page, web, clocks }) => {
  await keepsLocks(page);
  await live(page, web, clocks);
  await holds(page, 1, true);
  await hides(page, true);
  await holds(page, 1, false);
  // A session that comes to be shown meanwhile is not watched yet.
  await selects(page, "history");
  await selects(page, "live");
  await holds(page, 1, false);
  await hides(page, false);
  await holds(page, 2, true);
  // The browser may take the lock back from a page that it shows. The page
  // asks for another when it is next seen anew.
  await page.evaluate(() => locks[1].release());
  await selects(page, "live");
  await holds(page, 2, false);
  await hides(page, true);
  await hides(page, false);
  await holds(page, 3, true);
  // With no session to show it asks for none.
  await selects(page, "none");
  await hides(page, true);
  await hides(page, false);
  await holds(page, 3, false);
});

test("#1934: what is stale does not keep the screen awake, nor does a web view that is gone @all", async ({ page, web, clocks }) => {
  await keepsLocks(page);
  await live(page, web, clocks);
  await holds(page, 1, true);
  await page.evaluate(() => ends(1006));
  await expect(page.locator("#lost")).toBeVisible();
  await holds(page, 1, false);
  await hides(page, true);
  await hides(page, false);
  await page.locator("#terminal").click();
  await holds(page, 1, false);

  // The page is there again, and then its user leaves it: its web view goes
  // while the session is live.
  await live(page, web, clocks);
  await holds(page, 1, true);
  await page.evaluate(() => dispatchEvent(new Event("pagehide")));
  await expect(page.locator("#view")).toHaveCount(0);
  await holds(page, 1, false);
});

for (const browser of ["refuses", "has none"] as const) {
  test(`#1934: a browser that ${browser === "refuses" ? "refuses a lock" : "has no lock"} changes nothing else @all`, async ({ page, web, clocks }) => {
    const errors: Error[] = [];
    page.on("pageerror", (error) => errors.push(error));
    await keepsLocks(page, browser);
    await live(page, web, clocks);
    const words = await page.locator("#view").innerText();
    await hides(page, true);
    await hides(page, false);
    const once = browser === "refuses" ? ["screen"] : [];
    await expect.poll(() => page.evaluate(() => requests)).toEqual([...once, ...once]);
    // It does not go on asking.
    await page.evaluate(() => gives("\r\nmore"));
    await shows(page, clocks, "more");
    expect(await page.evaluate(() => requests)).toEqual([...once, ...once]);
    expect((await page.locator("#view").innerText()).replace(/\s*more/, "")).toBe(words);
    await expect(page.locator("#said")).toBeEmpty();
    await expect(page.getByRole("alert").filter({ hasText: /\S/ })).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}

test("#1934: a session that is chosen in the web monitor's list keeps the screen awake until the connection is lost @all", async ({ page, web, clocks, used }) => {
  await keepsLocks(page);
  await shown(page, web, clocks, used);
  await holds(page, 1, true);
  // Nothing comes from the web monitor for 15 seconds of the page's clock.
  await page.clock.runFor(15_000);
  await expect(page.locator("#lost")).toBeVisible();
  await holds(page, 1, false);
});
