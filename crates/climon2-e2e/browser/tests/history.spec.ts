// WSEL-08 at the Page layer (#1372): what was kept of a session that ended,
// or that is not connected, in pages of different sizes. Every expectation
// is written from that row, from the banners that the acceptance page lists
// and from the web view protocol's pages, and what a page shows is read from
// the browser. How a session is lost and comes back in several web views is
// the Web layer's (web_history.rs).
import type { Page } from "@playwright/test";
import { FRAME, choose, drawing, shows } from "../drawn";
import { row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { Touch, middle } from "../phone";
import { signedIn } from "../pairing";
import { noticed, resizeWindow } from "../room";
import { seen, wheel } from "../scrolling";
import { shown } from "../shown";

test.use({ hasTouch: true });

const banner = (page: Page) => page.locator("#banner");
const control = (page: Page) => page.locator("#control");

/** The rows of `page` that are in sight now, wholly: neither under the banner nor out of the room. */
async function inSight(page: Page): Promise<string[]> {
  const rows = await page.evaluate(() => {
    const pane = (document.querySelector("#terminal .xterm") as HTMLElement).getBoundingClientRect();
    const rows = [...document.querySelectorAll("#terminal .xterm-rows > div")];
    return rows.map((row) => {
      const { top, bottom } = row.getBoundingClientRect();
      return top >= pane.top - 1 && bottom <= pane.bottom + 1;
    });
  });
  return (await seen(page)).filter((_, at) => rows[at]);
}

/** Lets frames pass until the rows of `page` in sight are as `wanted` says. */
function until(page: Page, clocks: Clocks, what: string, wanted: (rows: string[]) => boolean) {
  return drawing(clocks, what, async () => {
    const rows = await inSight(page);
    return wanted(rows) ? rows : undefined;
  });
}

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** One finger goes down over the history that is in sight, stroke by stroke, until its rows in sight are as `wanted` says. */
async function strokes(page: Page, clocks: Clocks, touch: Touch, wanted: (rows: string[]) => boolean): Promise<void> {
  // The pane, not the rows: most of those may be out of sight, under what is around it.
  const { x, y } = await middle(page, "#terminal .xterm");
  for (let count = 0; !wanted(await inSight(page)); count += 1) {
    expect(count).toBeLessThan(40);
    await touch.draws({ x, y: y - 50 }, { x, y: y + 50 });
    await clocks.advance(FRAME);
  }
}

/** What the browser's own copy takes of the row of `page` that reads `text`, once the user dragged over it. */
async function copies(page: Page, clocks: Clocks, text: string): Promise<string> {
  await page.bringToFront();
  const row = page.locator("#terminal .xterm-rows > div").filter({ hasText: text }).first();
  const { x, y, height } = (await row.boundingBox()) as { x: number; y: number; height: number };
  // Past the sidebar's edge, which can be dragged, and still in the first half of the first letter.
  await page.mouse.move(x + 3.5, y + height / 2);
  await page.mouse.down();
  await page.mouse.move(x + 400, y + height / 2, { steps: 4 });
  await page.mouse.up();
  await clocks.advance(FRAME);
  await page.evaluate(() => {
    document.addEventListener(
      "copy",
      ({ clipboardData }) => {
        document.body.dataset.copied = clipboardData?.getData("text/plain");
      },
      { once: true },
    );
  });
  await page.keyboard.press("ControlOrMeta+c");
  await expect.poll(() => page.evaluate(() => document.body.dataset.copied)).toBeDefined();
  return page.evaluate(() => {
    const { copied } = document.body.dataset;
    delete document.body.dataset.copied;
    return (copied ?? "").trim();
  });
}

test("WSEL-08: three pages of different sizes read a finished session, each at its own place @all", async ({ page, context, web, clocks, used }, info) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  const program = await shown(page, web, clocks, used);
  await program.writes(numbered(1, 200));
  await shows(page, clocks, "row 200.");
  await page.keyboard.type("a");
  await program.gets("a");
  // The one that has the session has more room than the first and less than the last.
  const pages = [page];
  for (const [width, height] of [
    [1500, 900],
    [1200, 700],
  ]) {
    const other = await context.newPage();
    await other.setViewportSize({ width, height });
    await other.goto(web.address);
    await signedIn(other);
    pages.push(other);
  }
  const [small, large, holder] = pages;
  const frames = new Frames(holder);
  await holder.reload();
  await signedIn(holder);
  await choose(holder, "Fixture");
  await shows(holder, clocks, "row 200.");
  // Its user is scrolled back as the session ends, and stays there.
  await wheel(holder, -800);
  const back = await until(holder, clocks, "older rows", (rows) => !rows.includes("row 200."));
  const pictures = frames.shows.length;
  // Its pipe goes with it: nothing waits to tell it anything more.
  await program.runs(`rm "$HOME/Fixture.told"; kill $!; wait; exit 2`);
  const words = "Failed (exit 2) · read-only history";
  await drawing(clocks, "the banner", async () => ((await banner(holder).isVisible()) ? true : undefined));
  await expect(banner(holder)).toHaveText(words);
  await expect(control(holder)).toHaveText("Read-only");
  await expect(holder.locator("#error")).toHaveText("");
  expect(await seen(holder)).toEqual(expect.arrayContaining(back));
  expect(frames.shows.length).toBe(pictures);
  await holder.screenshot({ path: info.outputPath("finished-scrolled-back.png") });

  await choose(large, "Fixture");
  for (const reader of [small, large]) {
    await until(reader, clocks, "the newest row", (rows) => rows.includes("row 200."));
    await expect(banner(reader)).toHaveText(words);
    await expect(control(reader)).toHaveText("Read-only");
  }
  // Each reaches the first row of all, by the keyboard, and leaves the others where they are.
  await small.bringToFront();
  await small.locator("#terminal textarea").focus();
  await small.keyboard.press("Home");
  await until(small, clocks, "the first row", (rows) => rows[0] === "ready");
  await expect(small.getByRole("button", { name: "↓ Live" })).toBeVisible();
  await small.screenshot({ path: info.outputPath("finished-smaller-than-its-history.png") });
  expect((await inSight(large)).at(-1)).toBe("row 200.");
  expect(await seen(holder)).toEqual(expect.arrayContaining(back));
  // Nothing typed reaches the session, or moves the user from where they are.
  for (const reader of pages) {
    const before = await seen(reader);
    await reader.bringToFront();
    await reader.locator("#terminal textarea").focus();
    await reader.keyboard.type("LOST");
    await clocks.advance(FRAME);
    expect(await seen(reader)).toEqual(before);
    const row = (await inSight(reader)).find((one) => one.startsWith("row ")) as string;
    expect(await copies(reader, clocks, row)).toBe(row);
  }
  expect(await program.got()).toBe("a");
  expect(frames.typed).toEqual([]);
});

