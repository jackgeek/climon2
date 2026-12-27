// The phone layout (#1343): the threshold between the layouts, the status
// strip and the swipe along it, and the sheet whose tabs are Sessions,
// Commands and Keys. The programs, their sessions and the web monitor are
// real where a session is resized or typed into. The test feeds the page
// where it must hold rows that it chooses.
import type { Page } from "@playwright/test";
import { choose, drawing, shows } from "../drawn";
import { PREFERENCES, SETUP, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { PANELS } from "../panels";
import { KEYBOARD, PHONE, Touch, device, inRow, middle, onScreenKeyboard, takesText } from "../phone";
import { Program } from "../program";
import { REST, noticed, resizeWindow } from "../room";
import { shown } from "../shown";

declare global {
  /** What got the keyboard focus, in order, from when the test began to look. */
  var went: string[];
}

/** `web.wide_from_px` where nobody set it. */
const WIDE_FROM = 700;
/** The shorter side of the smallest screen that is a tablet's. */
const TABLET = 600;

const SHEET = "#list";
const HIGHLIGHTED = '#list-rows [aria-selected="true"]';

/** A web view that shows the session `session`. */
function selection(session: string | null): object {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  return { type: "selection", session, ...live };
}

/** The rows of sessions that are titled `names`, in that order. */
function titled(...names: string[]): object[] {
  return names.map((title, order) => row(title, { title, order }));
}

/** The parts of the page that are to be seen, of those around the session. */
function parts(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    ["sidebar", "header", "show-drawers", "strip", "key-row", "list", "tabs"].filter(
      (part) => (document.getElementById(part) as HTMLElement).getClientRects().length > 0,
    ),
  );
}

/** The sessions that the page asked the web monitor to select, in order. */
async function selected(page: Page): Promise<unknown[]> {
  return (await asked(page, "session_select")).map(({ session }) => session);
}

/** The keyboard focus of `page`, as the ID of what has it or of the nearest part with one. */
function focus(page: Page): Promise<string | undefined> {
  return page.evaluate(() => document.activeElement?.closest("[id]")?.id);
}

/** The user taps the session, which has the keyboard focus then. */
async function tapsSession(page: Page, touch: Touch): Promise<void> {
  await touch.taps(await middle(page, "#terminal"));
  await expect(page.getByRole("textbox", { name: "Terminal input" })).toBeFocused();
}

/** A point of `page` above the open sheet. */
const OUTSIDE = { x: 100, y: 30 };

test("WUI-01: width chooses the layout of a device with a mouse, a pixel at a time, and nothing the user was at is lost @all", async ({ page, web }) => {
  await fed(page, web, [
    { ...PREFERENCES, sidebar: "collapsed" },
    sessions(titled("alpha", "beta", "gamma", "delta")),
    selection("beta"),
  ]);
  await resizeWindow(page, WIDE_FROM + 3, 600);
  expect(await parts(page)).toEqual(["sidebar", "header"]);
  await page.keyboard.press("Control+g");
  await page.keyboard.type("a");
  await page.keyboard.press("ArrowDown");
  const kept = async (width: number) => {
    await expect(page.locator("#search"), `${width}`).toHaveValue("a");
    await expect(page.locator("#search"), `${width}`).toBeFocused();
    await expect(page.locator(HIGHLIGHTED), `${width}`).toHaveAttribute("title", /^gamma\n/);
    await expect(page.locator('#list-rows [aria-current="true"]')).toHaveAttribute("title", /^beta\n/);
  };
  const widths = [702, 701, 700, 699, 698, 697, 698, 699, 700, 701];
  for (const width of widths) {
    await resizeWindow(page, width, 600);
    const around = width >= WIDE_FROM ? ["sidebar", "header", "list"] : ["strip", "list", "tabs"];
    expect(await parts(page), `${width}`).toEqual(around);
    await kept(width);
  }
  // Wide, narrow and wide again without a panel.
  await page.keyboard.press("Escape");
  await resizeWindow(page, WIDE_FROM - 1, 600);
  expect(await parts(page)).toEqual(["strip"]);
  await expect(page.locator("#strip-label")).toHaveText("beta");
  // The command that hides the drawers has none to hide, and the browser does not get its key.
  await page.keyboard.press("Control+o");
  expect(await parts(page)).toEqual(["strip"]);
  await resizeWindow(page, WIDE_FROM, 600);
  expect(await parts(page)).toEqual(["sidebar", "header"]);
  await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
  // No choice of the wide layout was changed, and no session was chosen.
  expect(await asked(page, "preference_set")).toEqual([]);
  expect(await selected(page)).toEqual([]);
});

