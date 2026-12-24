// The room that the page has for a session, and when a change of it has come
// to the page. The browser tells the page of a new size with its next frame,
// which the page's stopped clock has no part in.
import { type Page, expect } from "@playwright/test";
import type { Clocks } from "./harness";

/** How long the session's room must keep its size before the page reports it, in ms. */
export const REST = 150;

/** Waits until the browser has told the page of the size its session's room has now. */
export async function noticed(page: Page): Promise<void> {
  // Observers hear of a frame in the order they were made, the page's first.
  await page.evaluate(
    () =>
      new Promise<void>((heard) => {
        const mine = new ResizeObserver(() => {
          mine.disconnect();
          heard();
        });
        mine.observe(document.body);
      }),
  );
}

/** Gives the window of `page` another size, and waits until the page knows of it. */
export async function resizeWindow(page: Page, width: number, height: number): Promise<void> {
  await page.setViewportSize({ width, height });
  await expect
    .poll(() => page.evaluate(() => `${innerWidth} ${innerHeight}`), { intervals: [1, 5, 20] })
    .toBe(`${width} ${height}`);
  await noticed(page);
}

/** Lets the room that changed count as settled, and not a millisecond more. */
export async function settles(page: Page, clocks: Clocks): Promise<void> {
  await noticed(page);
  await clocks.advance(REST);
}
