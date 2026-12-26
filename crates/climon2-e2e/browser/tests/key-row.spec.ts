// The key row and its modifiers (#1393): WKEY-05 at the Page layer, and what
// WLOSS-03 says of a tap on the row. A page that is given its session directly
// shows what each key sends. The browsers that can simulate no finger are told
// by a stand-in that their device is a touch device, and are clicked. The tests
// that run in Chromium alone have a touch device that it simulates, most with
// its finger and one with a real session. No real on-screen keyboard has a
// part in any of them: `input-method.ts` makes the events of one.
import type { Locator, Page } from "@playwright/test";
import { shows } from "../drawn";
import { PREFERENCES, row, sessions, tell } from "../fed";
import { given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { type Step, does } from "../input-method";
import { KEYBOARD, PHONE, Touch, device, inRow, middle, onScreenKeyboard, takesText } from "../phone";
import { resizeWindow } from "../room";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** The events by which the browser said that a finger is on a key no more. */
  var left: string[];
  /** Each message that the page wrote for a screen reader. */
  var announced: string[];
}

/** The default row (docs/for-humans/behaviour/web-monitor/preferences.md, "The key row"). */
const DEFAULT = [
  ..."sessions.large Esc Tab Ctrl Alt Shift Left Down Up Right PageUp PageDown Home End Delete prefix".split(" "),
  ..."web.compose web.copy web.font_smaller web.font_larger web.full_screen web.settings".split(" "),
];
const TERMINAL = "Terminal input";

/** The key or button of the row that is called `name`. */
const key = (page: Page, name: string) => page.locator("#key-row").getByRole("button", { name, exact: true });

/** Clicks the keys called `names`, one after the other. */
async function clicks(page: Page, ...names: string[]): Promise<void> {
  for (const name of names) {
    await key(page, name).click();
  }
}

/** Shows a session with the keyboard in it, on a page whose key row has `names`. */
async function opened(page: Page, web: WebMonitor, clocks: Clocks, names = DEFAULT): Promise<void> {
  await given(page, web, "ready");
  await shows(page, clocks, "ready");
  await tell(page, [{ ...PREFERENCES, key_row: names }, sessions(["0", "1", "2"].map((session) => row(session)))]);
  await page.getByRole("textbox", { name: TERMINAL }).focus();
}

/** Waits until the session was sent `text` and nothing else since the last look. */
async function sends(page: Page, text: string): Promise<void> {
  await expect.poll(async () => (await input(page)).map((one) => one.slice("input ".length)).join("")).toBe(text);
  await page.evaluate(() => {
    sent.length = 0;
  });
}

/** One character of an on-screen keyboard that sends text at once. */
const text = (insert: string): Step[] => [{ taken: true }, { insert }];

test("WKEY-05: one tap arms a modifier for one key, two lock it and three release it @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  for (const [name, left] of [["Ctrl", "5"], ["Alt", "3"], ["Shift", "2"]]) {
    const modified = `\x1b[1;${left}D`;
    await clicks(page, name);
    await expect(key(page, `${name}, armed`)).toHaveClass("key armed");
    await clicks(page, "Left", "Left");
    await sends(page, `${modified}\x1b[D`);
    await expect(key(page, name)).toHaveClass("key");

    await clicks(page, name, `${name}, armed`);
    await expect(key(page, `${name}, locked`)).toHaveClass("key locked");
    await clicks(page, "Left", "Left");
    await sends(page, modified + modified);
    await clicks(page, `${name}, locked`, "Left");
    await expect(key(page, name)).toHaveClass("key");
    await sends(page, "\x1b[D");
  }
  // Several at once, one of them locked.
  await clicks(page, "Ctrl", "Ctrl, armed", "Alt", "Left", "Left");
  await sends(page, "\x1b[1;7D\x1b[1;5D");
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
});