test("WUI-01: the other tabs stay open across the threshold too, and the sessions keep their search", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("alpha", "beta")), selection("beta")]);
  await resizeWindow(page, WIDE_FROM - 1, 600);
  await page.keyboard.press("Control+s");
  await page.keyboard.type("al");
  // The tab that had the keyboard is gone in the wide layout. The panel's search has it then, and keeps it.
  for (const [{ name, shows }, focused] of [
    [PANELS[1], "#palette-search"],
    [PANELS[2], "#keys-search"],
  ] as const) {
    await page.getByRole("tab", { name }).click();
    await resizeWindow(page, WIDE_FROM, 600);
    const panel = page.getByRole("dialog", { name });
    await expect(panel.locator(shows)).toBeVisible();
    await expect(page.locator("#annotations")).toBeHidden();
    await expect(page.locator(focused)).toBeFocused();
    await resizeWindow(page, WIDE_FROM - 1, 600);
    await expect(panel.locator(shows)).toBeVisible();
    await expect(page.locator(focused)).toBeFocused();
  }
  await page.getByRole("tab", { name: "Sessions" }).click();
  await expect(page.locator("#search")).toHaveValue("al");
  await expect(page.locator(HIGHLIGHTED)).toHaveAttribute("title", /^alpha\n/);
  await page.keyboard.press("Escape");
  await expect(page.locator(SHEET)).toBeHidden();
});

test("WUI-01: a finger as the first pointer adds the key row, whatever the width", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("alpha", "beta")), selection("beta")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  const touch = await Touch.on(page);
  expect(await parts(page)).toEqual(["sidebar", "header"]);
  await touch.primary(true);
  expect(await parts(page)).toEqual(["sidebar", "header", "key-row"]);
  // It is under the session, beside the sidebar, and stays when the drawers go.
  const [row, terminal] = [await page.locator("#key-row").boundingBox(), await page.locator("#terminal").boundingBox()];
  expect(row).toMatchObject({ x: 250, width: 1280 - 250 });
  expect(row?.y).toBe((terminal?.y ?? 0) + (terminal?.height ?? 0));
  expect((row?.y ?? 0) + (row?.height ?? 0)).toBe(720);
  await page.keyboard.press("Control+o");
  expect(await parts(page)).toEqual(["show-drawers", "key-row"]);
  await page.keyboard.press("Control+o");
  // The button at the left of the header opens the sessions list, and no on-screen keyboard.
  await touch.taps(await middle(page, "#header-sessions"));
  await expect(page.locator(SHEET)).toBeVisible();
  expect(await takesText(page)).toBe(false);
  await page.locator("#close-list").click();
  expect(await takesText(page)).toBe(false);
  await touch.primary(false);
  expect(await parts(page)).toEqual(["sidebar", "header"]);
});

test("#2211: on a touch device in the wide layout a session is chosen with the on-screen keyboard down, until the user asks for it", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("alpha", "beta")), selection("beta")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  const touch = await Touch.on(page);
  await touch.primary(true);
  expect(await parts(page)).toEqual(["sidebar", "header", "key-row"]);
  // The page began with a mouse, whose session has the keyboard at once.
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await touch.taps(await middle(page, '#sessions [data-session="alpha"]'));
  await expect.poll(() => selected(page)).toEqual(["alpha"]);
  expect(await takesText(page)).toBe(false);
  await tell(page, [selection("alpha")]);
  await expect(page.locator("#label .label")).toHaveText("alpha");
  expect(await takesText(page)).toBe(false);
  // From a row that has the keyboard, as with keys of the device's own.
  await page.locator('#sessions [data-session="beta"]').focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => selected(page)).toEqual(["alpha", "beta"]);
  expect(await focus(page)).toBe("key-row");
  // The owner wants no frame around it: it is no control, and Tab goes on to its first key.
  await expect(page.locator("#key-row")).toHaveCSS("outline-style", "none");
  await tell(page, [selection("beta")]);
  // The user asks for it, and it goes with the next choice.
  await tapsSession(page, touch);
  await expect(page.getByRole("textbox", { name: "Terminal input" })).toBeFocused();
  await touch.taps(await middle(page, '#sessions [data-session="alpha"]'));
  await expect.poll(() => selected(page)).toEqual(["alpha", "beta", "alpha"]);
  expect(await takesText(page)).toBe(false);
});

