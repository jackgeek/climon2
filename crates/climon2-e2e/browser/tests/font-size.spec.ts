// WUI-13 at the Page layer (#1349): the size of the session's text, one
// value for each layout. The expectations are written from that row, from
// the resolutions it names and from the preferences' own page.
import type { Page } from "@playwright/test";
import { FRAME, choose, drawing, drawn, letter, shows } from "../drawn";
import { PREFERENCES, asked, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { signedIn } from "../pairing";
import { Touch, inRow } from "../phone";
import { keepsSize, long, resizesOnce } from "../resizing";
import { resizeWindow } from "../room";
import { seen, wheel } from "../scrolling";
import { CLEAR, shown } from "../shown";

const WIDE = { width: 1280, height: 720 };
const PHONE = { width: 390, height: 844 };
/** What the terminal keeps free for its scroll bar, in CSS pixels. */
const BAR = 14;

const smaller = (page: Page) => page.locator("#toolbar").getByRole("button", { name: "Smaller font" });
const larger = (page: Page) => page.locator("#toolbar").getByRole("button", { name: "Larger font" });

/** The size of the session's text in `page`, in CSS pixels. */
function size(page: Page): Promise<number> {
  return page.evaluate(() =>
    Number.parseFloat(getComputedStyle(document.querySelector("#terminal .xterm-rows") as Element).fontSize),
  );
}

/** The size of every other text of `page`, and the place of each part of it. */
function others(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    [...document.querySelectorAll("#view [id]:not(#terminal *)")].map((part) => {
      const { x, y, width, height } = part.getBoundingClientRect();
      // What a status says may change meanwhile, and its width with it.
      const place = part.closest(".status-items") ? [] : [x, y, width, height];
      return [part.id, getComputedStyle(part).fontSize, ...place].join(" ");
    }),
  );
}

/** The session of `page` has text of `pixels`, and as many cells as there is room for: the program says so too. */
async function fills(page: Page, pixels: number, frames: Frames): Promise<void> {
  expect(await size(page)).toBe(pixels);
  const wide = await letter(page);
  expect(Math.abs(wide - 0.6 * pixels)).toBeLessThanOrEqual(0.5);
  const room = await page.locator("#terminal").boundingBox();
  const line = await page.locator("#terminal .xterm-rows > div").first().boundingBox();
  if (!room || !line) {
    throw new Error("the terminal is not drawn");
  }
  expect(frames.latest).toMatchObject({
    columns: Math.floor((room.width - BAR) / wide),
    rows: Math.floor(room.height / line.height),
  });
}

test("WUI-13: smaller and larger change the session's text alone, in each layout by itself, and a reload keeps both @all", async ({ page, web, clocks, used }) => {
  await page.setViewportSize(WIDE);
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await long(page, clocks);
  await fills(page, 13, frames);
  const before = await others(page);
  const once = (act: () => Promise<void>) => resizesOnce(page, clocks, frames, act);

  // By the mouse. The keyboard stays in the session.
  await once(() => larger(page).click());
  await fills(page, 14, frames);
  await page.keyboard.type("a");
  await program.gets("a");
  await program.writes(CLEAR);
  await program.writesSize();
  await shows(page, clocks, `SIZE ${frames.latest.rows} ${frames.latest.columns}`);
  // Several in a row are one change.
  await once(async () => {
    for (let times = 0; times < 4; times += 1) {
      await larger(page).click();
    }
    await smaller(page).click();
  });
  await fills(page, 17, frames);

  // By the keyboard alone, which stays on the button to press it again.
  await page.keyboard.press("Control+s");
  for (let stops = 0; !(await smaller(page).evaluate((one) => one === document.activeElement)); stops += 1) {
    expect(stops).toBeLessThan(20);
    await page.keyboard.press("Tab");
  }
  await once(async () => {
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
  });
  await fills(page, 15, frames);
  await expect(smaller(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(larger(page)).toBeFocused();
  await once(() => page.keyboard.press("Enter"));
  await fills(page, 16, frames);
  // Back in the session, as it was before: the line of where the keyboard is goes.
  await page.keyboard.press("Escape");
  await expect(page.locator("#away")).toBeHidden();
  expect(await others(page)).toEqual(before);
  expect(await program.got()).toBe("a");

  // The phone layout has its own, whatever was chosen in the wide one.
  await once(() => resizeWindow(page, PHONE.width, PHONE.height));
  await fills(page, 12, frames);
  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "SIZE");
  await long(page, clocks);
  await fills(page, 12, frames);
  await once(() => resizeWindow(page, WIDE.width, WIDE.height));
  await fills(page, 16, frames);
  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "SIZE");
  await long(page, clocks);
  await fills(page, 16, frames);
  expect(await others(page)).toEqual(before);
});

