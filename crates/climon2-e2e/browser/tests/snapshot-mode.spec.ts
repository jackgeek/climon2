// WTERM-10 at the Page layer (#1986): Snapshot mode in the web view, and Copy
// selection in it and outside it. Every expectation is written from that row,
// from #1986, and from "Snapshot mode" and "Copying" of
// docs/for-humans/behaviour/monitor/text-selection.md, which both monitors
// follow.
//
// In the last test the web monitor and its sessions are real. The others give
// a page a session's bytes and messages directly, so that each thing happens
// at a moment that the test knows. The clipboard is the page's own, kept by
// clipboard.ts: no test writes that of the computer it runs on.
import type { Page } from "@playwright/test";
import { keepsWrites, writes } from "../clipboard";
import { shows } from "../drawn";
import { PREFERENCES, row, sessions, tell } from "../fed";
import { given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { PHONE, Touch, device, inRow } from "../phone";
import { resizeWindow } from "../room";
import { shown } from "../shown";
import { COPY, KEYS, TOGGLE, freezes, marks, picture } from "../snapshot-mode";
import type { WebMonitor } from "../web-monitor";

const WIDE = { width: 1280, height: 800 };
const ROWS = [
  row("1", { title: "Fixture", name: "api" }),
  row("2", { title: "Other one", status: "Needs attention", state: "needs_attention", letter: "!" }),
];
const LIVE = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
const terminal = (page: Page) => page.getByRole("textbox", { name: "Terminal input" });
const control = (page: Page) => page.locator("#header-items .control");
const said = (page: Page) => page.locator("#said");
const notice = (page: Page) => page.locator("#picture-notice");
const field = (page: Page) => page.getByRole("combobox", { name: "Type a command" });
const written = async (page: Page) => (await writes(page)).map(({ text }) => text);
const presence = async (page: Page) => (await reports(page)).at(-1)?.presence;

/** What the page reported, in order. Its input is no message. */
async function reports(page: Page): Promise<Record<string, unknown>[]> {
  const all = await page.evaluate(() => sent.filter((one) => one.startsWith("{")).map((one) => JSON.parse(one)));
  return all.filter(({ type }) => type === "report");
}

/** What the page answered of its toasts, in order. */
async function answers(page: Page): Promise<string[]> {
  const all = await page.evaluate(() => sent.filter((one) => one.startsWith("{")).map((one) => JSON.parse(one)));
  return all.filter(({ type }) => type.startsWith("toast_")).map(({ type, toast }) => `${type} ${toast}`);
}

const toast = (id: number, rest: object = {}) => ({
  type: "toast",
  toast: { id, kind: "attention", state: null, session: "2", machine: null, text: "Other one", detail: null, remaining_ms: 3000, ...rest },
});

/** Has `page` show the session 1 with `output`, which has the keyboard, beside another. */
async function stands(page: Page, web: WebMonitor, clocks: Clocks, output: string, size = WIDE): Promise<void> {
  await page.setViewportSize(size);
  await keepsWrites(page);
  await given(page, web, output);
  await tell(page, [sessions(ROWS), LIVE]);
  await shows(page, clocks, output.split(/[\r\x1b]/)[0].trimEnd());
  await terminal(page).focus();
}

/** Runs the command `name` from the palette. */
async function runs(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+p");
  await field(page).fill(name);
  await expect(page.locator('#palette-rows [aria-selected="true"] .name')).toHaveText(name);
  await page.keyboard.press("Enter");
}

test("WTERM-10: any text on the page can be selected and copied while the session runs on, and the picture stays as it is @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "first row\r\nsecond row\r\n\r\nlast row");
  await expect(control(page)).toHaveText("Controlling");
  expect(await presence(page)).toBe("viewed");
  await runs(page, "Toggle snapshot mode");
  await expect(picture(page)).toBeFocused();
  // The header says so, on the page and in the picture. No notice is needed.
  await expect(control(page)).toHaveText("Snapshot");
  await expect(picture(page)).toContainText("Snapshot");
  await expect(notice(page)).toBeHidden();
  expect(await presence(page)).toBe("covered");

  await page.evaluate(() => gives("\x1b[2J\x1b[Hafterwards"));
  await tell(page, [sessions([row("1", { title: "Renamed" }), row("3", { title: "Newcomer" })])]);
  await shows(page, clocks, "afterwards");
  await expect(picture(page)).toContainText("second row");
  for (const later of ["afterwards", "Renamed", "Newcomer"]) {
    await expect(picture(page)).not.toContainText(later);
  }

  // A text of the session across rows, a button's in the sidebar and the header's: each with the mode on afterwards.
  await marks(page, "row", "last");
  await page.keyboard.press("Control+p");
  await expect(field(page)).toBeFocused();
  await field(page).fill("Copy selection");
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText("Copied 20 characters");
  expect(await written(page)).toEqual(["row\nsecond row\n\nlast"]);
  await tell(page, [KEYS]);
  for (const text of ["Needs attention", "Snapshot"]) {
    await marks(page, text);
    await page.keyboard.press(COPY);
    await expect.poll(async () => (await written(page)).at(-1)).toBe(text);
  }
  await expect(picture(page)).toBeVisible();
  expect(await input(page)).toEqual([]);

  // The copy ended the selection, so the next is of the whole picture.
  await page.keyboard.press(COPY);
  await expect.poll(async () => (await writes(page)).length).toBe(4);
  const lines = String((await written(page))[3]).split("\n");
  expect(lines).toContain("Other one Needs attention");
  const from = lines.indexOf("first row");
  expect(lines.slice(from, from + 5)).toEqual(["first row", "second row", "", "last row", ""]);
  expect((await writes(page)).every(({ active, items }) => active && items === 1)).toBe(true);
});