/** The banner of each state of a session that is not connected. */
const LOST = [
  "Disconnected · Reconnecting... · read-only history",
  "Link lost · Reconnecting... · read-only history",
  "Dialling · Reconnecting... · read-only history",
  "Unavailable · Not reconnecting: the session daemon speaks another protocol · read-only history",
  "Session no longer exists",
];

test("WSEL-08: the history of a lost session, larger than the page, is scrolled and panned, and goes once the session is back @all", async ({ page, web, clocks }, info) => {
  await page.setViewportSize({ width: 900, height: 420 });
  await given(page, web, "\x1b[?1000hlive");
  await page.locator("#terminal textarea").focus();
  const room = () => page.evaluate(() => sent.filter((one) => one.includes('"report"')).map((one) => JSON.parse(one).size));
  await clocks.advance(1000);
  const reported = (await room()).at(-1);
  const kept = { type: "selection", session: "1", view: "history", control: "history", older_omitted: false };
  for (const message of LOST) {
    await tell(page, [{ ...kept, message }]);
    await expect(banner(page)).toHaveText(message);
  }
  expect((await seen(page))[0]).toBe("live");

  // The history of another size, whose last column is far out of the page.
  await tell(page, [
    { ...kept, message: LOST[0] },
    { type: "show", restoration: 2, session: "1", columns: 200, rows: 60 },
  ]);
  const wide = `${numbered(1, 300).slice(2)}\x1b[60;191HFAR-RIGHT`;
  await page.evaluate((output) => gives(output), wide);
  await until(page, clocks, "the newest row", (rows) => rows.some((row) => row.startsWith("row 300.")));
  await page.keyboard.press("PageUp");
  await until(page, clocks, "older rows", (rows) => !rows.some((row) => row.startsWith("row 300.")));
  await page.screenshot({ path: info.outputPath("disconnected-scrolled-back.png") });
  await page.keyboard.press("Home");
  await until(page, clocks, "the first row", (rows) => rows[0] === "row 1.");
  await page.keyboard.press("End");
  await until(page, clocks, "the last row", (rows) => rows.at(-1)?.startsWith("row 300.") ?? false);
  // Across, by the keyboard.
  const across = () => page.locator("#terminal .xterm").evaluate(({ scrollLeft }) => scrollLeft);
  expect(await across()).toBe(0);
  for (let presses = 0; presses < 25; presses += 1) {
    await page.keyboard.press("ArrowRight");
  }
  const edges = await page.evaluate(() => {
    const [pane, screen] = [".xterm", ".xterm-screen"].map((part) =>
      (document.querySelector(`#terminal ${part}`) as HTMLElement).getBoundingClientRect().right,
    );
    return pane - screen;
  });
  expect(edges).toBeGreaterThanOrEqual(-1);
  // By the wheel, through the history and then through the rows that the page has no room for.
  for (let turns = 0; (await inSight(page))[0] !== "row 1."; turns += 1) {
    // Browsers differ in how far one turn goes: a row at least.
    expect(turns).toBeLessThan(300);
    await page.mouse.move(600, 300);
    await page.mouse.wheel(0, -1000);
    await clocks.advance(FRAME);
  }
  expect(await input(page)).toEqual([]);
  await clocks.advance(1000);
  expect((await room()).at(-1)).toEqual(reported);

  // The session is connected again: nothing of its history is left.
  await tell(page, [{ ...kept, view: "live", control: "acquiring", message: null }]);
  await expect(banner(page)).toBeHidden();
  await drawing(clocks, "the history to go", async () => ((await seen(page)).every((row) => row === "") ? true : undefined));
  await tell(page, [{ type: "show", restoration: 3, session: "1", columns: 60, rows: 10 }]);
  await page.evaluate(() => gives("back"));
  await shows(page, clocks, "back");
  await page.keyboard.type("k");
  await expect.poll(() => input(page)).toEqual(["input k"]);
});