test("WKEY-05: a modifier joins the next key of an on-screen keyboard, however that sends it @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const cases: [string, string[], Step[], string][] = [
    ["text at once", ["Ctrl"], [...text("c"), ...text("c")], "\x03c"],
    ["a capital by itself", ["Ctrl"], text("C"), "\x03"],
    ["a word that is composed", ["Ctrl"], [{ compose: ["c"] }, { compose: ["d", "do"] }], "\x03do"],
    ["Alt", ["Alt"], text("b"), "\x1bb"],
    ["Shift", ["Shift"], [...text("b"), ...text("b")], "Bb"],
    ["Backspace", ["Alt"], [{ taken: true }, { erase: 1 }], "\x1b\x7f"],
    ["a paste of its keys", ["Ctrl"], text("v"), "\x16"],
    ["a swiped word, which is no key", ["Ctrl"], [{ insert: "word" }, ...text("c")], "wordc"],
  ];
  for (const [name, taps, steps, sent] of cases) {
    await test.step(name, async () => {
      await clicks(page, ...taps);
      await does(page, steps);
      await sends(page, sent);
      await expect(key(page, taps[0])).toHaveClass("key");
    });
  }
  // One that sends presses, as an iPhone's does.
  await clicks(page, "Ctrl");
  await page.keyboard.press("w");
  await page.keyboard.press("w");
  await sends(page, "\x17w");
  await clicks(page, "Ctrl", "Ctrl, armed");
  await does(page, [...text("a"), ...text("w")]);
  await page.keyboard.press("c");
  await clicks(page, "Ctrl, locked");
  await page.keyboard.press("c");
  await sends(page, "\x01\x17\x03c");
});

test("WKEY-05: the combination runs commands, and waits for the prefix, as a pressed key does @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const cue = page.locator("#prefix");
  const list = page.locator("#close-list");
  const field = page.getByRole("textbox", { name: TERMINAL });
  const closes = async () => {
    await expect(list).toBeVisible();
    await list.click();
    await expect(list).toBeHidden();
    await field.focus();
  };
  // Direct: Ctrl+G is a command's, and the session's after the prefix.
  await clicks(page, "Ctrl");
  await does(page, text("g"));
  await closes();
  await clicks(page, "Prefix");
  await expect(cue).toHaveText("Direct · prefix…");
  await clicks(page, "Ctrl");
  await does(page, text("g"));
  await sends(page, "\x07");
  // What is armed waits while the prefix is pressed.
  await clicks(page, "Ctrl", "Prefix");
  await expect(key(page, "Ctrl, armed")).toBeVisible();
  await does(page, text("g"));
  await sends(page, "\x07");
  await clicks(page, "Prefix", "Prefix");
  await sends(page, "\x1d");
  await clicks(page, "Alt", "Down");
  await expect.poll(async () => (await requested(page, "session_select")).map(({ session }) => session)).toEqual(["2"]);
  // Prefixed: the other way round.
  await clicks(page, "Prefix");
  await does(page, text("2"));
  await expect(page.locator("#header-items")).toContainText("Prefixed");
  await page.evaluate(() => {
    sent.length = 0;
  });
  await clicks(page, "Ctrl");
  await does(page, text("g"));
  await sends(page, "\x07");
  await clicks(page, "Prefix", "Ctrl");
  await does(page, text("g"));
  await closes();
  expect(await input(page)).toEqual([]);
  // The prefix and Tab lead to the sidebar, where the row's keys are its own, and Esc leads back.
  await clicks(page, "Prefix", "Tab");
  await expect(page.locator("#sidebar :focus")).toHaveCount(1);
  const at = () => page.evaluate(() => (document.activeElement as HTMLElement).dataset.session);
  expect(await at()).toBe("1");
  await clicks(page, "Down");
  expect(await at()).toBe("2");
  await clicks(page, "Esc");
  await expect(field).toBeFocused();
  expect(await input(page)).toEqual([]);
});

/** The requests of `type` that the page made. */
function requested(page: Page, type: string): Promise<Record<string, unknown>[]> {
  return page.evaluate(
    (type) => sent.filter((one) => one.startsWith("{")).map((one) => JSON.parse(one)).filter((one) => one.type === type),
    type,
  );
}