test("WTERM-10: the picture looks as the page did, and has no text that the page cut or hid", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "plain \x1b[31;1mred\x1b[0m \x1b[8msecret\x1b[0m end");
  const long = "a title that is far too long for the row of a sidebar of this width";
  await tell(page, [sessions([row("1", { title: "Fixture", name: "api" }), row("2", { title: long })])]);
  const looks = (selector: string, text: string) =>
    page.evaluate(
      ([selector, text]) => {
        const all = [...document.querySelectorAll<HTMLElement>(`${selector} *`)];
        const one = all.find((part) => part.childElementCount === 0 && part.textContent?.includes(text)) as HTMLElement;
        const { color, fontSize, fontWeight, fontFamily } = getComputedStyle(one);
        const range = document.createRange();
        range.selectNodeContents(one);
        const { left, top } = range.getBoundingClientRect();
        return { color, fontSize, fontWeight, fontFamily, left: Math.round(left), top: Math.round(top) };
      },
      [selector, text],
    );
  const parts = [
    ["#sidebar", "api"],
    ["#sidebar", "Idle"],
    ["#header", "•"],
    ["#terminal .xterm-rows", "red"],
    ["#terminal .xterm-rows", "end"],
  ];
  const before = await Promise.all(parts.map(([part, text]) => looks(part, text)));
  await freezes(page);
  expect(await Promise.all(parts.map(([, text]) => looks("#picture", text)))).toEqual(before);
  await expect(picture(page)).not.toContainText("secret");
  await expect(picture(page)).not.toContainText(long);
  await expect(picture(page)).toContainText("a title that is");
  // It has nothing that acts, and what lies beneath it is out of reach.
  await expect(picture(page).locator("button, input, textarea, a, [id]")).toHaveCount(0);
  expect(await page.evaluate(() => ["#sidebar", "#header-items", "#toolbar", "#terminal"].every((part) => document.querySelector(part)?.closest("[inert]") !== null))).toBe(true);
});

