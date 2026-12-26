// WTERM-07 (#1377): the user reads back in a session's history while output
// arrives. The rows are read from what the browser shows, never from xterm.js.
import type { Page } from "@playwright/test";
import { FRAME, drawing, shows } from "../drawn";
import { Frames } from "../frames";
import { ROWS, given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import type { Program } from "../program";
import { Fingers, seen, toOldest, wheel, wheelHere } from "../scrolling";
import { shown } from "../shown";

test.use({ hasTouch: true });

const LIVE = "↓ Live";
const OLDER = "Older history is not shown";

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** Has `program` write `output`, which ends with the text `last`, and waits until the page has drawn it, in sight or not. */
async function writes(clocks: Clocks, frames: Frames, program: Program, output: string, last: string): Promise<void> {
  await program.writes(output);
  await drawing(clocks, `the page to draw ${last}`, async () => (frames.drew(last) ? true : undefined));
  // The browser shows it with the next frame.
  await clocks.advance(FRAME);
}

/** Has `program` write the rows `from` to `to`. */
const writesRows = (clocks: Clocks, frames: Frames, program: Program, from: number, to: number) =>
  writes(clocks, frames, program, numbered(from, to), `row ${to}.`);

/** Waits until the page shows other rows than `before`, and returns them. */
function moved(page: Page, clocks: Clocks, before: string[]): Promise<string[]> {
  return drawing(clocks, "the page to show other rows", async () => {
    const now = await seen(page);
    return now.join("\n") === before.join("\n") ? undefined : now;
  });
}

/** The middle of the terminal, in CSS pixels. */
async function centre(page: Page): Promise<[number, number]> {
  const box = await page.locator("#terminal .xterm-rows").boundingBox();
  return [Math.round((box?.x ?? 0) + (box?.width ?? 0) / 2), Math.round((box?.y ?? 0) + (box?.height ?? 0) / 2)];
}

/** The number in the first of `rows`. */
const first = (rows: string[]) => Number(/^row (\d+)\.$/.exec(rows[0])?.[1]);

/** The rows that a page of `count` shows when row `from` is its first. */
const rowsFrom = (from: number, count: number) => Array.from({ length: count }, (_, at) => `row ${from + at}.`);

const live = (page: Page) => page.getByRole("button", { name: LIVE });
const older = (page: Page) => page.getByText(OLDER, { exact: true });
const control = (page: Page) => page.locator("#control");

/** Shows a program's session, and taps it: on a touch device it has the keyboard only then. */
async function tapped(...shows: Parameters<typeof shown>): Promise<Program> {
  const program = await shown(...shows);
  await shows[0].locator("#terminal .xterm-screen").click();
  return program;
}

test("WTERM-07: by the wheel, the rows stay while output arrives, and the button and typing lead back", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const newest = await seen(page);
  const count = newest.length;
  expect(newest).toEqual(rowsFrom(201 - count, count));
  await expect(live(page)).toBeHidden();
  await expect(control(page)).toHaveText("Controlling");
  const { length: pictures } = frames.shows;
  const { length: sizes } = frames.sizes;

  await wheel(page, -400);
  const back = await moved(page, clocks, newest);
  expect(back).toEqual(rowsFrom(first(back), count));
  expect(first(back)).toBeLessThan(first(newest));
  await expect(live(page)).toBeVisible();
  await expect(older(page)).toBeHidden();
  await expect(control(page)).toHaveText("History");
  expect(frames.scrolled).toBe(true);

  await writesRows(clocks, frames, program, 201, 400);
  expect(await seen(page)).toEqual(back);
  // On from there, over the button too, and a little at a time as a touch pad does.
  await live(page).hover();
  await wheelHere(page, 100);
  const on = await moved(page, clocks, back);
  expect(first(on)).toBeGreaterThan(first(back));
  await writesRows(clocks, frames, program, 401, 420);
  expect(await seen(page)).toEqual(on);

  await live(page).click();
  expect(await moved(page, clocks, on)).toEqual(rowsFrom(421 - count, count));
  await expect(live(page)).toBeHidden();
  await expect(control(page)).toHaveText("Controlling");
  expect(frames.scrolled).toBe(false);
  await writesRows(clocks, frames, program, 421, 430);
  expect(await seen(page)).toEqual(rowsFrom(431 - count, count));

  // The click left the keyboard with the session. Typing leads back, and is sent.
  await wheel(page, -400);
  const again = await moved(page, clocks, rowsFrom(431 - count, count));
  await page.keyboard.type("k");
  await program.gets("k");
  expect(await moved(page, clocks, again)).toEqual(rowsFrom(431 - count, count));
  await expect(live(page)).toBeHidden();

  // The first row of all is the oldest there ever was, so nothing is said of older ones.
  await toOldest(page);
  await drawing(clocks, "the first row of all", async () => ((await seen(page))[0] === "ready" ? true : undefined));
  await expect(live(page)).toBeVisible();
  await expect(older(page)).toBeHidden();
  // All of it took no room of the session.
  expect(frames.sizes.length).toBe(sizes);
  expect(frames.shows.length).toBe(pictures);
});