test("#1393: each key sends what a keyboard's does, in the modes of the terminal @all", async ({ page, web, clocks }) => {
  await device(page);
  const functions = Array.from({ length: 12 }, (_, at) => `F${at + 1}`);
  const names = ["Esc", "Tab", "Left", "Down", "Up", "Right", "PageUp", "PageDown", "Home", "End", "Delete"];
  const symbols = ["|", "/", "-", "~", ":"];
  await opened(page, web, clocks, ["sessions.large", ...names, "Shift", ...functions, ...symbols, "web.settings"]);
  // Off the row's own focus: the keys are the session's though a button has the keyboard.
  await page.locator("#key-sessions").focus();
  await clicks(page, "Esc", "Tab", "Left", "Down", "Up", "Right");
  await sends(page, "\x1b\t\x1b[D\x1b[B\x1b[A\x1b[C");
  await clicks(page, "Page up", "Page down", "Home", "End", "Delete");
  await sends(page, "\x1b[5~\x1b[6~\x1b[H\x1b[F\x1b[3~");
  await clicks(page, ...functions);
  await sends(page, "\x1bOP\x1bOQ\x1bOR\x1bOS\x1b[15~\x1b[17~\x1b[18~\x1b[19~\x1b[20~\x1b[21~\x1b[23~\x1b[24~");
  await clicks(page, ...symbols);
  await sends(page, "|/-~:");
  await clicks(page, "Shift", "Tab");
  await sends(page, "\x1b[Z");
  // A program that asks for the application's cursor keys gets them.
  await page.evaluate(() => gives("\x1b[?1hnow"));
  await shows(page, clocks, "now");
  await clicks(page, "Left", "Home");
  await sends(page, "\x1bOD\x1bOH");
  await expect(page.locator("#key-sessions")).toBeFocused();
});

test("WKEY-05: Alt is Alt on a tablet that says it is a Mac @all", async ({ page, web, clocks }) => {
  await device(page, true);
  await opened(page, web, clocks);
  await clicks(page, "Alt");
  await does(page, text("b"));
  await clicks(page, "Ctrl");
  await does(page, text("v"));
  await sends(page, "\x1bb\x16");
});

test("#1393: what is armed goes with what it was for, and a locked modifier stays @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  await clicks(page, "Alt", "Alt, armed", "Ctrl");
  await tell(page, [{ type: "selection", session: "2", view: "live", control: "controlling", message: null, older_omitted: false }]);
  await expect(key(page, "Ctrl")).toHaveClass("key");
  await expect(key(page, "Alt, locked")).toBeVisible();
});

test("#1393: the row has the order that the user gave it, in every change, and keeps the keyboard @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const names = () =>
    page.locator("#key-row button:visible").evaluateAll((all) => all.map((one) => (one as HTMLElement).dataset.key ?? one.id));
  const buttons = ["key-compose", "key-copy", "key-smaller-font", "key-larger-font", "key-full-screen", "key-settings"];
  expect(await names()).toEqual(["key-sessions", ...DEFAULT.slice(1, 16), ...buttons]);
  for (const button of await page.locator("#key-row button:visible").all()) {
    const { width = 0, height = 0 } = (await button.boundingBox()) ?? {};
    expect(Math.min(width, height)).toBeGreaterThanOrEqual(40);
  }
  await page.locator("#key-settings").focus();
  await tell(page, [{ ...PREFERENCES, key_row: ["web.settings", "F5", "web.copy", "Esc", "sessions.large"] }]);
  await expect.poll(names).toEqual([
    "key-settings",
    "F5",
    "key-copy",
    "Esc",
    "key-sessions",
  ]);
  await expect(page.locator("#key-settings")).toBeFocused();
  await clicks(page, "F5");
  await sends(page, "\x1b[15~");
});

test("WLOSS-03: while the connection is lost a tap on a key flashes the bar and sends nothing @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  await page.evaluate(() => {
    sent.length = 0;
    ends(1006);
  });
  const bar = page.locator("#lost");
  await expect(bar).toBeVisible();
  for (const taps of [["Esc"], ["Ctrl", "Delete"]]) {
    await clicks(page, ...taps);
    await expect(bar).toHaveClass(/flash/);
    await clocks.advance(600);
    await expect(bar).not.toHaveClass(/flash/);
  }
  await clicks(page, "Ctrl");
  await does(page, text("c"));
  await expect(bar).toHaveClass(/flash/);
  expect(await page.evaluate(() => sent)).toEqual([]);
});

