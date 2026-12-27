// WTERM-09 at the Page layer (#1379): a page with less room for its session
// than five columns or three rows, for a small window, for a drawer and for
// an on-screen keyboard. Every expectation is written from that row, from
// user story 80 of spec #1300 and from the terminal monitor's words. The web
// monitor and its session are real, and the program of the session says what
// reached it.
import type { Page } from "@playwright/test";
import { composes, field, press } from "../composing";
import { letter, shows } from "../drawn";
import { PREFERENCES, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { pastes } from "../input-method";
import { PHONE, onScreenKeyboard } from "../phone";
import type { Program } from "../program";
import { inFrame, resizeWindow, settles } from "../room";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

const WORDS = "Terminal too small";
/** What xterm.js keeps free for its scroll bar, in CSS pixels. */
const SCROLL_BAR = 14;
const WIDE = { width: 1280, height: 720 };

const says = (page: Page) => page.locator("#vacant-says");

/** The height of a row of the session, and of the room that the page has for it inside its frame, in CSS pixels. */
async function heights(page: Page): Promise<{ row: number; room: number }> {
  const row = await page.locator("#terminal .xterm-rows > div").first().evaluate((one) => one.getBoundingClientRect().height);
  return { row, room: (await inFrame(page)).height };
}

/** What of `page` is at the middle of its room for the session, by its ID: what the user sees and presses there. */
function onTop(page: Page): Promise<string | undefined> {
  return page.evaluate(() => {
    const { left, top, width, height } = (document.getElementById("terminal") as HTMLElement).getBoundingClientRect();
    return document.elementFromPoint(left + width / 2, top + height / 2)?.closest("[id]")?.id;
  });
}

/** The session that a page has no room for, or has room for again. */
class Small {
  /** All that its program was sent. */
  private got = "";

  constructor(
    private readonly page: Page,
    private readonly web: WebMonitor,
    private readonly clocks: Clocks,
    private readonly program: Program,
    private readonly frames: Frames,
  ) {}

  /** `text` is typed, and reaches the program after all that did before, and nothing else does. */
  async types(text: string): Promise<void> {
    await this.page.keyboard.type(text);
    this.got += text;
    await this.program.gets(this.got);
  }

  /** The room settled with too little of it: the page says so, and keeps the session, of which nothing is viewed. */
  async begins(): Promise<void> {
    const { page, web, clocks, program, frames } = this;
    await settles(page, clocks);
    await expect(says(page)).toBeVisible();
    await expect(says(page)).toHaveText(WORDS);
    expect(await onTop(page)).toMatch(/^vacant/);
    await expect.poll(() => frames.room).toBeNull();
    expect(frames.presence).toBe("covered");
    expect(await web.controlled(program.session)).toBe(true);
    // Typed and pasted there, it goes nowhere: `types` finds that later.
    const { length } = frames.typed;
    await page.keyboard.type("lost");
    await pastes(page, "LOST");
    await clocks.advance(20);
    expect(frames.typed.length).toBe(length);
  }

  /** There is room again: the session is shown at a size that it can have, and takes input. */
  async ends(): Promise<void> {
    const { page, web, clocks, program, frames } = this;
    await settles(page, clocks);
    await expect(says(page)).toBeHidden();
    await expect.poll(() => frames.room).not.toBeNull();
    await program.writes("\x1b[2J\x1b[HBACK");
    await shows(page, clocks, "BACK");
    expect(await web.controlled(program.session)).toBe(true);
    for (const { columns, rows } of frames.sizes) {
      expect(columns).toBeGreaterThanOrEqual(5);
      expect(rows).toBeGreaterThanOrEqual(3);
    }
    await this.types("b");
  }
}

test("WTERM-09: a small window says that the terminal is too small, and keeps the session and the commands @all", async ({ page, web, clocks, used }, info) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const small = new Small(page, web, clocks, program, frames);
  await small.types("a");
  const { row, room } = await heights(page);

  // Two and a half rows.
  await resizeWindow(page, WIDE.width, Math.floor(WIDE.height - room + 2.5 * row));
  await small.begins();
  await page.screenshot({ path: info.outputPath("wide.png") });
  // The commands go on: the sessions list opens by its key, and the composer by its button. That inserts nothing now, and keeps the text.
  await page.keyboard.press("Control+g");
  await expect(page.locator("#list")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  await composes(page);
  await field(page).fill("kept");
  await expect(press(page, "Insert")).toBeDisabled();
  await page.keyboard.press("Escape");
  await resizeWindow(page, WIDE.width, WIDE.height);
  await small.ends();
  expect(frames.sizes[frames.sizes.length - 1]).toEqual(frames.sizes[0]);

  // Less than five columns, on a phone.
  await resizeWindow(page, PHONE.width, PHONE.height);
  await small.ends();
  await resizeWindow(page, Math.floor(SCROLL_BAR + 4.5 * (await letter(page))), PHONE.height);
  await small.begins();
  await page.screenshot({ path: info.outputPath("narrow.png") });
  await resizeWindow(page, PHONE.width, PHONE.height);
  await small.ends();
});

test("WTERM-09: drawers that leave too little room say so, and the command that hides them brings the session back @all", async ({ page, web, clocks, used }, info) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const small = new Small(page, web, clocks, program, frames);
  await page.keyboard.press("Control+o");
  await expect(page.locator("#header")).toBeHidden();
  const { row, room } = await heights(page);
  await resizeWindow(page, WIDE.width, Math.floor(WIDE.height - room + 4.5 * row));
  await small.ends();
  await page.keyboard.press("Control+o");
  await expect(page.locator("#header")).toBeVisible();
  await small.begins();
  await page.screenshot({ path: info.outputPath("drawers.png") });
  await page.keyboard.press("Control+o");
  await small.ends();
});

