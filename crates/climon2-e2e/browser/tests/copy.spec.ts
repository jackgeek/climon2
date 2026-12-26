// WTERM-08 and WLOSS-03 at the Page layer (#1380): the copy panel. Every
// expectation is written from those two rows, from resolutions #1137, #1139
// (items LK31 and LK37) and #1143 (W5), and from the prototype that #1139
// names, whose words the panel has.
//
// Programs, sessions and pairings are real where the session's own text is
// copied. The test feeds the page where it must know the moment at which
// the page is told something, or what the web monitor refuses. The simulated
// finger is Chromium's alone: no real phone has a part in it. That a page
// which is emptied keeps nothing of a snapshot is emptied.spec.ts's.
import type { Page } from "@playwright/test";
import { connected, cut, waits, watched } from "../attempts";
import { box, copies, copyPanel, grid, keepsCopies, opensCopy, push, snaps, text } from "../copying";
import { FRAME, shows } from "../drawn";
import { PREFERENCES, asked, tell } from "../fed";
import { given } from "../given";
import { expect, test } from "../harness";
import { PHONE, Touch, middle } from "../phone";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

const WIDE = { width: 1280, height: 800 };
const LIVE = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
const says = (page: Page) => page.locator("#copy-says");
const marked = (page: Page) => page.locator("#copy-marked");

/** Opens the page of `web` with a live session on a socket of the test's, and its copy panel on `rows`. */
async function open(page: Page, web: WebMonitor, rows: string[], older = false): Promise<void> {
  await keepsCopies(page);
  await given(page, web, "live session");
  await opensCopy(page);
  await snaps(page, rows, older);
}

/** Where the cell of `row` and `column`, from 0, is on `page` while the panel shows its cells. */
async function at(page: Page, row: number, column: number): Promise<{ x: number; y: number }> {
  const all = await page.locator("#copy-cells").boundingBox();
  const wide = await page.locator("#copy-cells").evaluate((all) => {
    const probe = document.createElement("div");
    probe.style.cssText = "position: absolute; width: 100ch";
    all.append(probe);
    const { width } = probe.getBoundingClientRect();
    probe.remove();
    return width / 100;
  });
  return { x: (all?.x ?? 0) + (column + 0.5) * wide, y: (all?.y ?? 0) + (row + 0.5) * 20 };
}

/** How far the text or the cells of the panel are from their end, in pixels. */
const left = (page: Page, id: string) =>
  page.locator(id).evaluate((one) => Math.round(one.scrollHeight - one.clientHeight - one.scrollTop));

test("WTERM-08: the panel holds the screen and history, opened at the end, and copies what is selected or all of it @all", async ({ page, web, clocks, used }, info) => {
  await keepsCopies(page);
  await page.setViewportSize(WIDE);
  const program = await shown(page, web, clocks, used);
  const rows = Array.from({ length: 200 }, (_, at) => `│ row ${at + 1} of 日本 │`);
  await program.writes(`\x1b[2J\x1b[H${rows.join("\r\n")}\r\nthe last`);
  await shows(page, clocks, "the last");
  await opensCopy(page);
  await expect(text(page)).toHaveValue(/the last$/);
  await expect(says(page)).toBeEmpty();
  await expect(page.locator("#copy-older")).toBeHidden();
  // Without its decorations, as the preference is until the user changes it.
  const plain = rows.map((row) => row.replaceAll("│", " ").trimEnd());
  expect((await text(page).inputValue()).split("\n").slice(-201)).toEqual([...plain, "the last"]);
  expect(await left(page, "#copy-text")).toBeLessThanOrEqual(1);
  const end = await text(page).evaluate((field: HTMLTextAreaElement) => field.value.length - field.selectionStart);
  expect(end).toBe(0);
  await page.screenshot({ path: info.outputPath("wide.png") });

  // Nothing changes it.
  await page.keyboard.type("no");
  await page.keyboard.press("Backspace");
  await expect(text(page)).toHaveValue(/\nthe last$/);

  // By the keyboard alone: what is selected, and then Tab to Copy.
  for (const _ of "the last") {
    await page.keyboard.press("Shift+ArrowLeft");
  }
  while ((await page.evaluate(() => document.activeElement?.id)) !== "copy-copy") {
    await page.keyboard.press("Tab");
  }
  await page.keyboard.press("Enter");
  await expect(copyPanel(page)).toBeHidden();
  expect(await copies(page)).toEqual(["the last"]);
  await expect(page.locator("#said")).toHaveText("Copied 8 characters");
  await page.keyboard.type("k");
  await program.gets("k");

  // What the program wrote since is there after Refresh.
  await opensCopy(page);
  await expect(text(page)).toHaveValue(/the last$/);
  await box(page, "Strip decorations").uncheck();
  await program.writes("\r\n│ newer │");
  await shows(page, clocks, "│ newer │");
  await expect(text(page)).toHaveValue(/ │\nthe last$/);
  await push(page, "Refresh").click();
  await expect(text(page)).toHaveValue(/the last\n│ newer │$/);
  await push(page, "Copy").click();
  const [all] = await copies(page);
  expect(all.split("\n").slice(-202)).toEqual([...rows, "the last", "│ newer │"]);
  // The choice is a preference, and holds for the next time.
  await opensCopy(page);
  await expect(text(page)).toHaveValue(/│ newer │$/);
  await expect(box(page, "Strip decorations")).not.toBeChecked();
});