test("WKEY-05: a finger on the row leaves the on-screen keyboard as it is, up or down", async ({ page, web, clocks, used }, info) => {
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  const tap = async (name: string) => touch.taps(await inRow(key(page, name)));
  // Down: it stays down, and the session has the keys all the same.
  await page.evaluate(() => (document.activeElement as HTMLElement).blur());
  await tap("Left");
  await program.gets("\x1b[D");
  expect(await takesText(page)).toBe(false);
  // Up: the session keeps the keyboard focus, so the browser leaves it up.
  await touch.taps(await middle(page, "#terminal"));
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
  await onScreenKeyboard(page, KEYBOARD);
  await tap("Ctrl");
  await expect(key(page, "Ctrl, armed")).toBeVisible();
  await tap("Alt");
  await tap("Alt, armed");
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
  await page.screenshot({ path: info.outputPath("modifiers.png") });
  await tap("Left");
  await program.gets("\x1b[D\x1b[1;7D");
  await tap("Alt, locked");
  // Chromium's own support for input methods, by which an on-screen keyboard composes.
  const session = await page.context().newCDPSession(page);
  const composes = (text: string) =>
    session.send("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length });
  await tap("Ctrl");
  await composes("a");
  await program.gets("\x1b[D\x1b[1;7D\x01");
  await expect(page.locator(".composition-view.active")).toHaveCount(0);
  await session.send("Input.insertText", { text: "b" });
  await program.gets("\x1b[D\x1b[1;7D\x01b");
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
  // The row goes sideways under the finger, and presses nothing by that.
  const { y } = await middle(page, "#key-row");
  await touch.draws({ x: 60, y }, { x: 330, y });
  await touch.draws({ x: 330, y }, { x: 60, y });
  await expect.poll(() => page.locator("#key-row").evaluate((row) => row.scrollLeft)).toBeGreaterThan(100);
  await page.screenshot({ path: info.outputPath("sideways.png") });
  await page.keyboard.press("z");
  await program.gets("\x1b[D\x1b[1;7D\x01bz");
});

test("#1393: a modifier is down no more once the row is gone", async ({ page, web, clocks }) => {
  await given(page, web, "ready");
  await shows(page, clocks, "ready");
  await tell(page, [{ ...PREFERENCES, key_row: DEFAULT }]);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await clicks(page, "Ctrl", "Ctrl, armed");
  await touch.primary(false);
  await expect(page.locator("#toast-status")).toHaveText("Ctrl released");
  await page.getByRole("textbox", { name: TERMINAL }).focus();
  await page.keyboard.press("a");
  await sends(page, "a");
  await touch.primary(true);
  await expect(key(page, "Ctrl")).toHaveClass("key");
});

/** Holds the mouse down on `button` of the row. */
async function holds(page: Page, button: Locator): Promise<void> {
  const { x, y } = await inRow(button);
  await page.mouse.move(x, y);
  await page.mouse.down();
}

test("#2256: a held key repeats as a keyboard's does, and a modifier joins all of it @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const cases: [string, string][] = [
    ["Left", "\x1b[D"],
    ["Down", "\x1b[B"],
    ["Up", "\x1b[A"],
    ["Right", "\x1b[C"],
    ["Page up", "\x1b[5~"],
    ["Page down", "\x1b[6~"],
    ["Delete", "\x1b[3~"],
  ];
  for (const [name, sent] of cases) {
    await test.step(name, async () => {
      await holds(page, key(page, name));
      await clocks.advance(399);
      expect(await input(page)).toEqual([]);
      await clocks.advance(1);
      await sends(page, sent);
      await clocks.advance(150);
      await sends(page, sent.repeat(3));
      // The click that ends the hold presses nothing, nor does anything after it.
      await page.mouse.up();
      await clocks.advance(1000);
      expect(await input(page)).toEqual([]);
      await clicks(page, name);
      await sends(page, sent);
    });
  }
  // One that is let go in time is a tap.
  await holds(page, key(page, "Left"));
  await clocks.advance(399);
  await page.mouse.up();
  await clocks.advance(1000);
  await sends(page, "\x1b[D");

  await clicks(page, "Ctrl", "Alt", "Alt, armed");
  await holds(page, key(page, "Left"));
  await clocks.advance(500);
  await sends(page, "\x1b[1;7D".repeat(3));
  await expect(key(page, "Ctrl, armed")).toBeVisible();
  await page.mouse.up();
  await expect(key(page, "Ctrl")).toHaveClass("key");
  await clicks(page, "Alt, locked", "Left");
  await sends(page, "\x1b[D");
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
});

