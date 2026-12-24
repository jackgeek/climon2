// Full screen in the browsers as Playwright runs them, with no window. All
// three enter it and say so as a real one does. What differs is here.
//
// - Firefox gives the page the size of its screen. In Chromium and WebKit
//   the page keeps the size that Playwright set, so the test gives it the
//   screen's.
// - `Escape` leaves it in Firefox and WebKit before the page hears of the
//   key, as in a real browser. Playwright's Chromium hands the key to the
//   page instead, so there its window is made an ordinary one from outside.
import { type Page, expect } from "@playwright/test";
import { noticed } from "./room";

/** The screen that a page in full screen has. */
export const SCREEN = { width: 1366, height: 768 };

type Size = { width: number; height: number };

function named(page: Page): string {
  return page.context().browser()?.browserType().name() as string;
}

/** The page has the size `size` in the end, whichever browser it is in. */
async function sized(page: Page, size: Size): Promise<void> {
  if (named(page) === "chromium") {
    // Playwright cannot size a window that is in full screen.
    const session = await page.context().newCDPSession(page);
    await session.send("Emulation.setDeviceMetricsOverride", { ...size, deviceScaleFactor: 1, mobile: false });
  } else if (named(page) === "webkit") {
    await page.setViewportSize(size);
  }
  await expect
    .poll(() => page.evaluate(() => ({ width: innerWidth, height: innerHeight })))
    .toEqual(size);
  await noticed(page);
}

/** Whether the whole document of `page` fills the screen. */
export function full(page: Page): Promise<boolean> {
  return page.evaluate(() => document.fullscreenElement === document.documentElement);
}

/** Does `act`, which has `page` enter full screen, and gives it the room of the screen. */
export async function enters(page: Page, act: () => Promise<unknown>): Promise<void> {
  await act();
  await expect.poll(() => full(page)).toBe(true);
  await sized(page, SCREEN);
}

/** Does `act`, which has `page` leave full screen, and gives it the room of its window again. */
export async function leaves(page: Page, act: () => Promise<unknown>, window: Size): Promise<void> {
  await act();
  await expect.poll(() => page.evaluate(() => document.fullscreenElement)).toBeNull();
  await sized(page, window);
}

/** The user leaves full screen by the browser's own way. */
export async function browserLeaves(page: Page): Promise<void> {
  if (named(page) !== "chromium") {
    await page.keyboard.press("Escape");
    return;
  }
  const session = await page.context().newCDPSession(page);
  const { windowId } = await session.send("Browser.getWindowForTarget");
  await session.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
}