test("WTERM-08: a mouse marks a rectangle from corner to corner, and Copy copies its cells without the blanks at the end @all", async ({ page, web }, info) => {
  await page.setViewportSize(WIDE);
  await open(page, web, ["first", "日本 name  │", "ab  size  │", "last one"]);
  await box(page, "Rectangle selection").check();
  await expect(text(page)).toBeHidden();
  await expect(marked(page)).toHaveText("Drag from corner to corner");
  await push(page, "Copy").click();
  await expect(says(page)).toHaveText("There is nothing to copy.");
  expect(await copies(page)).toEqual([]);

  const [from, to] = [await at(page, 2, 10), await at(page, 1, 3)];
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 3 });
  await expect(marked(page)).toHaveText("2 rows × 8 columns");
  await page.mouse.up();
  await page.mouse.move(from.x, from.y);
  await expect(marked(page)).toHaveText("2 rows × 8 columns");
  await expect(says(page)).toBeEmpty();
  // The cells have their decorations only while they are not stripped, and the mark stays.
  await expect(page.locator("#copy-rows")).not.toContainText("│");
  await box(page, "Strip decorations").uncheck();
  await expect(page.locator("#copy-rows")).toContainText("│");
  await expect(marked(page)).toHaveText("2 rows × 8 columns");
  await box(page, "Strip decorations").check();
  // The mark lies over the cells that it is of.
  const mark = await page.locator("#copy-mark").boundingBox();
  expect(Math.abs((mark?.x ?? 0) + (mark?.width ?? 0) - from.x)).toBeLessThan(8);
  await page.screenshot({ path: info.outputPath("rectangle.png") });
  await push(page, "Copy").click();
  await expect(copyPanel(page)).toBeHidden();
  expect(await copies(page)).toEqual(["  name\n size"]);

  // The next time it opens as lines.
  await opensCopy(page);
  await expect(box(page, "Rectangle selection")).not.toBeChecked();
});

test("WTERM-08: the keyboard marks a rectangle with Shift and the arrow keys, and a long snapshot goes with it @all", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await open(page, web, Array.from({ length: 5000 }, (_, at) => `row ${at + 1} ${"wide ".repeat(60)}`));
  await box(page, "Rectangle selection").check();
  await grid(page).focus();
  expect(await left(page, "#copy-grid")).toBeLessThanOrEqual(1);
  // Only what is in sight is in the document.
  expect(await page.locator("#copy-rows > div").count()).toBeLessThan(60);
  for (const key of ["ArrowUp", "ArrowUp", "ArrowRight", "ArrowRight", "ArrowRight", "ArrowRight"]) {
    await page.keyboard.press(key);
  }
  for (const key of ["ArrowUp", "ArrowRight", "ArrowRight", "ArrowRight"]) {
    await page.keyboard.press(`Shift+${key}`);
  }
  await expect(marked(page)).toHaveText("2 rows × 4 columns");
  await push(page, "Copy").click();
  expect(await copies(page)).toEqual(["4998\n4999"]);

  await opensCopy(page);
  await snaps(page, Array.from({ length: 5000 }, (_, at) => `row ${at + 1} ${"wide ".repeat(60)}`));
  await box(page, "Rectangle selection").check();
  await grid(page).focus();
  await page.keyboard.press("End");
  const mark = await page.locator("#copy-mark").boundingBox();
  const seen = await grid(page).boundingBox();
  expect(mark?.x).toBeLessThan((seen?.x ?? 0) + (seen?.width ?? 0));
  const before = await page.locator("#copy-grid").evaluate((one) => one.scrollTop);
  await page.keyboard.press("PageUp");
  await page.keyboard.press("PageUp");
  expect(await page.locator("#copy-grid").evaluate((one) => one.scrollTop)).toBeLessThan(before);
  // Tab leaves the cells for the buttons, and Escape closes the panel.
  await page.keyboard.press("Tab");
  await expect(grid(page)).not.toBeFocused();
  await page.keyboard.press("Escape");
  await expect(copyPanel(page)).toBeHidden();
  await expect(page.locator("#terminal textarea")).toBeFocused();
});