test("#2256: a held key runs a command once, and the other keys do not repeat @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  await clicks(page, "Alt");
  await holds(page, key(page, "Down"));
  await clocks.advance(1000);
  await page.mouse.up();
  expect((await requested(page, "session_select")).map(({ session }) => session)).toEqual(["2"]);
  expect(await input(page)).toEqual([]);
  for (const [name, sent] of [["Esc", "\x1b"], ["Tab", "\t"], ["Home", "\x1b[H"], ["End", "\x1b[F"]]) {
    await holds(page, key(page, name));
    await clocks.advance(1000);
    expect(await input(page)).toEqual([]);
    await page.mouse.up();
    await sends(page, sent);
  }
});

test("#2256: a held key repeats no more once it is not for the same thing @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const selected = { view: "live", control: "controlling", message: null, older_omitted: false };
  const ends: [string, () => Promise<unknown>][] = [
    ["the mouse leaves the key", () => page.mouse.move(100, 100)],
    ["a panel covers it", () => page.keyboard.press("Control+g")],
    ["the key is out of the row", () => tell(page, [{ ...PREFERENCES, key_row: ["Up", "web.settings"] }])],
    // The last: the page is given no picture of that session, and so takes no more input.
    ["another session", () => tell(page, [{ type: "selection", session: "2", ...selected }])],
  ];
  for (const [name, happens] of ends) {
    await test.step(name, async () => {
      await tell(page, [{ ...PREFERENCES, key_row: DEFAULT }]);
      await holds(page, key(page, "Left"));
      await clocks.advance(450);
      await sends(page, "\x1b[D\x1b[D");
      await happens();
      await clocks.advance(1000);
      expect(await input(page)).toEqual([]);
      await page.mouse.up();
      expect(await input(page)).toEqual([]);
      if (name === "a panel covers it") {
        await page.locator("#close-list").click();
        await page.getByRole("textbox", { name: TERMINAL }).focus();
      }
    });
  }
});

test("#2256: a held key stops as the connection is lost, does no more than a tap then, and opens no menu @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  const bar = page.locator("#lost");
  await holds(page, key(page, "Delete"));
  await clocks.advance(450);
  await sends(page, "\x1b[3~\x1b[3~");
  await page.evaluate(() => globalThis.ends(1006));
  await expect(bar).toBeVisible();
  // Nothing is thrown away by it, of which the bar would tell.
  await clocks.advance(50);
  await expect(bar).not.toHaveClass(/flash/);
  await clocks.advance(1000);
  await page.mouse.up();
  await expect(bar).not.toHaveClass(/flash/);
  expect(await input(page)).toEqual([]);
  // Lost already. An arrow would move the user in what they read.
  await holds(page, key(page, "Delete"));
  await clocks.advance(1000);
  await expect(bar).not.toHaveClass(/flash/);
  await page.mouse.up();
  await expect(bar).toHaveClass(/flash/);
  const menu = page.evaluate(
    () => new Promise((done) => addEventListener("contextmenu", (event) => done(event.defaultPrevented), { once: true })),
  );
  await key(page, "Delete").click({ button: "right" });
  expect(await menu).toBe(true);
});