test("WUI-13: on a phone a finger and the keyboard change the size with the key row's buttons", async ({ page, web, clocks, used }, info) => {
  const frames = new Frames(page);
  await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await long(page, clocks);
  await drawing(clocks, "the session at the page's size", async () =>
    frames.latest.columns === frames.sizes.at(-1)?.columns && frames.latest.rows === frames.sizes.at(-1)?.rows ? true : undefined,
  );
  await fills(page, 12, frames);
  // The row goes sideways to its end, where the font buttons are, and stays there.
  await inRow(page.locator("#key-settings"));
  const before = await others(page);
  const once = (act: () => Promise<void>) => resizesOnce(page, clocks, frames, act);
  const [less, more] = ["Smaller font", "Larger font"].map((name) => page.locator("#key-row").getByRole("button", { name }));
  // They are at the right, before Settings (resolution #1139, item 6).
  expect(await page.locator("#key-row button:not(.key):visible").evaluateAll((all) => all.map((one) => one.id))).toEqual([
    "key-sessions",
    "key-compose",
    "key-copy",
    "key-smaller-font",
    "key-larger-font",
    "key-full-screen",
    "key-settings",
  ]);
  await once(async () => touch.taps(await inRow(page.locator("#key-larger-font"))));
  await fills(page, 13, frames);
  await once(async () => touch.taps(await inRow(page.locator("#key-smaller-font"))));
  await fills(page, 12, frames);
  await more.focus();
  await once(() => page.keyboard.press("Enter"));
  await fills(page, 13, frames);
  await less.focus();
  await once(async () => {
    await page.keyboard.press("Enter");
    await page.keyboard.press("Enter");
  });
  await fills(page, 11, frames);
  expect(await others(page)).toEqual(before);
  await page.screenshot({ path: info.outputPath("phone-11.png") });
  // The wide layout of the same device has the wide size.
  await once(() => resizeWindow(page, WIDE.width, WIDE.height));
  await fills(page, 13, frames);
});

test("WUI-13: the size ends at 6 and at 40 pixels, where its button says so and does nothing @all", async ({ page, web, clocks }) => {
  await given(page, web, "text");
  await shows(page, clocks, "text");
  const chosen = async () => (await asked(page, "preference_set")).map(({ name, value }) => [name, value]);
  for (const [size_, at, other, end] of [
    [7, smaller(page), larger(page), 6],
    [39, larger(page), smaller(page), 40],
  ] as const) {
    await tell(page, [{ ...PREFERENCES, font_size_wide: size_ }]);
    await expect.poll(() => size(page)).toBe(size_);
    await expect(at).not.toHaveAttribute("aria-disabled", "true");
    const before = (await chosen()).length;
    await at.focus();
    await page.keyboard.press("Enter");
    expect(await size(page)).toBe(end);
    await expect(at).toHaveAttribute("aria-disabled", "true");
    await expect(other).not.toHaveAttribute("aria-disabled", "true");
    // A keyboard user is not thrown off the button.
    await expect(at).toBeFocused();
    await page.keyboard.press("Enter");
    // A real click: Playwright's own waits until such a button is enabled.
    await at.click({ force: true });
    expect(await size(page)).toBe(end);
    expect((await chosen()).slice(before)).toEqual([["font_size_wide", end]]);
    const { id } = (await asked(page, "preference_set")).at(-1) as { id: number };
    await tell(page, [{ type: "result", id, error: null }]);
  }
});

test("WUI-13: the key row has the font buttons that the user keeps in it", async ({ page, web }) => {
  await given(page, web, "text");
  await (await Touch.on(page)).primary(true);
  const [less, more] = ["#key-smaller-font", "#key-larger-font"].map((id) => page.locator(id));
  for (const [names, shows] of [
    [[], [false, false]],
    [["web.font_smaller"], [true, false]],
    [["web.font_larger"], [false, true]],
    [["web.font_smaller", "web.font_larger"], [true, true]],
  ] as const) {
    await tell(page, [{ ...PREFERENCES, key_row: ["sessions.large", ...names, "web.settings"] }]);
    await expect.poll(async () => [await less.isVisible(), await more.isVisible()]).toEqual(shows);
  }
});

