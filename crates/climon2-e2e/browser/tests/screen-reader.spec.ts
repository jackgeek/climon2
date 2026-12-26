// WACC-06 at the Page layer (#1426): Screen reader mode, while a full-screen
// program redraws without end. Every expectation is written from that row and
// from resolution #1141, items 6 to 11, and #1142, items 28, 29 and 37.
//
// No screen reader is run. The test reads the names and roles that a page
// gives one: in every browser as Playwright works them out from the page, and
// in Chromium from the browser's own accessibility tree.
import type { Page } from "@playwright/test";
import { FRAME, choose, drawing, drawn, shows, texts } from "../drawn";
import { BINDINGS, PREFERENCES, asked, tell } from "../fed";
import { ROWS, given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { documentText } from "../memory";
import { another, pair, signedIn } from "../pairing";
import { settings } from "../paired";
import { PHONE } from "../phone";
import { resizeWindow } from "../room";
import { shown } from "../shown";
import { toastGoes } from "../toast";

declare global {
  /** Each text that came into a region that is spoken. */
  var spoken: string[];
  /** How many changes there were to the rows that a screen reader has. */
  var changed: number;
}

/** How long the rows stay as they were given, in ms. */
const PACE = 1000;
/** For how long a page keeps what it shows after it was last told something, in ms. */
const KEPT = 600_000;
/** What a row with nothing on it says. */
const BLANK = "\u00a0";

const field = (page: Page) => page.getByRole("textbox", { name: "Terminal input" });
const list = (page: Page) => page.getByRole("list", { name: "Rows on the screen" });
const items = (page: Page) => list(page).getByRole("listitem");
const said = (page: Page) => items(page).allTextContents();
/** The rows of a session of `given` that begin with `first`. */
const screen = (...first: string[]) => [...first, ...Array.from({ length: ROWS - first.length }, () => BLANK)];

/** Runs the command `name` from the palette, by the keyboard. */
async function runs(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+p");
  await expect(page.locator("#palette-search")).toBeFocused();
  await page.locator("#palette-search").fill(name);
  await page.keyboard.press("Enter");
  await expect(page.locator("#palette-search")).toBeHidden();
}
const toggles = (page: Page) => runs(page, "Toggle screen reader mode");

/** Has `page` keep in `spoken` whatever comes into a region that is spoken. */
function hears(page: Page): Promise<void> {
  return page.evaluate(() => {
    globalThis.spoken = [];
    const REGION = "[aria-live]:not([aria-live=off]), [role=status], [role=alert], [role=log]";
    new MutationObserver((changes) => {
      for (const { target } of changes) {
        const region = (target instanceof Element ? target : target.parentElement)?.closest(REGION);
        if (region?.textContent) {
          spoken.push(region.textContent);
        }
      }
    }).observe(document, { subtree: true, childList: true, characterData: true });
  });
}

/** The program of `given` draws its whole screen anew `frames` times, a frame of the page each. The first is numbered `from`. No line ends. */
async function redraws(page: Page, clocks: Clocks, from: number, frames: number): Promise<void> {
  for (let frame = from; frame < from + frames; frame += 1) {
    const rows = Array.from({ length: ROWS }, (_, row) => `\x1b[${row + 1};1Hframe ${frame} row ${row} `);
    await page.evaluate((output) => gives(output), rows.join(""));
    await clocks.advance(FRAME);
  }
}

/** What each row says in the frame `frame`. */
const frame = (frame: number) => Array.from({ length: ROWS }, (_, row) => `frame ${frame} row ${row}`);

test("WACC-06: with the mode on the rows on the screen are a list, with it off there is none, and nothing of a program that redraws without end is spoken @all", async ({ page, web, clocks }) => {
  await given(page, web, "\x1b[?1049h\x1b[Hready");
  await shows(page, clocks, "ready");
  await hears(page);
  await field(page).focus();
  await redraws(page, clocks, 1, 60);
  // Off, a screen reader finds the field and nothing more.
  const terminal = page.locator("#terminal");
  const without = ["- main:", '  - textbox "Terminal input"'];
  expect((await terminal.ariaSnapshot()).split("\n")).toEqual(without);

  await toggles(page);
  await expect(field(page)).toBeFocused();
  await expect(items(page)).toHaveText(frame(60));
  expect((await asked(page, "preference_set")).map(({ name, value }) => [name, value])).toEqual([["screen_reader_mode", true]]);
  const rows = frame(60).map((text) => `    - listitem: ${text}`);
  expect((await terminal.ariaSnapshot()).split("\n")).toEqual([...without, '  - list "Rows on the screen":', ...rows]);

  // What was given stands for a second, and then the latest picture is given: a row changes once, however often the program drew it.
  await list(page).evaluate((list) => {
    globalThis.changed = 0;
    new MutationObserver((changes) => {
      changed += changes.length;
    }).observe(list, { subtree: true, childList: true, characterData: true });
  });
  await redraws(page, clocks, 100, PACE / FRAME);
  await clocks.advance(PACE);
  const last = 100 + PACE / FRAME - 1;
  await expect(items(page)).toHaveText(frame(last));
  // Two pictures at most: that at the end of the first second, and the last one.
  expect(await page.evaluate(() => changed)).toBeLessThanOrEqual(2 * ROWS);
  // Nothing grows, and xterm.js has made no region of its own.
  await redraws(page, clocks, 200, 2 * (PACE / FRAME));
  await expect(items(page)).toHaveCount(ROWS);
  await expect(terminal.locator(".xterm").locator("[aria-live], [role=status], [role=alert], [role=log], .live-region, .xterm-accessibility")).toHaveCount(0);

  await toggles(page);
  await expect(list(page)).toHaveCount(0);
  await redraws(page, clocks, 400, 60);
  expect((await terminal.ariaSnapshot()).split("\n")).toEqual(without);
  expect((await page.evaluate(() => spoken)).filter((text) => text.includes("frame"))).toEqual([]);
});

/** What Chromium's own accessibility tree of `page` says with "frame" in it, each with the roles that hold it, but those that are ignored. */
async function exposed(page: Page): Promise<string[]> {
  const session = await page.context().newCDPSession(page);
  const { nodes } = await session.send("Accessibility.getFullAXTree");
  await session.detach();
  const byId = new Map(nodes.map((node) => [node.nodeId, node]));
  const found = nodes.filter(({ ignored, name, value }) => !ignored && `${name?.value} ${value?.value}`.includes("frame"));
  return found.map((node) => {
    const roles: string[] = [];
    for (let at: typeof node | undefined = node; at; at = byId.get(at.parentId ?? "")) {
      if (!at.ignored) {
        roles.push(at.role?.value);
      }
    }
    const top = roles.indexOf("list");
    return top < 0 ? roles.join(" < ") : "in the list";
  });
}

test("WACC-06: Chromium gives a screen reader the session's text in the list alone, and none with the mode off", async ({ page, web, clocks }) => {
  await given(page, web, "\x1b[?1049h");
  await field(page).focus();
  await redraws(page, clocks, 1, 5);
  expect(await exposed(page)).toEqual([]);
  await toggles(page);
  await redraws(page, clocks, 6, 5);
  await clocks.advance(PACE);
  await expect(items(page)).toHaveText(frame(10));
  const found = await exposed(page);
  expect(found.length).toBeGreaterThanOrEqual(ROWS);
  expect(new Set(found)).toEqual(new Set(["in the list"]));
  // A panel hides the rest of the page, and the list with it.
  await page.keyboard.press("Control+p");
  await expect(page.locator("#palette-search")).toBeFocused();
  expect(await exposed(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await toggles(page);
  await redraws(page, clocks, 11, 5);
  expect(await exposed(page)).toEqual([]);
});

test("WACC-06: each row of the list lies over the row that is drawn, follows the user back in the history, and is plain text @all", async ({ page, web, clocks }) => {
  const lines = Array.from({ length: 30 }, (_, at) => `line ${at}`);
  await given(page, web, `${lines.join("\r\n")}\r\n<b>bold</b> &amp;   \x1b[31mred\x1b[0m`);
  await shows(page, clocks, "bold");
  await field(page).focus();
  await toggles(page);
  const last = [...lines.slice(1 - ROWS), "<b>bold</b> &amp;   red"];
  await expect(items(page)).toHaveText(last, { useInnerText: false });
  expect(await said(page)).toEqual(last);
  const apart = () =>
    page.evaluate(() => {
      const [drawn, listed] = ["#terminal .xterm-rows > div", "#reader-rows > li"].map((rows) =>
        [...document.querySelectorAll(rows)].map((row) => row.getBoundingClientRect()),
      );
      const offs = drawn.map(({ top, height }, at) => Math.max(Math.abs(top - listed[at].top), Math.abs(height - listed[at].height)));
      return Math.max(...offs);
    });
  expect(await apart()).toBeLessThan(1);
  await runs(page, "Larger font");
  await clocks.advance(FRAME);
  expect(await apart()).toBeLessThan(1);
  // It takes no press from the session.
  const { x, y } = (await items(page).first().boundingBox()) as { x: number; y: number };
  expect(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.closest("#reader-rows") === null, [x + 5, y + 5])).toBe(true);

  await field(page).focus();
  await page.keyboard.press("Shift+PageUp");
  await clocks.advance(PACE);
  const back = await drawing(clocks, "older rows", async () => {
    const rows = texts(await drawn(page));
    return rows.includes("line 29") ? undefined : rows;
  });
  await clocks.advance(PACE);
  expect(await said(page)).toEqual(back);

  // What stands in the session's place is not its rows.
  await tell(page, [{ type: "selection", session: "1", view: "too_large", control: null, message: "Too large", older_omitted: false }]);
  await expect(list(page)).toHaveCount(0);
});

test("WACC-06: a lost connection leaves the rows to be read, and nothing of them once the page is emptied", async ({ page, web, clocks }) => {
  await given(page, web, "\x1b[?1049h");
  await field(page).focus();
  await redraws(page, clocks, 1, 5);
  await toggles(page);
  await page.evaluate(() => ends(4001));
  await expect(page.locator("#lost")).toBeVisible();
  await expect(items(page)).toHaveText(frame(5));
  await clocks.advance(KEPT);
  await expect(page.locator("#view")).toHaveClass(/(^| )empty( |$)/);
  const text = await documentText(page);
  expect(text.includes("frame")).toBe(false);
  await expect(page.locator("#reader-rows")).toHaveCount(0);
});

const READ = "Select and copy, there, gives the session as text to read.";
const turns = (turn: "on" | "off") => `Toggle screen reader mode, there too, turns ${turn} the list of the rows on the screen.`;

for (const [layout, size] of Object.entries({ wide: { width: 1280, height: 720 }, phone: PHONE })) {
  test(`WACC-06: the session's field says how to read, turn the mode on and leave, by the keys as they are bound: ${layout} @all`, async ({ page, web }) => {
    await resizeWindow(page, size.width, size.height);
    await given(page, web, "ready");
    await expect(field(page)).toHaveAccessibleDescription(`Ctrl+P opens the commands. ${READ} ${turns("on")} Ctrl+5 then Tab leaves the session.`);
    const commands = BINDINGS.commands.map((command) =>
      command.id === "palette" ? { ...command, keys: [{ key: "Ctrl+K", source: "saved", warnings: [] }] } : command,
    );
    await tell(page, [{ ...BINDINGS, prefix: "Ctrl+6", commands }, { ...PREFERENCES, key_mode: "prefixed" }]);
    const now = (turn: "on" | "off") => `Ctrl+6 then Ctrl+K opens the commands. ${READ} ${turns(turn)} Ctrl+6 then Tab leaves the session.`;
    await expect(field(page)).toHaveAccessibleDescription(now("on"));
    // The keys do what it says.
    const opens = async () => {
      await page.keyboard.press("Control+6");
      await page.keyboard.press("Control+k");
      await expect(page.locator("#palette-search")).toBeFocused();
    };
    await field(page).focus();
    await opens();
    await page.locator("#palette-search").fill("Toggle screen reader mode");
    await page.keyboard.press("Enter");
    await expect(field(page)).toBeFocused();
    await expect(list(page)).toHaveCount(1);
    await expect(field(page)).toHaveAccessibleDescription(now("off"));
    await opens();
    await page.locator("#palette-search").fill("Select and copy");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("dialog", { name: "Select and copy" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(field(page)).toBeFocused();
    await page.keyboard.press("Control+6");
    await page.keyboard.press("Tab");
    await expect(page.locator("#terminal textarea")).not.toBeFocused();
  });
}

test("WACC-06: the switch in Settings turns the mode on for real sessions in every web view, and a reload keeps it @all", async ({ page, browser, web, clocks, used }, info) => {
  const program = await shown(page, web, clocks, used);
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await toastGoes(clocks, [page]);
  await settings(page, "This browser");
  const turn = page.getByRole("switch", { name: "Screen reader mode" });
  await expect(turn).not.toBeChecked();
  await turn.click();
  await expect(turn).toBeChecked();
  await page.screenshot({ path: info.outputPath("switch.png") });
  await expect(other.locator("#screen-reader")).toHaveAttribute("aria-checked", "true");
  // It shows no session yet.
  await expect(list(other)).toHaveCount(0);
  await page.keyboard.press("Escape");

  const listed = (view: Page, text: string) =>
    drawing(clocks, `the list to have ${text}`, async () => ((await said(view)).includes(text) ? true : undefined));
  await program.writes("\x1b[2J\x1b[Hfirst\r\nsecond");
  await listed(page, "second");
  const rows = texts(await drawn(page)).map((text) => text || BLANK);
  expect(await said(page)).toEqual(rows);
  await page.reload();
  await signedIn(page);
  await choose(page, "Fixture");
  await listed(page, "second");
  await toggles(page);
  await expect(list(page)).toHaveCount(0);
  await expect(other.locator("#screen-reader")).toHaveAttribute("aria-checked", "false");
  await other.context().close();
});
