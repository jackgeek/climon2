// The key row and the status strip while an on-screen keyboard leaves less
// than the two need, as Safari's does on an iPhone on its side (#2559, a part
// of WUI-04), and that of an iPhone that was turned (#2545). The rooms are
// those that the iOS Simulator reported. The browsers are told by a stand-in
// that their device is a touch device, and the test has the visual viewport
// say what the keyboard leaves (`phone.ts`).
import { type Page, expect } from "@playwright/test";
import { drawing } from "../drawn";
import { PREFERENCES, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { type Clocks, test } from "../harness";
import { Touch, device, inRow, middle, onScreenKeyboard, takesText } from "../phone";
import { REST, noticed, resizeWindow } from "../room";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

/** The page of a phone on its side in Safari. It is narrower here, for the phone layout of a browser whose screen is large. */
const SIDE = { width: 690, height: 338 };
/** What the key row and the strip are high, in CSS pixels. */
const ROW = 52;
const STRIP = 55;
/** The rooms that iOS 27 left above its keyboard: Safari's after it came up, and its first ones after a turn. */
const SAFARI = [94, 78];
const TURNED = [58, 46];
/** The room in the web app of the Home Screen. */
const HOME_SCREEN = 154;

const live = { view: "live", control: "controlling", message: null, older_omitted: false };
const SELECTION = { type: "selection", session: "alpha", ...live };
const ROWS = ["alpha", "beta", "gamma"].map((title, order) => row(title, { title, order }));

/** The browser says that the keyboard leaves `room` of the page, or that there is none. */
const leaves = (page: Page, room = SIDE.height) => onScreenKeyboard(page, SIDE.height - room);

/** The part `id` of the page: where it is from the top and how high, or nothing where it is not to be seen. */
async function place(page: Page, id: string): Promise<{ top: number; height: number } | null> {
  const box = await page.locator(id).boundingBox();
  return box && { top: box.y, height: box.height };
}

/** Finds the key row whole and alone in `room`, directly above the keyboard, or all of `room` if that is less. */
async function alone(page: Page, room: number): Promise<void> {
  const height = Math.min(ROW, room);
  expect(await place(page, "#strip"), `${room}`).toBeNull();
  expect(await place(page, "#key-row"), `${room}`).toEqual({ top: room - height, height });
}

/** Finds the row and the strip whole, one above the other at the bottom of `room`. */
async function both(page: Page, room = SIDE.height): Promise<void> {
  expect(await place(page, "#key-row"), `${room}`).toEqual({ top: room - STRIP - ROW, height: ROW });
  expect(await place(page, "#strip"), `${room}`).toEqual({ top: room - STRIP, height: STRIP });
}

/** Opens a page of a touch device on its side that is told of three sessions, with the keyboard in a field of the page. */
async function opened(page: Page, web: WebMonitor): Promise<void> {
  await device(page);
  await fed(page, web, [PREFERENCES, sessions(ROWS), SELECTION]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, SIDE.width, SIDE.height);
  await expect(page.locator("#strip-label")).toHaveText("alpha");
}

test("WUI-04: while the on-screen keyboard leaves too little for both, the strip gives way to the key row @all", async ({ page, web }, info) => {
  await opened(page, web);
  await both(page);
  for (const room of [...SAFARI, ...TURNED, ROW + STRIP - 1]) {
    await leaves(page, room);
    await alone(page, room);
    // It stays so when the browser says the same again.
    await leaves(page, room);
    await alone(page, room);
    await page.screenshot({ path: info.outputPath(`${room}.png`) });
    // Every key can be pressed, and there is nothing of the page over it.
    const settings = page.locator("#key-settings");
    await settings.click({ trial: true });
    await leaves(page);
    await both(page);
  }
  // There is room for both: neither gives way.
  for (const room of [ROW + STRIP, HOME_SCREEN]) {
    await leaves(page, room);
    await both(page, room);
  }
  // From too little straight to enough.
  await leaves(page, SAFARI[0]);
  await leaves(page, HOME_SCREEN);
  await both(page, HOME_SCREEN);
});

test("WUI-04: the strip that comes back says what the session says by then @all", async ({ page, web }) => {
  await opened(page, web);
  await leaves(page, SAFARI[0]);
  const changed = row("alpha", { title: "renamed", order: 0, colour: "red" });
  await tell(page, [sessions([changed, ...ROWS.slice(1)])]);
  await alone(page, SAFARI[0]);
  await leaves(page);
  await expect(page.locator("#strip-label")).toHaveText("renamed");
  await expect(page.locator("#strip-label")).toBeVisible();
  // It is as wide as its text, and has its colour in the band.
  const { cut, band } = await page.evaluate(() => {
    const label = document.querySelector("#strip-label") as HTMLElement;
    const text = document.querySelector("#strip-label .label") as HTMLElement;
    return {
      cut: text.scrollWidth > label.clientWidth || label.clientWidth === 0,
      band: (document.getElementById("strip") as HTMLElement).style.getPropertyValue("--edge"),
    };
  });
  expect(cut).toBe(false);
  expect(band).not.toBe("");
});

test("WUI-04: a low window without a keyboard and a page that is zoomed in keep the strip @all", async ({ page, web }) => {
  await opened(page, web);
  // A page of which a part is seen, because it is zoomed in, is not covered.
  await page.evaluate(() => {
    const seen = window.visualViewport as VisualViewport;
    for (const [name, value] of [["height", innerHeight / 4], ["scale", 4]] as const) {
      Object.defineProperty(seen, name, { configurable: true, get: () => value });
    }
    seen.dispatchEvent(new Event("resize"));
  });
  await noticed(page);
  await both(page);
  await page.evaluate(() => {
    const seen = window.visualViewport as VisualViewport;
    Object.defineProperty(seen, "scale", { configurable: true, get: () => 1 });
    Object.defineProperty(seen, "height", { configurable: true, get: () => innerHeight });
    seen.dispatchEvent(new Event("resize"));
  });
  await resizeWindow(page, SIDE.width, SAFARI[0]);
  expect(await place(page, "#strip")).toEqual({ top: SAFARI[0] - STRIP, height: STRIP });
});

test("WUI-04: the strip does not give way while it has the keyboard focus, and does once that leaves @all", async ({ page, web }) => {
  await opened(page, web);
  const button = page.locator("#strip-sessions");
  await button.focus();
  await leaves(page, SAFARI[0]);
  await expect(button).toBeFocused();
  expect(await place(page, "#strip")).toEqual({ top: SAFARI[0] - STRIP, height: STRIP });
  await page.locator("#key-row").focus();
  await alone(page, SAFARI[0]);
  await expect(page.locator("#key-row")).toBeFocused();
  // What had the focus keeps it as the strip goes and comes.
  await leaves(page);
  await both(page);
  await leaves(page, SAFARI[1]);
  await alone(page, SAFARI[1]);
  await expect(page.locator("#key-row")).toBeFocused();
});

/** An iPhone 17 as a web app of the Home Screen has it in the iOS 27.3 Simulator, and what is covered of its page: by the keyboard with its bar, and by the bar alone. */
const APP = { width: 402, height: 812 };
const KEYBOARD = 369;
const BAR = 68;

/** The phone is turned, whose page has then this size: iOS says so once it is laid out. */
async function turns(page: Page, width: number, height: number): Promise<void> {
  await resizeWindow(page, width, height);
  await onScreenKeyboard(page, 0);
  await page.evaluate(() => dispatchEvent(new Event("orientationchange")));
  await noticed(page);
}

for (const standalone of [true, false]) {
  const what = standalone ? "the bars of a web app stay above the keyboard of an iPhone that was turned" : "in Safari the bars go where it says that the keyboard is, turned or not";
  test(`WUI-04: ${what} @all`, async ({ page, web }) => {
    await page.addInitScript((standalone) => {
      Object.defineProperty(navigator, "standalone", { get: () => standalone });
      Object.defineProperties(screen, { width: { get: () => 402 }, height: { get: () => 874 } });
    }, standalone);
    await opened(page, web);
    await tell(page, [{ ...PREFERENCES, key_row: ["Esc", "Up", "web.settings"] }]);
    await resizeWindow(page, APP.width, APP.height);
    const field = page.locator("#terminal textarea");
    const covers = async (taken: number) => {
      await field.focus();
      await onScreenKeyboard(page, taken);
    };
    const goes = async () => {
      await field.blur();
      await onScreenKeyboard(page, 0);
      await both(page, APP.height);
    };
    // A page that was loaded after a turn is told of the bar alone from the start.
    await covers(BAR);
    await both(page, APP.height - (standalone ? 385 : BAR));
    await goes();
    await covers(KEYBOARD);
    await both(page, APP.height - KEYBOARD);
    await goes();
    // On its side, where the keyboard was never counted.
    await turns(page, APP.height, APP.width);
    await covers(BAR);
    await both(page, APP.width - (standalone ? 255 : BAR));
    await field.blur();
    await turns(page, APP.width, APP.height);
    for (const _ of [1, 2]) {
      await covers(BAR);
      await both(page, APP.height - (standalone ? KEYBOARD : BAR));
      await goes();
    }
    // The key row has keys that no on-screen keyboard has. They say nothing of the keyboard.
    await covers(BAR);
    for (const name of ["Esc", "Up"]) {
      await page.locator("#key-row").getByRole("button", { name, exact: true }).click();
    }
    await expect(field).toBeFocused();
    await onScreenKeyboard(page, BAR);
    await both(page, APP.height - (standalone ? KEYBOARD : BAR));
    // Such a key of a keyboard: this one is attached, and has the bar alone.
    await page.keyboard.press("ArrowUp");
    await both(page, APP.height - BAR);
    await goes();
    // Once iOS counts the keyboard again, the page goes by that.
    await covers(KEYBOARD - 20);
    await both(page, APP.height - KEYBOARD + 20);
  });
}

/** Lets the room of the session settle, and returns how many sizes the page reported by then. */
async function sizes(page: Page, clocks: Clocks, frames: Frames): Promise<number> {
  await noticed(page);
  await clocks.advance(10 * REST);
  return frames.sizes.length;
}

test("WUI-04: the strip that gives way costs the session no size, and the sheets and the swipe go on", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, SIDE.width, SIDE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  const count = await sizes(page, clocks, frames);
  const whole = frames.sizes[count - 1];
  await drawing(clocks, "the session at the page's size", async () => (frames.latest.rows === whole.rows ? true : undefined));
  await touch.taps(await middle(page, "#terminal"));
  expect(await takesText(page)).toBe(true);
  // With one pixel less than both need, the room of the strip is enough for a few rows of the session.
  for (const room of [ROW + STRIP - 1, ...SAFARI, ...TURNED]) {
    await leaves(page, room);
    await alone(page, room);
    expect(await sizes(page, clocks, frames), `${room}`).toBe(count);
    expect(frames.room).toBeNull();
    expect(await takesText(page)).toBe(true);
    await leaves(page);
    expect(await sizes(page, clocks, frames), `${room}, and back`).toBe(count);
    expect(frames.room).toEqual(whole);
  }
  // The composer and the commands open from the row, take text, and close.
  await leaves(page, SAFARI[0]);
  await touch.taps(await inRow(page.locator("#key-compose")));
  await expect(page.locator("#compose-panel")).toBeVisible();
  await leaves(page, SAFARI[0]);
  await page.locator("#compose-text").fill("kept");
  await expect(page.locator("#compose-text")).toBeFocused();
  await page.locator("#compose-cancel").evaluate((one: HTMLElement) => one.click());
  await expect(page.locator("#compose-panel")).toBeHidden();
  await leaves(page);
  await both(page);
  await touch.taps(await middle(page, "#strip-sessions"));
  await expect(page.locator("#list")).toBeVisible();
  await page.getByRole("tab", { name: "Commands" }).click();
  await leaves(page, SAFARI[0]);
  await page.locator("#palette-search").fill("set");
  await expect(page.locator("#palette-search")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  await leaves(page);
  await both(page);
  // The session took no size of all that, and has the keyboard again when it is asked for.
  expect(await sizes(page, clocks, frames)).toBe(count);
  await touch.taps(await middle(page, "#strip-keyboard"));
  await page.keyboard.type("typed");
  await program.gets("typed");
});

test("WUI-04: what the page says is above the key row while the keyboard leaves no room for the session @all", async ({ page, web }) => {
  await opened(page, web);
  await tell(page, [{ type: "notice", text: "A notice" }]);
  await leaves(page, SAFARI[0]);
  const said = (await place(page, "#said")) as { top: number; height: number };
  expect(said.top).toBeGreaterThanOrEqual(0);
  expect(said.top + said.height).toBeLessThanOrEqual(SAFARI[0] - ROW);
});