test.describe("with web.wide_from_px set", () => {
  test.use({ settings: ["web.wide_from_px = 901"] });

  test("WUI-01: the setting moves the threshold, and the session is resized once for each layout", async ({ page, web, clocks, used }) => {
    const frames = new Frames(page);
    const program = await shown(page, web, clocks, used);
    const once = async (width: number, layout: string[]) => {
      const [sizes, pictures] = [frames.sizes.length, frames.shows.length];
      await resizeWindow(page, width, 600);
      expect(await parts(page)).toEqual(layout);
      await clocks.advance(REST - 1);
      expect(frames.sizes.length).toBe(sizes);
      await clocks.advance(1);
      await drawing(clocks, "the new size", async () => (frames.shows.length > pictures ? true : undefined));
      await clocks.advance(10 * REST);
      expect(frames.sizes.length).toBe(sizes + 1);
      expect(frames.latest).toMatchObject(frames.sizes[sizes]);
    };
    await once(901, ["sidebar", "header"]);
    const wide = frames.latest;
    await once(900, ["strip"]);
    expect(frames.latest.columns).toBeGreaterThan(wide.columns);
    expect(frames.presence).toBe("viewed");
    // The session still has the keyboard, and typing goes straight to it.
    await page.keyboard.type("typed");
    await program.gets("typed");
    await page.screenshot({ path: test.info().outputPath("below.png") });
    await once(901, ["sidebar", "header"]);
    expect(frames.latest).toMatchObject({ columns: wide.columns, rows: wide.rows });
    await page.screenshot({ path: test.info().outputPath("at.png") });
  });
});

/** Waits until the session has come at the size that the page has room for, and returns what the page sent and got by then. */
async function rested(page: Page, clocks: Clocks, frames: Frames) {
  await noticed(page);
  await clocks.advance(10 * REST);
  await drawing(clocks, "the session at the page's size", async () => {
    const { columns, rows } = frames.sizes[frames.sizes.length - 1];
    return frames.latest.columns === columns && frames.latest.rows === rows ? true : undefined;
  });
  return { sizes: frames.sizes.length, typed: frames.typed.length, shows: frames.shows.length };
}

for (const up of [false, true]) {
  test(`WUI-04: each panel is a sheet that a tap outside closes and does nothing else, with the on-screen keyboard ${up ? "up" : "down"}`, async ({ page, web, clocks, used }) => {
    const frames = new Frames(page);
    const program = await shown(page, web, clocks, used);
    await resizeWindow(page, PHONE.width, PHONE.height);
    const touch = await Touch.on(page);
    await touch.primary(true);
    expect(await parts(page)).toEqual(["strip", "key-row"]);
    const height = up ? PHONE.height - KEYBOARD : PHONE.height;
    /** The user taps the session, and the browser brings the keyboard up, or not. */
    const begins = async () => {
      await tapsSession(page, touch);
      await onScreenKeyboard(page, up ? KEYBOARD : 0);
    };
    for (const { name: tab, title, dialog, tab: id, shows: content } of PANELS) {
      await begins();
      const before = await rested(page, clocks, frames);
      await touch.taps(await inRow(page.locator(title ? "#key-settings" : "#strip-sessions")));
      const sheet = page.locator(dialog);
      await expect(sheet).toBeVisible();
      // What had the keyboard focus takes no text, so the browser puts the keyboard away.
      expect(await takesText(page)).toBe(false);
      // The tabs of Settings go sideways where they do not all fit.
      await page.locator(`#${id}`).evaluate((one) => one.scrollIntoView({ inline: "nearest" }));
      await touch.taps(await middle(page, `#${id}`));
      await expect(page.getByRole("dialog", { name: title ?? tab }).locator(content)).toBeVisible();
      await expect(page.getByRole("tab", { selected: true })).toHaveText(tab);
      expect(await takesText(page)).toBe(false);
      expect(frames.presence).toBe("covered");
      // It is at the bottom of what is seen, and what is used is in its lower part.
      const box = await sheet.boundingBox();
      expect(box).toMatchObject({ x: 0, width: PHONE.width });
      expect(Math.round((box?.y ?? 0) + (box?.height ?? 0))).toBe(height);
      expect(box?.y).toBeGreaterThan(OUTSIDE.y + 20);
      await page.screenshot({ path: test.info().outputPath(`${tab}.png`) });

      await touch.taps(OUTSIDE);
      await expect(sheet).toBeHidden();
      expect(await takesText(page)).toBe(false);
      expect(frames.presence).toBe("viewed");
      // Nothing reached the session, no text is selected, and it kept its size.
      const after = await rested(page, clocks, frames);
      expect(after).toEqual(before);
      expect(await page.evaluate(() => String(getSelection()))).toBe("");
      expect(await parts(page)).toEqual(["strip", "key-row"]);
    }
    await begins();
    await page.keyboard.type("typed");
    await program.gets("typed");
    // The button on the strip brings the keyboard back too.
    await touch.taps(await middle(page, "#strip-sessions"));
    await touch.taps(OUTSIDE);
    await expect(page.locator(SHEET)).toBeHidden();
    await touch.taps(await middle(page, "#strip-keyboard"));
    await expect(page.getByRole("textbox", { name: "Terminal input" })).toBeFocused();
    await page.keyboard.type("again");
    await program.gets("typedagain");
    // It does while the session has the keyboard focus and the keyboard was
    // put away: an iPhone brings it up only for a field that comes from
    // another one (#2582).
    await page.evaluate(() => {
      globalThis.went = [];
      document.addEventListener("focusin", ({ target }) => went.push((target as Element).className));
    });
    await touch.taps(await middle(page, "#strip-keyboard"));
    expect(await page.evaluate(() => went)).toEqual(["between", "xterm-helper-textarea"]);
    await expect(page.locator(".between")).toHaveCount(0);
    await page.keyboard.type("!");
    await program.gets("typedagain!");
  });
}