test("WTERM-10: a key for the session and a paste end the mode, and the session gets each once @all", async ({ page, web, clocks, browserName }) => {
  await stands(page, web, clocks, "ready");
  const goes = async (press: () => Promise<void>, got: string[]) => {
    const before = (await input(page)).length;
    await freezes(page);
    await press();
    await expect(picture(page)).toBeHidden();
    await expect(terminal(page)).toBeFocused();
    await expect.poll(async () => (await input(page)).slice(before)).toEqual(got.map((one) => `input ${one}`));
    await expect(control(page)).toHaveText("Controlling");
    expect(await presence(page)).toBe("viewed");
  };
  for (const [key, got] of [["a", "a"], ["Shift+Z", "Z"], ["Enter", "\r"], ["ArrowUp", "\x1b[A"], ["Control+c", "\x03"], ["Escape", "\x1b"]]) {
    await goes(() => page.keyboard.press(key), [got]);
  }
  // What is typed on goes on as ever.
  await goes(() => page.keyboard.type("Abc d"), [..."Abc d"]);
  // The prefix waits for its key in the mode, and then both are the session's.
  await freezes(page);
  await page.keyboard.press("Control+5");
  await expect(picture(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(picture(page)).toBeHidden();
  await expect.poll(async () => (await input(page)).slice(-2).join("")).toContain("input \x1b");

  // A modifier alone, and a command that cannot run, leave the mode on.
  await freezes(page);
  await page.keyboard.press("Shift");
  await page.keyboard.press("Control");
  await tell(page, [{ type: "availability", commands: [{ id: "session.delete", reason: "Not this one" }] }]);
  await expect(picture(page)).toBeVisible();
  const parts = () => page.evaluate(() => sent.filter((one) => one.startsWith("{") && JSON.parse(one).type === "part").map((one) => JSON.parse(one).text));
  await page.evaluate(() => {
    const clipboardData = new DataTransfer();
    clipboardData.setData("text/plain", "pasted text");
    document.activeElement?.dispatchEvent(new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }));
  });
  if (browserName === "chromium") {
    // The other two hand a page's own paste over without its text.
    await expect.poll(async () => (await parts()).join("")).toBe("pasted text");
  }
  await expect(picture(page)).toBeHidden();
});

test("WTERM-10: another command, a switch, a resize, the session's end and losing it each end the mode", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "ready");
  const ends: Record<string, () => Promise<unknown>> = {
    "the toggle again": () => page.keyboard.press(TOGGLE),
    "the toggle from the palette": () => runs(page, "Toggle snapshot mode"),
    "another command": () => runs(page, "Larger font"),
    "a command's own key": () => page.keyboard.press("Control+5").then(() => page.keyboard.press("Tab")),
    "a switch to another session": () => tell(page, [{ ...LIVE, session: "2" }]),
    "a window of another size": () => resizeWindow(page, WIDE.width - 40, WIDE.height),
    "the session's end": () => tell(page, [{ ...LIVE, view: "history", control: "history", message: "It ended" }]),
    "another web view that takes it": () => tell(page, [{ ...LIVE, view: "placeholder", control: "not_controlling", message: "Shown elsewhere" }]),
    "no session any more": () => tell(page, [{ ...LIVE, session: null, view: "none", control: null }]),
  };
  for (const [what, end] of Object.entries(ends)) {
    await tell(page, [LIVE]);
    await terminal(page).focus();
    await freezes(page);
    await end();
    await expect(picture(page), what).toBeHidden();
    await expect(picture(page), what).toBeEmpty();
    await expect(page.locator("#terminal"), what).not.toHaveAttribute("inert");
    // Every panel that the command opened is closed again.
    await page.keyboard.press("Escape");
  }
});