test("#2256: a finger that holds a key repeats it, and one that swipes the row or leaves the key does not", async ({ page, web, clocks }) => {
  await opened(page, web, clocks);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  // What the browser says of the finger once it is no more on the key.
  await page.evaluate(() => {
    globalThis.left = [];
    const row = document.getElementById("key-row") as HTMLElement;
    for (const type of ["pointerup", "pointercancel", "pointerleave", "scrollend"]) {
      row.addEventListener(type, () => globalThis.left.push(type), { capture: true });
    }
  });
  const left = async (type: string) => {
    await expect.poll(() => page.evaluate(() => globalThis.left)).toContain(type);
    await page.evaluate(() => {
      globalThis.left.length = 0;
    });
  };
  const at = await inRow(key(page, "Left"));
  await touch.down(at);
  await clocks.advance(500);
  await sends(page, "\x1b[D".repeat(3));
  await touch.lifts();
  await left("pointerup");
  await clocks.advance(1000);
  expect(await input(page)).toEqual([]);

  // Up, off the row: the browser scrolls nothing by that.
  await touch.down(at);
  await clocks.advance(450);
  await sends(page, "\x1b[D\x1b[D");
  await touch.goes(at, { x: at.x, y: at.y - 200 });
  await left("pointerleave");
  await clocks.advance(1000);
  await touch.lifts();
  expect(await input(page)).toEqual([]);

  // Sideways, at once and after it repeated.
  const scrolled = () => page.locator("#key-row").evaluate((row) => row.scrollLeft);
  for (const [held, sent] of [[0, ""], [450, "\x1b[D\x1b[D"]] as const) {
    const from = await inRow(key(page, "Left"));
    const before = await scrolled();
    await touch.down(from);
    await clocks.advance(held);
    await sends(page, sent);
    await touch.goes(from, { x: from.x - 150, y: from.y });
    await left("pointercancel");
    await clocks.advance(1000);
    await touch.lifts();
    await expect.poll(scrolled).toBeGreaterThan(before + 50);
    expect(await input(page)).toEqual([]);
    // The row goes on by itself after a swipe. Only once it is at rest does it stay where the next round has it.
    await left("scrollend");
    await page.locator("#key-row").evaluate((row) => row.scrollTo(0, 0));
    await left("scrollend");
  }
  await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
});

test("#2257: a screen reader is told what the next key or a change released, and of no tap @all", async ({ page, web, clocks }) => {
  await device(page);
  await opened(page, web, clocks);
  await page.evaluate(() => {
    globalThis.announced = [];
    const line = document.getElementById("toast-status") as HTMLElement;
    const says = () => globalThis.announced.push(line.textContent ?? "");
    new MutationObserver(says).observe(line, { childList: true, characterData: true, subtree: true });
  });
  /** Holds that exactly `texts` were announced since the last look. */
  const hears = async (...texts: string[]) => {
    expect(await page.evaluate(() => globalThis.announced.splice(0))).toEqual(texts);
    await expect(page.getByRole("textbox", { name: TERMINAL })).toBeFocused();
    await expect(page.locator("#said")).toBeHidden();
  };
  await expect(page.locator("#toast-status")).toHaveRole("status");

  await clicks(page, "Ctrl", "Left", "Left");
  await sends(page, "\x1b[1;5D\x1b[D");
  await hears("Ctrl released");
  // The same words once more are news.
  await clicks(page, "Ctrl");
  await does(page, text("c"));
  await sends(page, "\x03");
  await hears("Ctrl released");
  await clicks(page, "Alt");
  await page.keyboard.press("w");
  await sends(page, "\x1bw");
  await hears("Alt released");
  await clicks(page, "Shift", "Alt", "Ctrl", "Left");
  await sends(page, "\x1b[1;8D");
  await hears("Ctrl, Alt and Shift released");
  // Held, it lets go once, after the last repeat.
  await clicks(page, "Ctrl");
  await holds(page, key(page, "Left"));
  await clocks.advance(500);
  await sends(page, "\x1b[1;5D".repeat(3));
  await hears();
  await page.mouse.up();
  await hears("Ctrl released");

  // A tap, and a key with only a locked one.
  await clicks(page, "Ctrl", "Ctrl, armed", "Left");
  await does(page, text("c"));
  await page.keyboard.press("c");
  await sends(page, "\x1b[1;5D\x03\x03");
  await clicks(page, "Ctrl, locked", "Left");
  await sends(page, "\x1b[D");
  await hears();

  // Dropped with what it was for.
  const selected = { type: "selection", session: "2", view: "live", message: null, older_omitted: false };
  await clicks(page, "Alt", "Alt, armed", "Ctrl");
  await tell(page, [{ ...selected, control: "controlling" }]);
  await hears("Ctrl released");
  await clicks(page, "Shift");
  await tell(page, [{ ...selected, view: "placeholder", control: "not_controlling", message: "Elsewhere" }]);
  expect(await page.evaluate(() => globalThis.announced.splice(0))).toEqual(["Shift released"]);
  await clicks(page, "Ctrl");
  await page.locator("#key-settings").click();
  expect(await page.evaluate(() => globalThis.announced.splice(0))).toEqual(["Ctrl released"]);
});