test("WUI-13: a web view that does not hold the session changes its size in none @all", async ({ page, context, web, clocks, used }) => {
  await page.setViewportSize(WIDE);
  const program = await shown(page, web, clocks, used);
  // Two more of the browser. The last one takes the session.
  const phone = await context.newPage();
  await phone.setViewportSize(PHONE);
  const holder = await context.newPage();
  await holder.setViewportSize({ width: 1000, height: 600 });
  const frames = new Frames(holder);
  for (const other of [phone, holder]) {
    await other.goto(web.address);
    await signedIn(other);
  }
  await choose(holder, "Fixture");
  await shows(holder, clocks, "ready");
  await expect(page.getByRole("button", { name: "Take control" })).toBeVisible();
  await long(holder, clocks);

  // The holder's layout has another value, so nothing of it changes.
  await phone.bringToFront();
  await keepsSize(holder, clocks, frames, async () => {
    const changed = phone.evaluate(() => {
      // Without a touch screen no button for it is in sight there yet (#1396).
      (document.querySelector("#key-larger-font") as HTMLElement).click();
    });
    await changed;
    await expect.poll(() => size(phone)).toBe(13);
  });
  expect(await size(holder)).toBe(13);
  // A web view in the same layout has the same value: the holder's session
  // takes one new size, which is the holder's and not that of the other.
  await page.bringToFront();
  await resizesOnce(holder, clocks, frames, async () => {
    await larger(page).click();
    await expect.poll(() => size(holder)).toBe(14);
  });
  await fills(holder, 14, frames);
  await program.writes(CLEAR);
  await program.writesSize();
  await shows(holder, clocks, `SIZE ${frames.latest.rows} ${frames.latest.columns}`);
});

/** Rows `from` to `to`, each with its number. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** The rows of `page` that are wholly in sight. */
async function inSight(page: Page): Promise<string[]> {
  const rows = await page.evaluate(() => {
    const pane = (document.querySelector("#terminal .xterm") as HTMLElement).getBoundingClientRect();
    return [...document.querySelectorAll("#terminal .xterm-rows > div")].map((row) => {
      const { top, bottom } = row.getBoundingClientRect();
      return top >= pane.top - 1 && bottom <= pane.bottom + 1;
    });
  });
  return (await seen(page)).filter((_, at) => rows[at]);
}

function until(page: Page, clocks: Clocks, what: string, wanted: (rows: string[]) => boolean) {
  return drawing(clocks, what, async () => {
    const rows = await inSight(page);
    return wanted(rows) ? rows : undefined;
  });
}

test("WUI-13: retained history keeps its cells and the user's place at every size, and no session is resized @all", async ({ page, web, clocks }, info) => {
  await page.setViewportSize({ width: 900, height: 420 });
  await given(page, web, "live");
  const message = "Disconnected · Reconnecting... · read-only history";
  await tell(page, [
    sessions([row("1", { title: "Fixture" })]),
    { type: "selection", session: "1", view: "history", control: "history", message, older_omitted: false },
    { type: "show", restoration: 2, session: "1", columns: 120, rows: 40 },
  ]);
  await page.evaluate((output) => gives(output), `${numbered(1, 300).slice(2)}\x1b[40;111HFAR-RIGHT`);
  await until(page, clocks, "the newest row", (rows) => rows.at(-1)?.startsWith("row 300.") ?? false);
  const sized = async (pixels: number) => {
    await tell(page, [{ ...PREFERENCES, font_size_wide: pixels }]);
    await expect.poll(() => size(page)).toBe(pixels);
    await clocks.advance(FRAME);
    await long(page, clocks);
    const { columns, rows } = await drawn(page);
    expect([columns, rows.length], `${pixels} pixels`).toEqual([120, 40]);
  };
  // A user at the newest row stays there.
  for (const pixels of [30, 6, 13]) {
    await sized(pixels);
    expect((await inSight(page)).at(-1), `${pixels} pixels`).toMatch(/^row 300\./);
  }
  // One who reads back stays on the row at the top, and on the column at the left.
  await page.locator("#terminal textarea").focus();
  await page.keyboard.press("PageUp");
  await page.keyboard.press("PageUp");
  await page.keyboard.press("PageUp");
  await page.keyboard.press("ArrowRight");
  await clocks.advance(FRAME);
  const [first] = await inSight(page);
  expect(first).not.toMatch(/^row (300|1)\./);
  const across = () =>
    page.evaluate(() => {
      const pane = document.querySelector("#terminal .xterm") as HTMLElement;
      return pane.scrollLeft / ((document.querySelector("#terminal .xterm-screen") as HTMLElement).clientWidth / 120);
    });
  const column = await across();
  for (const pixels of [20, 40, 16]) {
    await sized(pixels);
    expect((await inSight(page))[0], `${pixels} pixels`).toBe(first);
    expect(Math.abs((await across()) - column), `${pixels} pixels`).toBeLessThan(0.2);
  }
  await page.screenshot({ path: info.outputPath("history-16.png") });
  // The wheel and the keys go on from there, a row for a row.
  const number = (rows: string[]) => Number(/^row (\d+)\./.exec(rows[0])?.[1]);
  await page.keyboard.press("ArrowUp");
  await until(page, clocks, "one row back", (rows) => number(rows) === number([first]) - 1);
  await page.keyboard.press("ArrowDown");
  await until(page, clocks, "the row again", (rows) => rows[0] === first);
  await page.keyboard.press("Home");
  await until(page, clocks, "the first row", (rows) => rows[0] === "row 1.");
  await page.keyboard.press("End");
  await until(page, clocks, "the newest row", (rows) => rows.at(-1)?.startsWith("row 300.") ?? false);
});