test("WTERM-10: with the mode on no mouse reaches the program, and with it off the program has its mouse again", async ({ page, web, clocks }) => {
  // It asks for every move of the mouse.
  await stands(page, web, clocks, "ready\x1b[?1003h\x1b[?1006h");
  const middle = async () => {
    const { x, y } = (await page.locator("#terminal").boundingBox()) as { x: number; y: number };
    return [x + 60, y + 40] as const;
  };
  const [x, y] = await middle();
  await page.mouse.move(x, y);
  await page.mouse.down();
  await expect.poll(async () => (await input(page)).some((one) => one.includes("\x1b[<"))).toBe(true);
  // The mode comes on while a button is down.
  await freezes(page);
  const before = await input(page);
  await page.mouse.move(x + 30, y + 30, { steps: 5 });
  await page.mouse.up();
  await page.mouse.click(x, y);
  await page.mouse.click(x, y, { button: "right" });
  await page.mouse.wheel(0, 200);
  expect(await input(page)).toEqual(before);
  await expect(picture(page)).toBeVisible();
  await page.keyboard.press(TOGGLE);
  await expect(picture(page)).toBeHidden();
  await page.mouse.click(x, y);
  await expect.poll(async () => (await input(page)).length).toBeGreaterThan(before.length);
});

test("WTERM-10: a toast waits for the mode to end, an announcement and the lost-connection bar show at once", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "ready");
  await tell(page, [toast(1)]);
  await expect(page.locator("#toast")).toBeVisible();
  await freezes(page);
  // The one that showed is in the picture, and shows again later.
  await expect(page.locator("#toast")).toBeHidden();
  await expect(picture(page)).toContainText("Other one");
  expect((await answers(page)).at(-1)).toBe("toast_blocked 1");
  await tell(page, [{ type: "toast", toast: null }, toast(2, { kind: "announcement", session: null, text: "Paired a browser" })]);
  await expect(page.locator("#toast")).toBeVisible();
  const lies = await page.evaluate(() => {
    const { left, top, width, height } = (document.getElementById("toast") as HTMLElement).getBoundingClientRect();
    return document.elementFromPoint(left + width / 3, top + height / 2)?.closest("#toast, #picture")?.id;
  });
  expect(lies).toBe("toast");
  await expect(picture(page)).not.toContainText("Paired a browser");
  await tell(page, [toast(3)]);
  await expect(page.locator("#toast")).toBeHidden();
  expect((await answers(page)).slice(-2)).toEqual(["toast_shown 2", "toast_blocked 3"]);
  // Attention still arrives, in the page's title.
  await tell(page, [{ type: "monitor", starting: null, discovery_error: null, attention: 2 }]);
  await expect(page).toHaveTitle("🔗 climon2 (2)");
  await expect(picture(page)).toBeVisible();

  await tell(page, [{ type: "toast", toast: null }]);
  const before = (await reports(page)).length;
  await page.keyboard.press(TOGGLE);
  await expect(picture(page)).toBeHidden();
  // The page has room again, and says so.
  expect((await reports(page)).length).toBeGreaterThan(before);

  await freezes(page);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await expect(picture(page)).toBeVisible();
  const over = await page.evaluate(() => {
    const { left, top, width, height } = (document.getElementById("lost-retry") as HTMLElement).getBoundingClientRect();
    return document.elementFromPoint(left + width / 2, top + height / 2)?.id;
  });
  expect(over).toBe("lost-retry");
  // What the picture has can still be copied.
  await page.keyboard.press(COPY);
  await expect.poll(async () => (await written(page)).length).toBe(1);
});

test("WTERM-10: with the header hidden a notice says that the mode is on", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "ready");
  await tell(page, [{ ...PREFERENCES, drawers_hidden: true }]);
  await expect(page.locator("#header")).toBeHidden();
  await freezes(page);
  await expect(notice(page)).toHaveText("Snapshot: select text to copy, or type to go on");
  await expect(picture(page)).toContainText("ready");
  await page.keyboard.press(TOGGLE);
  await expect(notice(page)).toBeHidden();
});