test("WTERM-08: on a phone a finger taps two opposite corners, and drawn over the cells it scrolls them", async ({ page, web }, info) => {
  await page.setViewportSize(PHONE);
  await keepsCopies(page);
  await given(page, web, "live session");
  const finger = await Touch.on(page);
  await finger.primary(true);
  await expect(page.locator("#key-copy")).toBeHidden();
  await tell(page, [{ ...PREFERENCES, key_row: ["web.copy"] }]);
  await finger.taps(await middle(page, "#key-copy"));
  await expect(copyPanel(page)).toBeVisible();
  await snaps(page, Array.from({ length: 300 }, (_, at) => `│ ${at + 1} on a phone │`), true);
  await expect(page.locator("#copy-older")).toHaveText("Older history is not shown.");
  expect(await left(page, "#copy-text")).toBeLessThanOrEqual(1);
  // Nothing is typed into it: no on-screen keyboard comes up over it.
  expect(await text(page).evaluate((field: HTMLTextAreaElement) => field.readOnly)).toBe(true);
  await page.screenshot({ path: info.outputPath("phone.png") });

  await finger.taps(await middle(page, "#copy-boxes"));
  await expect(marked(page)).toHaveText("Tap two opposite corners");
  await finger.taps(await at(page, 297, 2));
  await expect(marked(page)).toHaveText("Tap the opposite corner");
  // Drawn over the cells, the finger scrolls and marks nothing.
  const top = await page.locator("#copy-grid").evaluate((one) => one.scrollTop);
  const { x, y } = await middle(page, "#copy-grid");
  await page.locator("#copy-grid").evaluate((one) => {
    one.addEventListener("scrollend", () => one.setAttribute("data-rests", ""), { once: true });
  });
  await finger.draws({ x, y }, { x, y: y + 100 });
  // A tap on cells that still move would only stop them.
  await expect(page.locator("#copy-grid")).toHaveAttribute("data-rests");
  await expect.poll(() => page.locator("#copy-grid").evaluate((one) => one.scrollTop)).toBeLessThan(top);
  await expect(marked(page)).toHaveText("Tap the opposite corner");
  await page.locator("#copy-grid").evaluate((one) => one.scrollTo(0, one.scrollHeight));
  await finger.taps(await at(page, 299, 7));
  await expect(marked(page)).toHaveText("3 rows × 6 columns");
  await page.screenshot({ path: info.outputPath("phone-rectangle.png") });
  for (const button of ["#copy-refresh", "#copy-copy"]) {
    expect((await page.locator(button).boundingBox())?.height).toBeGreaterThanOrEqual(44);
  }
  await finger.taps(await middle(page, "#copy-copy"));
  await expect(copyPanel(page)).toBeHidden();
  expect(await copies(page)).toEqual(["298 on\n299 on\n300 on"]);
});