test("WTERM-09: an on-screen keyboard that leaves too little room says so until it is gone @all", async ({ page, web, clocks, used }, info) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const small = new Small(page, web, clocks, program, frames);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await small.ends();
  const { row, room } = await heights(page);
  await onScreenKeyboard(page, Math.ceil(room - 2.5 * row));
  await small.begins();
  await expect(page.locator("#strip")).toBeVisible();
  await page.screenshot({ path: info.outputPath("phone.png") });
  await onScreenKeyboard(page, 0);
  await small.ends();
});

test("WTERM-09: it is said over whatever stands in the session's place, and not before the room has settled", async ({ page, web, clocks }) => {
  const selection = (view: string, control: string | null, message: string | null) => ({
    type: "selection",
    session: "1",
    view,
    control,
    message,
    older_omitted: false,
  });
  const HERE = "This session is not controlled here.";
  // The page had the session, and another took it: it does not take it back by itself (WSEL-03).
  const told = [selection("live", "controlling", null), selection("placeholder", "not_controlling", HERE)];
  await fed(page, web, [PREFERENCES, sessions([row("1", { title: "vim" })]), ...told]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await expect(says(page)).toBeHidden();
  const take = page.getByRole("button", { name: "Take control" });
  await take.focus();
  await resizeWindow(page, WIDE.width, 90);
  await page.clock.runFor(149);
  await expect(says(page)).toBeHidden();
  await page.clock.runFor(1);
  await expect(says(page)).toHaveText(WORDS);
  expect(await onTop(page)).toMatch(/^vacant/);
  // The button keeps the keyboard, by which it still works.
  await expect(take).toBeFocused();
  for (const [view, message] of [["history", null], ["empty", "Starting"], ["too_large", "This session's screen is too large to show here"]] as const) {
    await tell(page, [selection(view, null, message)]);
    await expect(says(page)).toHaveText(WORDS);
    expect(await onTop(page)).toMatch(/^vacant/);
  }
  await resizeWindow(page, WIDE.width, WIDE.height);
  await settles(page, clocks);
  await expect(page.locator("#too-large")).toBeVisible();
  await expect(says(page)).toBeHidden();
});