test("WUI-13: a finished session's history is not resized or made anew for another size", async ({ page, web, clocks, used }) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await long(page, clocks);
  await program.writes(numbered(1, 200));
  await shows(page, clocks, "row 200.");
  await program.runs(`rm "$HOME/Fixture.told"; kill $!; wait; exit 0`);
  await drawing(clocks, "the banner", async () => ((await page.locator("#banner").isVisible()) ? true : undefined));
  const cells = await drawn(page);
  const pictures = frames.shows.length;
  await wheel(page, -400);
  const [first] = await until(page, clocks, "older rows", (rows) => !rows.includes("row 200."));
  for (let times = 0; times < 6; times += 1) {
    await larger(page).click();
  }
  expect(await size(page)).toBe(19);
  await long(page, clocks);
  expect((await inSight(page))[0]).toBe(first);
  const now = await drawn(page);
  expect([now.columns, now.rows.length]).toEqual([cells.columns, cells.rows.length]);
  expect(frames.shows.length).toBe(pictures);
  await expect(page.locator("#control")).toHaveText("Read-only");
});

test("WUI-13: a user who is scrolled back in a live session stays on their rows, and scrolls on from there @all", async ({ page, web, clocks }) => {
  await given(page, web, numbered(1, 100).slice(2));
  await shows(page, clocks, "row 100.");
  await wheel(page, -300);
  const [first] = await drawing(clocks, "older rows", async () => {
    const rows = await seen(page);
    return rows.includes("row 100.") ? undefined : rows;
  });
  const reports = async () => (await asked(page, "report")).filter(({ scrolled }) => !scrolled).length;
  const live = await reports();
  for (const pixels of [40, 6, 21]) {
    await tell(page, [{ ...PREFERENCES, font_size_wide: pixels }]);
    await expect.poll(() => size(page)).toBe(pixels);
    await clocks.advance(FRAME);
    expect((await seen(page))[0], `${pixels} pixels`).toBe(first);
  }
  expect(await reports(), "never said to be at the newest output").toBe(live);
  // On to the newest output, which no old height of a row keeps out of reach.
  await page.getByRole("button", { name: "↓ Live" }).click();
  await drawing(clocks, "the newest row", async () => ((await seen(page)).at(-1) === "row 100." ? true : undefined));
});

test("WUI-13: every cell is in its place at every size @all", async ({ page, web, clocks }) => {
  const columns = 200;
  await given(page, web, "live");
  await tell(page, [{ type: "show", restoration: 2, session: "1", columns, rows: 10 }]);
  const letters = "WiMl.0@gj|_-+=<>".repeat(20).slice(0, columns);
  // The last row changes its colour three times in four cells.
  const looks = [...["\x1b[0m", "\x1b[1m", "\x1b[3m"].map((look) => look + letters), "\x1b[0m" + "\x1b[31ma\x1b[0m\u2502 b".repeat(columns / 4)];
  await page.evaluate((output) => gives(output), looks.join("\r\n"));
  await shows(page, clocks, letters);
  for (let pixels = 6; pixels <= 40; pixels += 1) {
    await tell(page, [{ ...PREFERENCES, font_size_wide: pixels }]);
    await expect.poll(() => size(page)).toBe(pixels);
    await clocks.advance(FRAME);
    const { width, high, off } = await page.evaluate((columns) => {
      const rows = [...document.querySelectorAll("#terminal .xterm-rows > div")];
      const boxes = rows.map((row) => row.getBoundingClientRect());
      const width = boxes[0].width / columns;
      let off = 0;
      for (const [at, row] of rows.slice(0, 4).entries()) {
        const texts = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
        let column = 0;
        for (let text = texts.nextNode() as Text | null; text; text = texts.nextNode() as Text | null) {
          for (let letter = 0; letter < text.data.length && column < columns; letter += 1, column += 1) {
            const range = document.createRange();
            range.setStart(text, letter);
            range.setEnd(text, letter + 1);
            off = Math.max(off, Math.abs(range.getBoundingClientRect().left - boxes[at].left - column * width));
          }
        }
      }
      const gaps = boxes.slice(1).map((box, at) => box.top - boxes[at].bottom);
      return { width, high: Math.max(...gaps.map(Math.abs)), off };
    }, columns);
    expect(Math.abs(width - (await letter(page))), `the width of a cell at ${pixels}`).toBeLessThan(0.02);
    expect(high, `the space between rows at ${pixels}`).toBeLessThan(0.1);
    // Within a third of the narrowest cell. WebKit rounds the place of each piece of a row.
    expect(off, `the furthest letter from its cell at ${pixels}`).toBeLessThan(1.6);
  }
});