test("WUI-04: the session has the room that the on-screen keyboard leaves, and one new size for each", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await rested(page, clocks, frames);
  const down = frames.latest.rows;
  const count = frames.sizes.length;
  // It comes up in steps, and the page may be moved with it.
  for (const taken of [60, 170, 290, KEYBOARD]) {
    await onScreenKeyboard(page, taken, taken / 4);
    await clocks.advance(REST - 1);
  }
  expect(frames.sizes.length).toBe(count);
  const strip = await page.locator("#strip").boundingBox();
  // The strip is just above the keyboard, where the page was moved to.
  expect((strip?.y ?? 0) + (strip?.height ?? 0)).toBe(PHONE.height - KEYBOARD + KEYBOARD / 4);
  await clocks.advance(1);
  await drawing(clocks, "the smaller size", async () => (frames.latest.rows < down ? true : undefined));
  expect((await rested(page, clocks, frames)).sizes).toBe(count + 1);
  await onScreenKeyboard(page, 0);
  await clocks.advance(REST);
  await drawing(clocks, "the size of before", async () => (frames.latest.rows === down ? true : undefined));
  expect((await rested(page, clocks, frames)).sizes).toBe(count + 2);
});

test("WUI-04: a swipe along the strip goes to the next or the previous session", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("alpha", "beta", "gamma")), selection("beta")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  const { x, y } = await middle(page, "#strip");
  const swipes = (across: number, down = 0) =>
    touch.draws({ x: x - across / 2, y }, { x: x + across / 2, y: y + down });

  // A tap, a short slip and a finger that goes up are none.
  await touch.taps({ x: x - 100, y });
  await swipes(-30);
  await swipes(60, -200);
  expect(await selected(page)).toEqual([]);
  await swipes(-150);
  await expect.poll(() => selected(page)).toEqual(["gamma"]);
  await tell(page, [selection("gamma")]);
  await expect(page.locator("#strip-label")).toHaveText("gamma");
  await swipes(150);
  await expect.poll(() => selected(page)).toEqual(["gamma", "beta"]);
  // From the last it goes round to the first.
  await swipes(-150);
  await expect.poll(() => selected(page)).toEqual(["gamma", "beta", "alpha"]);
  // One that begins on a button swipes, and does not press it.
  await tell(page, [selection("alpha")]);
  const button = await middle(page, "#strip-keyboard");
  await touch.draws(button, { x: button.x - 200, y: button.y });
  await expect.poll(() => selected(page)).toEqual(["gamma", "beta", "alpha", "beta"]);
  expect(await takesText(page)).toBe(false);
  await expect(page.locator(SHEET)).toBeHidden();
});