test("WSEL-08: one finger scrolls the history of a session and then pans what the page has no room for", async ({ page, web, clocks }) => {
  await page.setViewportSize({ width: 900, height: 420 });
  await given(page, web, "live");
  await tell(page, [
    { type: "selection", session: "1", view: "history", control: "history", message: LOST[0], older_omitted: false },
    { type: "show", restoration: 2, session: "1", columns: 60, rows: 30 },
  ]);
  await page.evaluate((output) => gives(output), numbered(1, 32).slice(2));
  await until(page, clocks, "the newest row", (rows) => rows.at(-1) === "row 32.");
  await strokes(page, clocks, await Touch.on(page), (rows) => rows[0] === "row 1.");
});

test("WSEL-08: on a phone the history is read above the strip, and a sheet over it leaves it where it was", async ({ page, web, clocks }, info) => {
  await given(page, web, "live");
  await resizeWindow(page, 390, 844);
  const touch = await Touch.on(page);
  await touch.primary(true);
  // The banner is longer than the page is wide.
  const message = LOST[3];
  await tell(page, [
    sessions([row("1", { title: "Fixture", state: "unavailable", letter: "U", status: "Unavailable" })]),
    { type: "selection", session: "1", view: "history", control: "history", message, older_omitted: false },
    { type: "show", restoration: 2, session: "1", columns: 120, rows: 50 },
  ]);
  // Each row says its columns too, up to the last.
  const columns = Array.from({ length: 11 }, (_, at) => `${at + 1}0`.padEnd(10, "-")).join("");
  const rows = Array.from({ length: 200 }, (_, at) => `row ${at + 1}.`.padEnd(10) + columns);
  await page.evaluate((output) => gives(output), rows.join("\r\n"));
  await until(page, clocks, "the newest row", (rows) => rows.at(-1)?.startsWith("row 200.") ?? false);
  await clocks.advance(1000);
  const sent = () => page.evaluate(() => globalThis.sent.filter((one) => one.includes('"size"')).map((one) => JSON.parse(one).size));
  const size = (await sent()).at(-1);

  // The banner, the history and the strip are one under the other, and nothing is wider than the page.
  const box = async (selector: string) => {
    const { x, y, width, height } = (await page.locator(selector).boundingBox()) as { x: number; y: number; width: number; height: number };
    return { left: x, right: x + width, top: y, bottom: y + height };
  };
  await expect(banner(page)).toHaveText(message);
  const [words, pane, strip] = [await box("#banner"), await box("#terminal .xterm"), await box("#strip")];
  expect(words).toMatchObject({ left: 0, right: 390, top: 0 });
  expect(await banner(page).evaluate((one) => one.scrollWidth <= one.clientWidth)).toBe(true);
  expect(pane).toEqual({ left: 0, right: 390, top: words.bottom, bottom: strip.top });
  await expect(page.locator("#strip-label")).toHaveText("Fixture");
  await expect(page.locator("#strip-control")).toHaveText("Read-only");

  // One finger goes back in it and across it.
  const across = () => page.locator("#terminal .xterm").evaluate(({ scrollLeft }) => scrollLeft);
  await strokes(page, clocks, touch, (rows) => !rows.some((one) => one.startsWith("row 200.")));
  const { x, y } = await middle(page, "#terminal .xterm");
  const far = await page.locator("#terminal .xterm").evaluate(({ scrollWidth, clientWidth }) => scrollWidth - clientWidth);
  expect(far).toBeGreaterThan(300);
  for (let count = 0; (await across()) < far - 1; count += 1) {
    expect(count).toBeLessThan(40);
    await touch.draws({ x: x + 120, y }, { x: x - 120, y });
    await noticed(page);
  }
  const place = async () => ({ rows: await inSight(page), across: await across() });
  const read = await place();
  await page.screenshot({ path: info.outputPath("phone-history.png") });

  // The sheet lies over the history, and what is typed or tapped meanwhile moves nothing in it.
  await touch.taps(await middle(page, "#key-sessions"));
  await expect(page.locator("#list")).toBeVisible();
  await expect(page.locator("#list-rows button[data-session]")).toHaveAttribute("title", /Unavailable/);
  expect((await box("#list")).top).toBeGreaterThan(words.bottom);
  await page.keyboard.press("PageUp");
  // Nothing of the history is over the sheet, its scroll bar neither.
  const over = await page.evaluate(() => {
    const bars = [...document.querySelectorAll("#terminal .scrollbar")].map((bar) => bar.getBoundingClientRect());
    const sheet = (document.querySelector("#list") as HTMLElement).getBoundingClientRect();
    const covered = bars.filter(({ width, right, bottom }) => width > 0 && right <= innerWidth && bottom > sheet.top);
    // The rows of a terminal are a hidden thing to a pointer while a sheet is open, so what is drawn is asked.
    (document.querySelector("#terminal") as HTMLElement).inert = false;
    const top = covered.map(({ left, right }) => document.elementFromPoint((left + right) / 2, sheet.bottom - 200));
    (document.querySelector("#terminal") as HTMLElement).inert = true;
    return top.map((one) => one?.closest("#list, #terminal")?.id);
  });
  expect(over).toEqual(["list"]);
  await page.screenshot({ path: info.outputPath("phone-history-under-the-sheet.png") });
  await touch.taps({ x: 100, y: 30 });
  await expect(page.locator("#list")).toBeHidden();
  await noticed(page);
  await clocks.advance(1000);
  expect(await place()).toEqual(read);
  // The keyboard's way to the sheet is open from the history too.
  await touch.taps(await middle(page, "#terminal .xterm"));
  await expect(page.locator("#terminal textarea")).toBeFocused();
  expect(await place()).toEqual(read);
  await page.keyboard.press("Control+s");
  await expect(page.locator("#list")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  expect(await place()).toEqual(read);
  expect(await input(page)).toEqual([]);
  expect((await sent()).at(-1)).toEqual(size);
});