test("WTERM-10: outside the mode Copy selection copies what is selected in the session, and with nothing selected it cannot run @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "one \x1b[8msecret\x1b[0m two\r\nnext");
  await tell(page, [KEYS]);
  const entry = page.locator('[id="command-selection.copy"]');
  const finds = async () => {
    await page.keyboard.press("Control+p");
    await field(page).fill("Copy selection");
    await expect(entry).toBeVisible();
  };
  await finds();
  await expect(entry).toHaveAttribute("aria-disabled", "true");
  await expect(entry).toContainText("No text selected");
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();

  const box = (await page.locator("#terminal .xterm-screen").boundingBox()) as { x: number; y: number; width: number; height: number };
  const [cell, line] = [box.width / 60, box.height / 10];
  // From the second cell: the edge of the sidebar lies over half of the first.
  const drags = async () => {
    await page.mouse.move(box.x + 6, box.y + line / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + 4 * cell - 1, box.y + 1.5 * line, { steps: 5 });
    await page.mouse.up();
  };
  await drags();
  await finds();
  await expect(entry).toHaveAttribute("aria-disabled", "false");
  await page.keyboard.press("Enter");
  await expect(said(page)).toHaveText("Copied 18 characters");
  expect(await written(page)).toEqual(["ne        two\nnext"]);
  // The copy ended the selection.
  await page.keyboard.press(COPY);
  await finds();
  await expect(entry).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");

  // The program writes where the user selected, while the palette is open.
  await drags();
  await finds();
  await expect(entry).toHaveAttribute("aria-disabled", "false");
  await page.evaluate(() => gives("\x1b[Hnot what was selected"));
  await shows(page, clocks, "not what was selected");
  await expect(entry).toContainText("No text selected");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  await page.keyboard.press(COPY);
  expect(await writes(page)).toHaveLength(1);
  expect(await input(page)).toEqual([]);
});

test("WTERM-10: a browser that refuses the copy says so and leaves the text selected, and one with no clipboard function cannot run it", async ({ page, web, clocks, context }) => {
  await page.setViewportSize(WIDE);
  await keepsWrites(page, "refuses");
  await given(page, web, "ready");
  await tell(page, [sessions(ROWS), LIVE]);
  await shows(page, clocks, "ready");
  await terminal(page).focus();
  await freezes(page);
  await marks(page, "ready");
  await page.keyboard.press(COPY);
  await expect(said(page)).toHaveText("The browser did not allow the copy");
  expect(await page.evaluate(() => String(document.getSelection()))).toBe("ready");

  const other = await context.newPage();
  await keepsWrites(other, "none");
  await given(other, web, "ready");
  await terminal(other).focus();
  await freezes(other);
  await other.keyboard.press("Control+p");
  await field(other).fill("Copy selection");
  await expect(other.locator('[id="command-selection.copy"]')).toContainText("This browser has no clipboard function");
});

test("WTERM-10: the browser's own copy of the picture gives the same text, and its menu stays the browser's", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "first row\r\nsecond row");
  await freezes(page);
  await marks(page, "row", "second");
  const [copied, kept] = await page.evaluate(() => {
    const clipboardData = new DataTransfer();
    const at = document.getElementById("picture") as HTMLElement;
    at.dispatchEvent(new ClipboardEvent("copy", { clipboardData, bubbles: true, cancelable: true }));
    return [clipboardData.getData("text/plain"), at.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }))];
  });
  expect([copied, kept]).toEqual(["row\nsecond", true]);
  await expect(picture(page)).toBeVisible();
});