// An iPhone clicks nothing once the page took any of the finger's way, and
// Playwright's WebKit has no such rule. So this asks what the page takes.
test("#2582: a finger that slips on a button of the strip stays the browser's to tap with, and one that goes on is the page's @all", async ({ page, web }) => {
  await fed(page, web, [PREFERENCES, sessions(titled("alpha", "beta")), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  const taken = await page.locator("#strip-keyboard").evaluate((button) => {
    const { x, y } = button.getBoundingClientRect();
    const at = (type: string, across: number) =>
      new PointerEvent(type, { bubbles: true, isPrimary: true, pointerId: 7, clientX: x - across, clientY: y });
    // Not every browser lets a page make a touch of its own.
    const moves = (...ways: number[]) => {
      const event = new Event("touchmove", { bubbles: true, cancelable: true });
      const touches = ways.map((across) => ({ clientX: x - across, clientY: y }));
      Object.defineProperty(event, "touches", { value: touches });
      return !button.dispatchEvent(event);
    };
    button.dispatchEvent(at("pointerdown", 0));
    const all = [moves(1), moves(6), moves(40), moves(40, 0)];
    button.dispatchEvent(at("pointerup", 40));
    return all;
  });
  expect(taken).toEqual([false, false, true, false]);
});

// An iPhone makes no click of two quick taps, or of a finger that slipped too
// far. Playwright's WebKit makes one. So only the finger is told of here.
test("#2582: a finger lifted from a Keyboard button brings up the keyboard with no click, and one lifted elsewhere does not @all", async ({ page, web }) => {
  await device(page);
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  const lifts = (button: string, from: number, right: number, down: number, held = 0, more = 0) =>
    page.locator(button).evaluate(
      (element, [from, right, down, held, more]) => {
        (document.activeElement as HTMLElement | null)?.blur();
        const box = element.getBoundingClientRect();
        const place = { clientX: box.left + box.width * from + right, clientY: box.top + box.height * from + down };
        const event = new Event("touchend", { bubbles: true, cancelable: true });
        Object.defineProperty(event, "changedTouches", { value: Array(1 + more).fill(place) });
        Object.defineProperty(event, "touches", { value: Array(held).fill(place) });
        const taken = !element.dispatchEvent(event);
        return [taken, document.activeElement?.matches("input, textarea") === true];
      },
      [from, right, down, held, more] as const,
    );
  for (const [size, button] of [
    [PHONE, "#strip-keyboard"],
    [{ width: WIDE_FROM, height: WIDE_FROM }, "#touch-keyboard"],
  ] as const) {
    await resizeWindow(page, size.width, size.height);
    await expect(page.locator(button)).toBeVisible();
    // In its middle, twice, and at each of its corners.
    for (const from of [0.5, 0.5, 0, 1]) {
      expect(await lifts(button, from, 0, 0)).toEqual([true, true]);
    }
    // Just past each edge, while another finger is down, and two at once.
    for (const [from, right, down] of [
      [0, -1, 0],
      [0, 0, -1],
      [1, 1, 0],
      [1, 0, 1],
    ] as const) {
      expect(await lifts(button, from, right, down)).toEqual([false, false]);
    }
    expect(await lifts(button, 0.5, 0, 0, 1)).toEqual([false, false]);
    expect(await lifts(button, 0.5, 0, 0, 0, 1)).toEqual([false, false]);
  }
});

test("WUI-04: a session is searched for and chosen in the sheet, and swiped to", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await touch.taps(await middle(page, "#strip-sessions"));
  await expect(page.locator(SHEET)).toBeVisible();
  await touch.taps(await middle(page, "#search"));
  await expect(page.locator("#search")).toBeFocused();
  await page.keyboard.type("oth");
  await expect(page.locator("#list-rows li")).toHaveCount(1);
  await page.screenshot({ path: test.info().outputPath("search.png") });
  await touch.taps(await middle(page, "#list-rows button[data-session]"));
  await expect(page.locator(SHEET)).toBeHidden();
  // The user goes on to look at it: no keyboard comes up by itself.
  expect(await takesText(page)).toBe(false);
  await shows(page, clocks, "other");
  await expect(page.locator("#strip-label")).toHaveText("Other");
  const { x, y } = await middle(page, "#strip");
  await touch.draws({ x: x + 80, y }, { x: x - 80, y });
  await shows(page, clocks, "ready");
  await page.screenshot({ path: test.info().outputPath("session.png") });
  // The first tap after a swipe counts.
  await tapsSession(page, touch);
  await page.keyboard.type("typed");
  await program.gets("typed");
  await other.gets("");
});

test("WUI-04: everything in the phone layout has a way by the keyboard @all", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  // Both commands of the sessions open the one list, with the keyboard in its search.
  for (const key of ["Control+s", "Control+g"]) {
    await page.keyboard.press(key);
    await expect(page.getByRole("combobox", { name: "Search sessions" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.locator(SHEET)).toBeHidden();
    expect(await focus(page)).toBe("terminal");
  }
  await page.locator("#strip-sessions").focus();
  await page.keyboard.press("Enter");
  await expect(page.locator(SHEET)).toBeVisible();
  // Nothing beside the sheet can take the keyboard while it is open.
  await page.locator("#terminal textarea").evaluate((field) => (field as HTMLElement).focus());
  expect(await focus(page)).toBe("search");
  // From tab to tab, round the end and back, with the keyboard on the tab.
  await page.getByRole("tab", { name: "Sessions" }).focus();
  for (const [key, name] of [
    ["ArrowRight", "Commands"],
    ["ArrowRight", "Keys"],
    ["ArrowRight", "Sessions"],
    ["End", "Keys"],
    ["Home", "Sessions"],
  ]) {
    await page.keyboard.press(key);
    await expect(page.getByRole("tab", { name })).toBeFocused();
    await expect(page.getByRole("tab", { selected: true })).toHaveText(name);
    await expect(page.getByRole("tabpanel")).toHaveCount(1);
    await expect(page.getByRole("tabpanel", { name })).toBeVisible();
  }
  await page.locator("#search").focus();
  await page.keyboard.type("oth");
  await page.keyboard.press("Enter");
  await expect(page.locator(SHEET)).toBeHidden();
  await shows(page, clocks, "other");
  // This device has a keyboard of its own, so the session has it at once.
  await page.keyboard.type("typed");
  await other.gets("typed");
  await program.gets("");
});

test("WUI-04: what a finger presses is large enough, and a session's texts are text @all", async ({ page, web }) => {
  const markup = "<img src=x onerror=alert(1)>";
  const named = { name: `${markup}${"n".repeat(80)}`, title: markup, colour: "bright-blue", machine: markup };
  await fed(page, web, [PREFERENCES, sessions([row("1", named), row("2", {})]), selection("1")]);
  await resizeWindow(page, 320, 480);
  // The machine is a chip before the label, and each is text.
  await expect(page.locator("#strip-label .machine")).toHaveText(markup);
  await expect(page.locator("#strip-label .label")).toHaveText(`${named.name} • ${markup}`);
  // The band under what the strip says has the session's colour, and every press goes through it.
  const band = (style: string) => page.locator("#strip").evaluate((strip, style) => getComputedStyle(strip, "::after").getPropertyValue(style), style);
  expect([await band("background-color"), await band("height"), await band("pointer-events")]).toEqual(["rgb(140, 200, 255)", "9px", "none"]);
  const [strip, text] = [await page.locator("#strip").boundingBox(), await page.locator("#strip-label .label").boundingBox()];
  expect(strip?.height).toBe(55);
  expect((text?.y ?? 0) + (text?.height ?? 0)).toBeLessThanOrEqual((strip?.y ?? 0) + 46);
  for (const button of await page.locator("#strip button:visible").all()) {
    expect((await button.boundingBox())?.height).toBe(55);
    // Its icon is beside the text, not lower.
    const icon = await button.locator("svg").boundingBox();
    expect(Math.abs((icon?.y ?? 0) + (icon?.height ?? 0) / 2 - (text?.y ?? 0) - (text?.height ?? 0) / 2)).toBeLessThanOrEqual(1);
  }
  const pressed = async (selector: string) => {
    for (const button of await page.locator(selector).all()) {
      const box = await button.boundingBox();
      expect(box?.width, selector).toBeGreaterThanOrEqual(40);
      expect(box?.height, selector).toBeGreaterThanOrEqual(40);
      // All of it is on the page.
      expect((box?.x ?? 0) + (box?.width ?? 0), selector).toBeLessThanOrEqual(320);
    }
  };
  await pressed("#strip button:visible");
  await page.locator("#strip-sessions").click();
  await pressed("#list :is(button, input):visible");
  await expect(page.locator("#list-rows .name").first()).toHaveText(named.name);
  await expect(page.locator("#view img")).toHaveCount(0);
  await expect(page.locator("#list-rows .more")).toHaveText(["⋯", "⋯"]);
  // Every row is as high as the next, and a field's text is large enough that no phone zooms in on it.
  const heights = await page.locator("#list-rows li").evaluateAll((rows) => rows.map((one) => one.clientHeight));
  expect(heights).toEqual([60, 60]);
  await expect(page.locator("#search")).toHaveCSS("font-size", "16px");
});

test("#2211: what is wrong with a session is said on its row of the sheet, and not on the strip @all", async ({ page, web }) => {
  const refused = "Termination refused: busy";
  const lost = "The connection to the session daemon was lost";
  const rows = [
    row("alpha", { name: "alpha", title: "vim", order: 0, delete_error: refused }),
    row("beta", { title: "beta", order: 1 }),
    row("gamma", { name: "gamma", title: "top", order: 2, machine: "laptop" }),
  ];
  await fed(page, web, [PREFERENCES, sessions(rows), { ...selection("beta"), message: lost }]);
  // The wide layout's header says it, and its rows do not.
  await expect(page.locator("#error")).toHaveText(lost);
  await expect(page.locator("#sessions .error")).toHaveCount(0);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  await expect(page.locator("#strip")).not.toContainText(lost);
  await page.locator("#strip-sessions").click();
  const option = (session: string) => page.locator(`#list-rows button[data-session="${session}"]`);
  const wrong = page.locator("#list-rows .error");
  await expect(wrong).toHaveText([refused, lost]);
  for (const one of await wrong.all()) {
    await expect(one).toBeVisible();
    expect(await one.evaluate(({ scrollWidth, clientWidth }) => scrollWidth <= clientWidth)).toBe(true);
  }
  await expect(option("alpha").locator(".error")).toHaveText(refused);
  await expect(page.getByRole("gridcell", { name: `alpha Idle ${refused} vim`, exact: true })).toHaveCount(1);
  await expect(option("gamma").locator(".title")).toHaveText("top");
  const heights = await page.locator("#list-rows li").evaluateAll((all) => all.map((one) => one.clientHeight));
  expect(heights).toEqual([60, 60, 60]);
  // Nothing is wrong with them any more.
  await tell(page, [{ ...sessions([row("alpha", { name: "alpha", title: "vim", order: 0 })]), complete: false }, selection("beta")]);
  await expect(wrong).toHaveCount(0);
  await expect(option("alpha").locator(".title")).toHaveText("vim");
});

test("WUI-01: a phone that is turned on its side keeps the phone layout, and a tablet has the wide one @all", async ({ page, web }) => {
  await device(page);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  const phone = async (width: number, height: number) => {
    await resizeWindow(page, width, height);
    await expect.poll(() => parts(page), `${width} ${height}`).toEqual(["strip", "key-row"]);
    const [row, strip] = [await page.locator("#key-row").boundingBox(), await page.locator("#strip").boundingBox()];
    expect(row).toMatchObject({ x: 0, width });
    expect(strip).toMatchObject({ x: 0, y: (row?.y ?? 0) + (row?.height ?? 0), width });
    expect((strip?.y ?? 0) + (strip?.height ?? 0)).toBe(height);
  };
  await phone(PHONE.width, PHONE.height);
  await phone(PHONE.height, PHONE.width);
  await phone(1000, TABLET - 1);
  // A screen that is a pixel higher, and no wider, is a tablet's.
  await resizeWindow(page, 1000, TABLET);
  await expect.poll(() => parts(page)).toEqual(["sidebar", "header", "key-row"]);
  await phone(1000, TABLET - 1);
  await phone(PHONE.width, PHONE.height);
});

test("WUI-01: a tablet is one still where the user has the wide layout from another width @all", async ({ page, web }) => {
  await device(page);
  await resizeWindow(page, 1180, 820);
  await fed(page, web, [{ ...SETUP, wide_from_px: 900 }, PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  await expect.poll(() => parts(page)).toEqual(["sidebar", "header", "key-row"]);
  // Upright it is narrower than the user wants the wide layout to be.
  await resizeWindow(page, 820, 1180);
  await expect.poll(() => parts(page)).toEqual(["strip", "key-row"]);
});

for (const [layout, window, bar, id] of [
  ["phone", PHONE, "#strip", "strip-sessions"],
  ["wide", { width: 1024, height: 768 }, "#header", "header-sessions"],
] as const) {
  test(`#2386: ☰ is at the left of the title bar, wherever the key row was moved, in the ${layout} layout @all`, async ({ page, web }) => {
    await device(page);
    await resizeWindow(page, window.width, window.height);
    const names = "Esc Tab Ctrl Alt Shift Enter Left Down Up Right PageUp PageDown Home End Delete prefix F1 F2 F3 F4 F5 F6 F7 F8 F9".split(" ");
    await fed(page, web, [{ ...PREFERENCES, key_row: [...names, "web.settings"] }, sessions(titled("alpha")), selection("alpha")]);
    await expect(page.locator("#load-screen")).toBeHidden();
    // It is there once: in the bar, and not in the row too.
    const button = page.getByRole("button", { name: "Sessions and commands" });
    await expect(button).toHaveCount(1);
    await expect(button).toHaveAttribute("id", id);
    const place = await button.boundingBox();
    const [left, items] = [await page.locator(bar).boundingBox(), await page.locator(`${bar}-items`).boundingBox()];
    expect((place?.x ?? 0) - (left?.x ?? 0)).toBeLessThan(20);
    expect((place?.x ?? 0) + (place?.width ?? 0)).toBeLessThanOrEqual(items?.x ?? 0);
    const row = page.locator("#key-row");
    for (const to of [0, 10_000]) {
      const at = await row.evaluate((one, to) => {
        one.scrollLeft = to;
        return one.scrollLeft;
      }, to);
      expect(at > 0).toBe(to > 0);
      expect(await button.boundingBox()).toEqual(place);
      await button.click();
      await expect(page.locator(SHEET)).toBeVisible();
      await page.locator("#close-list").click();
      await expect(page.locator(SHEET)).toBeHidden();
      // The keyboard rests in the row, which stays where it was, and the session is not left by that.
      await expect(row).toBeFocused();
      await expect(row).toHaveCSS("outline-style", "none");
      expect(await row.evaluate((one) => one.scrollLeft)).toBe(at);
      expect(await takesText(page)).toBe(false);
      await expect(page.locator("#away")).toBeHidden();
    }
    await page.keyboard.press("Tab");
    await expect(page.locator('#key-row [data-key="Esc"]')).toBeFocused();
  });
}

test("#2386: without a key row the strip has the same button at the same place, and the wide layout has it not @all", async ({ page, web }) => {
  await resizeWindow(page, PHONE.width, PHONE.height);
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  const button = page.getByRole("button", { name: "Sessions and commands" });
  expect((await button.boundingBox())?.x).toBeLessThan(20);
  await resizeWindow(page, 1280, 720);
  await expect(button).toHaveCount(0);
  await expect(page.locator("#commands")).toBeVisible();
  await expect(page.locator("#keys")).toBeVisible();
});

test("#2360: the key row is under the session and the strip at the bottom, and Tab goes through them so @all", async ({ page, web }) => {
  await device(page);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  const place = async (part: string) => (await page.locator(part).boundingBox()) as { x: number; y: number; width: number; height: number };
  await expect(page.locator("#strip")).toBeVisible();
  const [terminal, row, strip] = [await place("#terminal"), await place("#key-row"), await place("#strip")];
  expect(row).toMatchObject({ x: 0, y: terminal.y + terminal.height, width: PHONE.width });
  expect(strip).toMatchObject({ x: 0, y: row.y + row.height, width: PHONE.width });
  expect(strip.y + strip.height).toBe(PHONE.height);
  await page.locator("#key-settings").focus();
  for (const next of ["strip-sessions", "strip-keyboard"]) {
    await page.keyboard.press("Tab");
    expect(await focus(page)).toBe(next);
  }
});

test("WACC-09: two fingers zoom a phone's page only while the preference is on", async ({ page, web }) => {
  const zoom = (phone_zoom: boolean) => ({ ...PREFERENCES, phone_zoom });
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  const scale = () => page.evaluate(() => (window.visualViewport as VisualViewport).scale);

  for (const part of ["#terminal", "#strip", "#key-row"]) {
    await touch.spreads(await middle(page, part));
    expect(await scale()).toBe(1);
  }
  await tell(page, [zoom(true)]);
  await expect(page.locator("html")).not.toHaveClass(/no-zoom/);
  await touch.spreads(await middle(page, "#terminal"));
  await expect.poll(scale).toBeGreaterThan(1);
  // It takes the zoom back at once.
  await tell(page, [zoom(false)]);
  await expect.poll(scale).toBe(1);
});

test("WACC-09: a phone's page refuses the gesture that WebKit zooms by, and the end of the page leads nowhere @all", async ({ page, web }) => {
  await device(page);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await fed(page, web, [PREFERENCES, sessions(titled("alpha")), selection("alpha")]);
  const refused = () =>
    page.evaluate(() => !document.body.dispatchEvent(new Event("gesturestart", { bubbles: true, cancelable: true })));
  const viewport = page.locator('meta[name="viewport"]');
  await expect(viewport).toHaveAttribute("content", /maximum-scale=1/);
  expect(await refused()).toBe(true);
  const past = await page.evaluate(() => getComputedStyle(document.documentElement).overscrollBehaviorX);
  expect(past).toBe("none");
  // On its side it is a phone still.
  await resizeWindow(page, PHONE.height, PHONE.width);
  expect(await refused()).toBe(true);
  await tell(page, [{ ...PREFERENCES, phone_zoom: true }]);
  await expect(viewport).not.toHaveAttribute("content", /maximum-scale/);
  expect(await refused()).toBe(false);
});

test("WUI-01: the header of a touch device has no button that its key row has, and is one line on a small tablet @all", async ({ page, web }) => {
  await device(page);
  await resizeWindow(page, WIDE_FROM, WIDE_FROM);
  const all = ["web.compose", "web.copy", "web.font_smaller", "web.font_larger", "web.full_screen"];
  const has = (...names: string[]) => ({ ...PREFERENCES, key_row: ["Esc", ...names, "web.settings"] });
  await fed(page, web, [has(...all), sessions(titled("alpha")), selection("alpha")]);
  const tools = page.locator("#toolbar button:visible");
  const titles = () => tools.evaluateAll((buttons) => buttons.map((button) => (button as HTMLElement).title));
  await expect(page.locator("#key-row")).toBeVisible();
  expect(await titles()).toEqual(["Keyboard"]);
  const line = await page.locator("#header").boundingBox();
  expect(line?.height).toBeLessThan(60);
  // One that the user took out of the row is in the header.
  await tell(page, [has("web.copy")]);
  await expect.poll(async () => (await titles()).filter((title) => title !== "Full screen")).toEqual(["Compose", "Smaller font", "Larger font", "Keyboard"]);
  // It brings the on-screen keyboard up, for the session.
  expect(await takesText(page)).toBe(false);
  await page.locator("#touch-keyboard").click();
  expect(await takesText(page)).toBe(true);
});
