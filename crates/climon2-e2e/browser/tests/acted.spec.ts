// `acted` at the Page layer (#2181): the page says when its user does
// something that sends nothing else, and says nothing of what it does by
// itself. Every expectation is written from the ticket and from the web view
// protocol (`acted`, and README.md, "How many web views"). What the web
// monitor makes of it is held at the Web layer (`tests/web_sixteen.rs`).
import type { Page } from "@playwright/test";
import { connected, cut, waits, watched } from "../attempts";
import { drawing, shows } from "../drawn";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { resizeWindow, settles } from "../room";
import { drags, seen, wheel } from "../scrolling";
import { shown } from "../shown";

/** For how long a use stands for those after it, in ms. */
const OFTEN = 10_000;

/** Lets `millis` pass, a few seconds at a time, so that the page and its web monitor go on hearing of each other. */
async function passes(clocks: Clocks, millis: number): Promise<void> {
  for (let left = millis; left > 0; left -= 4000) {
    await clocks.advance(Math.min(left, 4000));
  }
}

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** Waits until `page` shows older rows than `newest`. */
async function back(page: Page, clocks: Clocks, newest: string): Promise<void> {
  await expect
    .poll(async () => {
      await clocks.advance(20);
      return (await seen(page)).includes(newest);
    })
    .toBe(false);
}

test("scrolling back, selecting text and opening a panel are each said, and output and a new size are not @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  /** The page has said it `times` times in all once this one was, which nothing before it was. */
  const said = async (times: number) => {
    await clocks.advance(1);
    await expect.poll(() => frames.acted).toBe(times);
  };

  // To choose the session was a request, and no more is said of it. What
  // comes now is no act of the user.
  await passes(clocks, OFTEN);
  await program.writes(numbered(1, 200));
  await shows(page, clocks, "row 200.");
  const sizes = frames.sizes.length;
  await resizeWindow(page, 1000, 600);
  await settles(page, clocks);
  await expect.poll(() => frames.sizes.length).toBe(sizes + 1);
  // The picture of before has the same rows, and one that came later would end the scrolling back below.
  await drawing(clocks, "the session at its new size", async () =>
    frames.latest.columns === frames.sizes[sizes].columns && frames.latest.rows === frames.sizes[sizes].rows && frames.drew("row 200.")
      ? true
      : undefined,
  );
  await passes(clocks, OFTEN);

  await wheel(page, -400);
  await said(1);
  await back(page, clocks, "row 200.");
  // Another within the 10 seconds is not said.
  await passes(clocks, OFTEN / 2);
  await wheel(page, -400);
  await passes(clocks, OFTEN);

  await drags(page, (await seen(page))[3]);
  await said(2);
  await passes(clocks, OFTEN);

  await page.locator("#settings").click();
  await expect(page.locator("#settings-panel")).toBeVisible();
  await said(3);
  await page.keyboard.press("Escape");
  await expect(page.locator("#settings-panel")).toBeHidden();
  await passes(clocks, OFTEN);

  // What the user types says it by itself.
  await page.locator("#terminal .xterm-screen").click();
  await said(4);
  await passes(clocks, OFTEN);
  await page.keyboard.type("x");
  await program.gets("x");
  await passes(clocks, OFTEN / 2);
  await wheel(page, -400);
  await passes(clocks, OFTEN);
  await wheel(page, -400);
  await said(5);
});

test("nothing is said while the connection is lost, nor of connecting again @all", async ({ page, context, web, clocks, used }) => {
  await watched(page);
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await program.writes(numbered(1, 200));
  await shows(page, clocks, "row 200.");
  await passes(clocks, OFTEN);

  await context.setOffline(true);
  await cut(page);
  await waits(page);
  await wheel(page, -400);
  await page.locator("#settings").click();
  await page.clock.runFor(1);
  await expect(page.locator("#settings-panel")).toBeVisible();
  await page.keyboard.press("Escape");
  await context.setOffline(false);
  await connected(page);
  await shows(page, clocks, "row 200.");
  await passes(clocks, OFTEN);
  await shows(page, clocks, "row 200.");

  await wheel(page, -400);
  await clocks.advance(1);
  await expect.poll(() => frames.acted).toBe(1);
});