test("WTERM-10: on a phone the strip says it, the sheet's palette copies, and a key of the key row ends the mode", async ({ page, web, clocks }) => {
  const touch = await Touch.on(page);
  await page.setViewportSize(PHONE);
  await keepsWrites(page);
  await given(page, web, "ready");
  await tell(page, [{ ...PREFERENCES, key_row: ["Esc", "web.settings"] }, sessions(ROWS), LIVE]);
  await shows(page, clocks, "ready");
  await touch.primary(true);
  const chooses = async (name: string) => {
    await page.locator("#strip-sessions").click();
    await page.getByRole("tab", { name: "Commands" }).click();
    await field(page).fill(name);
    await page.locator("#palette-rows").getByRole("option", { name }).first().click();
  };
  await chooses("Toggle snapshot mode");
  await expect(picture(page)).toBeVisible();
  await expect(page.locator("#strip-items .control")).toHaveText("Snapshot");
  await chooses("Copy selection");
  await expect.poll(async () => (await written(page)).join()).toContain("ready");
  await expect(picture(page)).toBeVisible();
  const escape = page.locator('#key-row [data-key="Esc"]');
  const { x, y } = await inRow(escape);
  expect(await page.evaluate(([x, y]) => document.elementFromPoint(x, y)?.textContent, [x, y])).toBe(await escape.textContent());
  await escape.click();
  await expect(picture(page)).toBeHidden();
  await expect.poll(() => input(page)).toEqual(["input \x1b"]);
});

test("#2386: in the mode the menu button of a touch device opens the sessions, and nothing beside it is pressed @all", async ({ page, web, clocks }) => {
  await device(page);
  await given(page, web, "ready");
  await tell(page, [{ ...PREFERENCES, key_row: ["Esc", "web.settings"] }, sessions(ROWS), LIVE]);
  await shows(page, clocks, "ready");
  const wide = page.viewportSize() as { width: number; height: number };
  for (const [size, menu, beside] of [
    [wide, "#header-sessions", "#header-items .label"],
    [PHONE, "#strip-sessions", "#strip-keyboard"],
  ] as const) {
    await page.setViewportSize(size);
    await expect(page.locator(menu)).toBeVisible();
    await expect(page.locator(beside)).toBeVisible();
    // What a finger finds at the middle of each.
    const found = (part: string) =>
      page.locator(part).evaluate((one) => {
        const { x, y, width, height } = one.getBoundingClientRect();
        return one.contains(document.elementFromPoint(x + width / 2, y + height / 2));
      });
    expect([await found(menu), await found(beside)], menu).toEqual([true, true]);
    await runs(page, "Toggle snapshot mode");
    await expect(picture(page)).toBeVisible();
    expect([await found(menu), await found(beside)], menu).toEqual([true, false]);
    await page.locator(menu).click();
    await expect(page.locator("#list")).toBeVisible();
    // The open list has the page to itself.
    expect(await found(menu), menu).toBe(false);
    await page.locator("#close-list").click();
    await runs(page, "Toggle snapshot mode");
    await expect(picture(page)).toBeHidden();
    expect([await found(menu), await found(beside)], menu).toEqual([true, true]);
  }
});

test("WTERM-10: with a real session the program runs on unseen, needs attention, and gets the key that ends the mode @all", async ({ page, web, clocks, used }) => {
  used.sessionText("kept in the picture");
  await keepsWrites(page);
  const program = await shown(page, web, clocks, used);
  await program.writes("\x1b[?1004h\r\nkept in the picture");
  await shows(page, clocks, "kept in the picture");
  const hears = (end: string) => expect.poll(async () => (await program.got()).endsWith(end)).toBe(true);
  await hears("\x1b[I");
  await runs(page, "Toggle snapshot mode");
  await expect(picture(page)).toContainText("kept in the picture");
  // The session is not viewed: its program hears that, and its attention stays.
  await hears("\x1b[O");
  await program.writes("\r\nwritten later\x1b]7501;state=idle\x1b\\");
  await shows(page, clocks, "written later");
  await expect(page.locator("#sessions button").filter({ hasText: program.title })).toContainText("Needs attention");
  await expect(picture(page)).not.toContainText("written later");
  await runs(page, "Copy selection");
  await expect.poll(async () => (await written(page)).join()).toContain("kept in the picture");
  await page.keyboard.press("x");
  await expect(picture(page)).toBeHidden();
  await expect.poll(async () => (await program.got()).replaceAll(/\x1b\[[IO]/g, "")).toBe("x");
  await expect(page.locator("#sessions button").filter({ hasText: program.title })).not.toContainText("Needs attention");
});