test("WTERM-07: the button is reached and pressed by the keyboard, which the session then has", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const newest = await seen(page);
  await page.keyboard.press("Shift+PageUp");
  const back = await moved(page, clocks, newest);
  await page.keyboard.press("Control+s");
  await expect(page.locator("#sessions button")).toBeFocused();
  for (let stops = 0; !(await live(page).evaluate((button) => button === document.activeElement)); stops += 1) {
    expect(stops).toBeLessThan(20);
    await page.keyboard.press("Tab");
  }
  await page.keyboard.press("Enter");
  expect(await moved(page, clocks, back)).toEqual(newest);
  await expect(live(page)).toBeHidden();
  await page.keyboard.type("k");
  await program.gets("k");
});

test("WTERM-07: by one finger, the rows go with it and stay while output arrives, whatever has the mouse", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const count = (await seen(page)).length;
  const fingers = await Fingers.on(page);
  const top = 201 - count;

  await fingers.touch(1);
  await fingers.draw(0, 6);
  await clocks.advance(FRAME);
  expect(await seen(page)).toEqual(rowsFrom(top - 6, count));
  // The finger is still down, and the row that it touched was drawn anew.
  await writesRows(clocks, frames, program, 201, 300);
  expect(await seen(page)).toEqual(rowsFrom(top - 6, count));
  await fingers.draw(6, 4);
  await clocks.advance(FRAME);
  expect(await seen(page)).toEqual(rowsFrom(top - 4, count));
  await fingers.lift();
  await expect(live(page)).toBeVisible();
  expect(frames.scrolled).toBe(true);

  // Two fingers are the browser's.
  await fingers.touch(2);
  await fingers.draw(0, 3);
  await fingers.lift();
  await clocks.advance(FRAME);
  expect(await seen(page)).toEqual(rowsFrom(top - 4, count));

  // A program that asks for the mouse gets a tap, which is a click, and nothing of a finger that scrolls.
  await page.keyboard.type("k");
  await writes(clocks, frames, program, `\x1b[?1003h\x1b[?1006h${numbered(301, 310)}`, "row 310.");
  await page.touchscreen.tap(...(await centre(page)));
  await expect.poll(() => program.got()).toMatch(/^k(\x1b\[<\d+;\d+;\d+M)+\x1b\[<0;\d+;\d+m$/);
  const got = await program.got();
  await fingers.touch(1);
  await fingers.draw(0, 3);
  await fingers.lift();
  await clocks.advance(FRAME);
  expect(await seen(page)).toEqual(rowsFrom(311 - count - 3, count));
  await page.keyboard.type("k");
  await program.gets(`${got}k`);
  await expect(live(page)).toBeHidden();
});

test("WTERM-07: the alternate screen uncovers no history, and the normal one is where it was after it", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const newest = await seen(page);
  await wheel(page, -400);
  await moved(page, clocks, newest);

  await writes(clocks, frames, program, "\x1b[?1049h\x1b[2J\x1b[Hfull screen", "full screen");
  const full = await seen(page);
  expect(full.filter((row) => row)).toEqual(["full screen"]);
  await expect(live(page)).toBeHidden();
  expect(frames.scrolled).toBe(false);
  const fingers = await Fingers.on(page);
  const scrolls = async () => {
    await wheel(page, -400);
    await fingers.touch(1);
    await fingers.draw(0, 2);
    await fingers.lift();
    await clocks.advance(FRAME);
    expect(await seen(page)).toEqual(full);
  };
  await scrolls();
  await writes(clocks, frames, program, "\x1b[?1007h\x1b[Hfull  screen\x1b[Hfull screen ", "full screen ");
  expect(await program.got()).toBe("");
  // It asked for the cursor keys: one of the wheel, and one for each row of the finger.
  await scrolls();
  await program.gets("\x1b[A\x1b[A\x1b[A");
  // With the mouse it gets the wheel, once for three rows, where the finger is.
  await writes(clocks, frames, program, "\x1b[?1000h\x1b[?1006h\x1b[Hfull  screen\x1b[Hfull-screen ", "full-screen ");
  await fingers.touch(1);
  await fingers.draw(0, 6);
  await fingers.draw(6, 3);
  await fingers.lift();
  await expect.poll(() => program.got()).toMatch(/^(\x1b\[A){3}(\x1b\[<64;\d+;\d+M){2}\x1b\[<65;\d+;\d+M$/);
});

test("WTERM-07: after an alternate screen in which nobody typed, the same rows are there", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const newest = await seen(page);
  await wheel(page, -400);
  const back = await moved(page, clocks, newest);
  await writes(clocks, frames, program, "\x1b[?1049h\x1b[Hfull screen", "full screen");
  await wheel(page, 400);
  await writes(clocks, frames, program, `\x1b[?1049l${numbered(201, 230)}`, "row 230.");
  expect(await seen(page)).toEqual(back);
  await expect(live(page)).toBeVisible();

  // Typed into, it leaves the normal screen at its newest output.
  await writes(clocks, frames, program, "\x1b[?1049h\x1b[Hfull again", "full again");
  await page.keyboard.type("q");
  await program.gets("q");
  await writes(clocks, frames, program, `\x1b[?1049l${numbered(231, 240)}`, "row 240.");
  expect(await seen(page)).toEqual(rowsFrom(241 - newest.length, newest.length));
  await expect(live(page)).toBeHidden();
});

test("WTERM-07: a program that clears its history takes the user to its newest output", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await tapped(page, web, clocks, used);
  await writesRows(clocks, frames, program, 1, 200);
  const newest = await seen(page);
  await wheel(page, -400);
  await moved(page, clocks, newest);
  await writes(clocks, frames, program, "\x1b[H\x1b[2J\x1b[3Jcleared", "cleared");
  await expect(live(page)).toBeHidden();
  await writesRows(clocks, frames, program, 201, 300);
  expect(await seen(page)).toEqual(rowsFrom(301 - newest.length, newest.length));
  await expect(live(page)).toBeHidden();
});

test("WTERM-07: a history that is full loses its oldest rows, and says so at the oldest it has", async ({ page, web, clocks }) => {
  const most = 100_000;
  await given(page, web, `start${numbered(1, most + 100)}`);
  await shows(page, clocks, `row ${most + 100}.`);
  await wheel(page, -400);
  const newest = rowsFrom(most + 101 - ROWS, ROWS);
  const back = await moved(page, clocks, newest);
  await expect(live(page)).toBeVisible();
  await expect(older(page)).toBeHidden();
  // Each new row takes the oldest away, and those in sight stay.
  await page.evaluate((output) => gives(output), numbered(most + 101, most + 200));
  await clocks.advance(10 * FRAME);
  expect(await seen(page)).toEqual(back);

  await toOldest(page);
  const oldest = await moved(page, clocks, back);
  expect(oldest).toEqual(rowsFrom(most + 201 - ROWS - most, ROWS));
  await expect(older(page)).toBeVisible();
  await page.evaluate((output) => gives(output), numbered(most + 201, most + 250));
  expect(await moved(page, clocks, oldest)).toEqual(rowsFrom(251 - ROWS, ROWS));
  await expect(older(page)).toBeVisible();
  await expect(live(page)).toBeVisible();
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await page.keyboard.type("k");
  await shows(page, clocks, `row ${most + 250}.`);
  await expect(older(page)).toBeHidden();
  expect(await input(page)).toEqual(["input k"]);
});

test("WTERM-07: a history that came without its older rows says so at the oldest it has", async ({ page, web, clocks }) => {
  await given(page, web, `start${numbered(1, 50)}`, true);
  await shows(page, clocks, "row 50.");
  await expect(older(page)).toBeHidden();
  await wheel(page, -100);
  const back = await moved(page, clocks, rowsFrom(51 - ROWS, ROWS));
  await expect(older(page)).toBeHidden();
  await toOldest(page);
  const oldest = await moved(page, clocks, back);
  expect(oldest[0]).toBe("start");
  await expect(older(page)).toBeVisible();
});