test("WTERM-08: a snapshot is used once it is whole, one is asked for at a time, and a refusal is told with its reason", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await keepsCopies(page);
  await given(page, web, "live session");
  await opensCopy(page);
  await expect(says(page)).toHaveText("Taking a snapshot…");
  const take = { type: "snapshot_take", id: 1, session: "1" };
  expect(await asked(page, "snapshot_take")).toEqual([take]);
  const part = { type: "part", id: 1, rows: [{ text: "half ", wrapped: true }] };
  await tell(page, [{ ...part, number: 0, last: false }, { ...part, number: 1, last: true }]);
  expect(await asked(page, "part_ack")).toEqual([{ type: "part_ack", id: 1, number: 0 }]);
  await expect(text(page)).toHaveValue("");
  // A press of Refresh asks for nothing meanwhile.
  await push(page, "Refresh").click({ force: true });
  expect(await asked(page, "snapshot_take")).toEqual([take]);
  await tell(page, [{ type: "result", id: 1, error: null, older_omitted: false }]);
  await expect(text(page)).toHaveValue("half half");
  await expect(says(page)).toBeEmpty();

  await push(page, "Refresh").click();
  expect(await asked(page, "snapshot_take")).toEqual([take, { ...take, id: 2 }]);
  await tell(page, [{ type: "result", id: 2, error: { code: "no_room", text: null } }]);
  await expect(says(page)).toHaveText("No snapshot was taken: the web monitor has no memory left for one.");
  // The keyboard is still where it was, and what was there can still be copied.
  await expect(text(page)).toHaveValue("half half");
  await push(page, "Copy").click();
  expect(await copies(page)).toEqual(["half half"]);
});

test("WTERM-08: a copy that the browser refuses is told, and the panel stays @all", async ({ page, web }) => {
  await keepsCopies(page, true);
  await given(page, web, "live session");
  await opensCopy(page);
  await snaps(page, ["one"]);
  await push(page, "Copy").click();
  await expect(says(page)).toHaveText("The browser did not allow the copy. Select the text and copy it with the browser.");
  await expect(text(page)).toHaveValue("one");
});

test("WTERM-08: nothing of a session stays in the panel once the page does not show it", async ({ page, web }) => {
  await open(page, web, ["of the first"]);
  await expect(text(page)).toHaveValue("of the first");
  await tell(page, [{ ...LIVE, view: "placeholder", control: "not_controlling", message: "elsewhere" }]);
  await expect(text(page)).toHaveValue("");
  await expect(says(page)).toHaveText("This page shows no session that can be copied.");
  await expect(push(page, "Refresh")).toHaveAttribute("aria-disabled", "true");
  // Another session that comes in its place is taken anew.
  await tell(page, [{ ...LIVE, session: "2", view: "history" }]);
  expect((await asked(page, "snapshot_take")).at(-1)?.session).toBe("2");
  await snaps(page, ["of the second"]);
  await expect(text(page)).toHaveValue("of the second");
  await push(page, "Close").click();
  await expect(copyPanel(page)).toBeHidden();
  expect(await page.locator("#copy-text").inputValue()).toBe("");
});

test("WLOSS-03: while the connection is lost the snapshot can be copied and none is asked for, and Refresh works again after it", async ({ page, context, web, clocks, used }) => {
  await keepsCopies(page);
  await watched(page);
  await page.setViewportSize(WIDE);
  await shown(page, web, clocks, used);
  await opensCopy(page);
  await expect(text(page)).toHaveValue(/ready$/);
  await context.setOffline(true);
  await cut(page);
  await waits(page);
  await expect(says(page)).toHaveText("Not connected. Refresh works again once connected.");
  await expect(push(page, "Refresh")).toHaveAttribute("aria-disabled", "true");
  await push(page, "Copy").click();
  await expect(copyPanel(page)).toBeHidden();
  expect((await copies(page))[0]).toMatch(/ready$/);

  // Opened meanwhile it holds nothing, until the connection is back.
  await opensCopy(page);
  await expect(text(page)).toHaveValue("");
  await context.setOffline(false);
  // The page connects by itself. The web monitor answers it in a turn of its clock.
  const back = async () => {
    await clocks.advance(FRAME);
    return page.locator("#lost").isHidden();
  };
  await expect.poll(back, { intervals: [10, 50] }).toBe(true);
  await connected(page);
  await expect(text(page)).toHaveValue(/ready$/);
  await expect(says(page)).toBeEmpty();
  await push(page, "Refresh").click();
  await expect(says(page)).toBeEmpty();
  await expect(text(page)).toHaveValue(/ready$/);
});
