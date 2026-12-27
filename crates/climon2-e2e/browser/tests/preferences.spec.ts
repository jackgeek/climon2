// WPREF-01 and WPREF-03 at the Page layer (#1346): the web view preferences
// that the page can change so far, in web views of two paired browsers of a
// real web monitor. Every preference there is goes through both scenarios at
// the Web layer (`tests/web_preferences.rs`). A ticket that brings the page
// another one adds how a user changes it to `CHANGES`.
import { chmod } from "node:fs/promises";
import type { Page } from "@playwright/test";
import { stored } from "../blanket";
import { type Clocks, expect, test } from "../harness";
import { another, pair, signedIn } from "../pairing";
import { SHOWN, toastGoes } from "../toast";

/** What the page shows of the preferences. */
type Shown = { sidebar: "expanded" | "collapsed" | "closed"; width: number; hidden: boolean; font: number; reader: boolean };

function shown(page: Page): Promise<Shown> {
  return page.evaluate(() => {
    const seen = (id: string) => (document.getElementById(id) as HTMLElement).getClientRects().length > 0;
    const sidebar = document.getElementById("sidebar") as HTMLElement;
    const collapsed = sidebar.classList.contains("collapsed");
    return {
      sidebar: !seen("sidebar") ? "closed" : collapsed ? "collapsed" : "expanded",
      width: Math.round(sidebar.getBoundingClientRect().width),
      hidden: seen("show-drawers"),
      font: Number.parseFloat(getComputedStyle(document.querySelector("#terminal .xterm-rows") as Element).fontSize),
      reader: document.getElementById("screen-reader")?.getAttribute("aria-checked") === "true",
    };
  });
}

/** `page` announces the browser that was paired after its own, and no longer. */
async function announced(page: Page, clocks: Clocks): Promise<void> {
  await expect(page.locator("#toast")).toHaveAttribute("data-kind", "announcement");
  await expect(page.locator("#toast")).toBeVisible();
  await toastGoes(clocks, [page]);
}

/** What a user does to change each preference, by the mouse and by the keyboard, and what every web view shows then. */
const CHANGES: { name: string; by: (page: Page) => Promise<void>; then: Shown }[] = [
  {
    name: "sidebar_width by a drag",
    async by(page) {
      await page.mouse.move(250, 300);
      await page.mouse.down();
      await page.mouse.move(280, 300);
      await page.mouse.move(330, 300);
      await page.mouse.up();
    },
    then: { sidebar: "expanded", width: 330, hidden: false, font: 13, reader: false },
  },
  {
    name: "sidebar_width by a key",
    async by(page) {
      await page.locator("#open-list").focus();
      await page.keyboard.press("+");
    },
    then: { sidebar: "expanded", width: 346, hidden: false, font: 13, reader: false },
  },
  {
    name: "sidebar by its button",
    by: (page) => page.locator("#collapse").click(),
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 13, reader: false },
  },
  {
    name: "sidebar by a key",
    async by(page) {
      await page.locator("#collapse").focus();
      await page.keyboard.press("Control+s");
    },
    then: { sidebar: "expanded", width: 346, hidden: false, font: 13, reader: false },
  },
  {
    name: "sidebar by the same key again",
    by: (page) => page.keyboard.press("Control+s"),
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 13, reader: false },
  },
  {
    name: "drawers_hidden by a key",
    by: (page) => page.keyboard.press("Control+o"),
    // It does not show, whatever it is.
    then: { sidebar: "closed", width: 0, hidden: true, font: 13, reader: false },
  },
  {
    name: "drawers_hidden by its button",
    by: (page) => page.locator("#show-drawers").click(),
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 13, reader: false },
  },
  {
    name: "font_size_wide by its button",
    by: (page) => page.locator("#larger-font").click(),
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 14, reader: false },
  },
  {
    name: "font_size_wide by a key",
    async by(page) {
      await page.locator("#larger-font").focus();
      await page.keyboard.press("Enter");
    },
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 15, reader: false },
  },
  {
    name: "screen_reader_mode by its command",
    async by(page) {
      await page.keyboard.press("Control+p");
      await page.locator("#palette-search").fill("Toggle screen reader mode");
      await page.keyboard.press("Enter");
    },
    then: { sidebar: "collapsed", width: 53, hidden: false, font: 15, reader: true },
  },
];

test("WPREF-01: a change applies at once in every open web view, and is what a reload and a new browser get @all", async ({ page, browser, web, clocks, used }) => {
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await announced(page, clocks);
  await expect(page.locator("#load-screen")).toBeHidden();
  const views = [page, other];
  // Each page of a browser reads the same storage, so a thing counts once.
  const kept = async (view: Page) => new Set(await stored(view.context(), web));
  const before = [await kept(page), await kept(other)];
  for (const view of views) {
    expect(await shown(view)).toEqual({ sidebar: "expanded", width: 250, hidden: false, font: 13, reader: false });
  }
  for (const { name, by, then } of CHANGES) {
    await by(page);
    for (const view of views) {
      await expect.poll(() => shown(view), name).toEqual(then);
    }
  }
  // The other way too. It was saved, so nobody is told otherwise.
  await other.locator("#collapse").click();
  const last: Shown = { sidebar: "expanded", width: 346, hidden: false, font: 15, reader: true };
  for (const view of views) {
    await expect.poll(() => shown(view)).toEqual(last);
    await expect(view.locator("#toast")).toBeHidden();
  }
  for (const view of views) {
    await view.reload();
    await signedIn(view);
    expect(await shown(view)).toEqual(last);
  }
  const later = await another(browser, clocks);
  await pair(later, web, clocks, used);
  expect(await shown(later)).toEqual(last);
  // No browser has kept anything of it.
  for (const [at, view] of views.entries()) {
    expect(await kept(view)).toEqual(before[at]);
  }
  for (const view of [other, later]) {
    await view.context().close();
  }
});

test("WPREF-03: a choice that cannot be saved is kept, and the web view that made it says so @all", async ({ page, browser, web, clocks, used }) => {
  await pair(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await announced(page, clocks);
  const views = [page, other];
  await chmod(web.home, 0o500);
  try {
    await page.locator("#collapse").click();
    await expect(page.locator("#toast-rest")).toHaveText(/^Could not save preferences: .*Permission denied/);
    // It is said there and nowhere else.
    await expect(page.locator("#said")).toBeEmpty();
    for (const view of views) {
      await expect.poll(async () => (await shown(view)).sidebar).toBe("collapsed");
    }
    await expect(other.locator("#toast")).toBeHidden();
    await clocks.advance(SHOWN);
    await expect(page.locator("#toast")).toBeHidden();
    // It holds for as long as the web monitor runs, also in a web view that is loaded later.
    await other.reload();
    await signedIn(other);
    expect((await shown(other)).sidebar).toBe("collapsed");
  } finally {
    await chmod(web.home, 0o700);
  }
  // The next one can be saved, and is.
  await page.locator("#collapse").click();
  for (const view of views) {
    await expect.poll(async () => (await shown(view)).sidebar).toBe("expanded");
  }
  await expect(page.locator("#toast")).toBeHidden();
  await other.context().close();
});
