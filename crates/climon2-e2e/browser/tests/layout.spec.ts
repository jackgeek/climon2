// The wide layout (#1341). The programs, their sessions and the web monitor
// are real where a session is resized or typed into. Where the page must
// show every status, colour and text, or be looked at in hundreds of widths,
// the test feeds it.
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { FRAME, choose, shows } from "../drawn";
import { PREFERENCES, fed, feed, row, sessions } from "../fed";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { Program } from "../program";
import { keepsSize, long, resizesOnce } from "../resizing";
import { resizeWindow } from "../room";
import { shown } from "../shown";
import { contents, waitFor } from "../web-monitor";

/** The place of `selector` on the page. */
async function box(page: Page, selector: string) {
  const found = await page.locator(selector).boundingBox();
  return found as NonNullable<typeof found>;
}

/**
 * The session `title` in the sidebar. Its status is in its name too: a real
 * session is Running, and Idle once it was quiet for a while.
 */
function session(page: Page, title: string) {
  return page.locator("#sessions").getByRole("button", { name: new RegExp(`^${title} `) });
}

/** Whether the keyboard is in what `selector` names. */
function holdsKeyboard(page: Page, selector: string): Promise<boolean> {
  return page.evaluate(
    (selector) => document.querySelector(selector)?.contains(document.activeElement) === true,
    selector,
  );
}

test("WUI-02: the sidebar collapses, expands and is dragged, and the session is resized once each time @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  const sidebar = page.locator("#sidebar");
  const once = (act: () => Promise<void>) => resizesOnce(page, clocks, frames, act);
  const same = (act: () => Promise<void>) => keepsSize(page, clocks, frames, act);
  expect((await box(page, "#sidebar")).width).toBe(250);

  // Collapsed, it has a circle for each session. A click on the button
  // leaves the keyboard in the session.
  await once(() => page.getByRole("button", { name: "Collapse sessions" }).click());
  await page.keyboard.type("a");
  await program.gets("a");
  const circles = page.locator("#sessions button");
  await expect(circles).toHaveCount(2);
  for (const title of ["Fixture", "Other"]) {
    await expect(session(page, title)).toHaveAttribute("title", new RegExp(`^${title}\n(Running|Idle)$`));
    await expect(session(page, title)).toHaveAttribute("data-letter", /^[RI]$/);
    await expect(session(page, title)).toHaveCSS("border-radius", "50%");
    expect(await session(page, title).boundingBox()).toMatchObject({ width: 28, height: 28 });
  }
  await session(page, "Other").click();
  await shows(page, clocks, "other");
  await page.keyboard.type("b");
  await other.gets("b");
  await session(page, "Fixture").click();
  await shows(page, clocks, "ready");

  await once(() => page.getByRole("button", { name: "Expand sessions" }).click());
  expect((await box(page, "#sidebar")).width).toBe(250);

  // Dragged, it follows the mouse. While the user holds the edge the
  // session keeps its size, however long they stop.
  await once(async () => {
    await page.mouse.move(250, 300);
    await page.mouse.down();
    const sizes = frames.sizes.length;
    for (const to of [280, 340, 400]) {
      await page.mouse.move(to, 310);
      expect((await box(page, "#sidebar")).width).toBe(to);
      await long(page, clocks);
    }
    expect(frames.sizes.length).toBe(sizes);
    await page.mouse.up();
  });
  // The width is saved, for this web view and every other.
  await waitFor("the width to be saved", async () =>
    (await contents(join(web.home, "web-preferences.toml")))?.includes("sidebar_width = 400")
      ? true
      : undefined,
  );

  // Open sessions drawer: into it, then collapsed, then expanded, and never closed.
  await page.keyboard.type("c");
  await program.gets("ac");
  await same(() => page.keyboard.press("Control+s"));
  await expect(page.locator('#sessions [aria-current="true"]')).toBeFocused();
  expect(frames.presence).toBe("glanced");
  await page.keyboard.type("x");
  await same(() => page.keyboard.press("Escape"));
  expect(frames.presence).toBe("viewed");
  await page.keyboard.type("d");
  await program.gets("acd");
  // Pressed with the keyboard in it, it shrinks the sidebar to its circles, and the session has the keyboard.
  await page.keyboard.press("Control+s");
  await once(() => page.keyboard.press("Control+s"));
  await expect(sidebar).toHaveClass(/collapsed/);
  await expect(sidebar).toBeVisible();
  await page.keyboard.type("e");
  await program.gets("acde");
  await once(() => page.keyboard.press("Control+s"));
  await expect(sidebar).not.toHaveClass(/collapsed/);
  await expect(page.locator('#sessions [aria-current="true"]')).toBeFocused();
  // Its edge moves by the keyboard too.
  await once(() => page.keyboard.press("-"));
  expect((await box(page, "#sidebar")).width).toBe(384);

  // Among its circles the command widens it too, and the keyboard stays in it.
  await once(() => page.getByRole("button", { name: "Collapse sessions" }).click());
  await page.locator('#sessions [aria-current="true"]').focus();
  await once(() => page.keyboard.press("Control+s"));
  await expect(sidebar).not.toHaveClass(/collapsed/);
  await expect(page.locator('#sessions [aria-current="true"]')).toBeFocused();
  await page.keyboard.press("Escape");
  await page.keyboard.type("f");
  await program.gets("acdef");
  await program.writes("\r\n");
  await program.writesSize();
  await shows(page, clocks, `SIZE ${frames.latest.rows} ${frames.latest.columns}`);
});

test("WUI-02: the large list covers the session, and hiding all drawers leaves a way back @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  const list = page.getByRole("dialog", { name: "Sessions" });
  const once = (act: () => Promise<void>) => resizesOnce(page, clocks, frames, act);
  const same = (act: () => Promise<void>) => keepsSize(page, clocks, frames, act);

  await same(() => page.keyboard.press("Control+g"));
  // It is the sidebar grown wide. The scrim covers what it leaves of the page.
  expect(await list.boundingBox()).toEqual({ x: 0, y: 0, width: 900, height: 720 });
  expect(await page.locator("#scrim").boundingBox()).toEqual({ x: 0, y: 0, width: 1280, height: 720 });
  expect(frames.presence).toBe("covered");
  await expect(page.getByRole("combobox", { name: "Search sessions" })).toBeFocused();
  // No other command acts under it, and nothing typed reaches the session.
  await same(async () => {
    await page.keyboard.press("Control+s");
    await page.keyboard.press("Control+o");
    await page.keyboard.type("x");
  });
  await expect(list).toBeVisible();
  await same(() => page.keyboard.press("Escape"));
  await expect(list).toBeHidden();
  expect(frames.presence).toBe("viewed");
  await page.keyboard.type("a");
  await program.gets("a");
  await same(() => page.getByRole("button", { name: "Sessions list" }).click());
  await same(() => page.getByRole("button", { name: "Close", exact: true }).click());
  await page.keyboard.type("b");
  await program.gets("ab");

  // A choice in it, by the keyboard alone, switches and closes it.
  await page.keyboard.press("Control+g");
  await list.getByRole("option", { name: /^Other / }).focus();
  await page.keyboard.press("Enter");
  await expect(list).toBeHidden();
  await shows(page, clocks, "other");
  await page.keyboard.type("c");
  await other.gets("c");
  await choose(page, "Fixture");
  await shows(page, clocks, "ready");

  // Everything hidden, the session has the page but for the way back.
  const back = page.getByRole("button", { name: "Show drawers" });
  await once(() => page.getByRole("button", { name: "Collapse sessions" }).click());
  await once(() => page.keyboard.press("Control+o"));
  await expect(page.locator("#sidebar")).toBeHidden();
  await expect(page.locator("#header")).toBeHidden();
  expect(await box(page, "#terminal")).toEqual({ x: 14, y: 0, width: 1266, height: 720 });
  expect(await back.boundingBox()).toEqual({ x: 0, y: 0, width: 14, height: 720 });
  await once(() => back.click());
  await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
  await expect(page.locator("#header")).toBeVisible();
  await page.keyboard.type("d");
  await program.gets("abd");
  // By the keyboard alone, and by a command that opens a drawer.
  await once(() => page.keyboard.press("Control+o"));
  await back.focus();
  await once(() => page.keyboard.press("Enter"));
  await page.keyboard.type("e");
  await program.gets("abde");
  await once(() => page.keyboard.press("Control+o"));
  await once(() => page.keyboard.press("Control+s"));
  expect(await holdsKeyboard(page, "#sidebar")).toBe(true);
  await expect(page.locator("#sidebar")).not.toHaveClass(/collapsed/);
  // Hidden with the keyboard in the sidebar, the session gets it, and the
  // sessions list brings nothing back, as in the terminal monitor.
  await once(() => page.keyboard.press("Control+o"));
  await page.keyboard.type("f");
  await program.gets("abdef");
  await same(() => page.keyboard.press("Control+g"));
  await expect(list).toBeVisible();
  expect(await list.boundingBox()).toEqual({ x: 0, y: 0, width: 900, height: 720 });
  expect(await box(page, "#terminal")).toEqual({ x: 14, y: 0, width: 1266, height: 720 });
  await expect(page.locator("#header")).toBeHidden();
  await same(() => page.keyboard.press("Escape"));
  await expect(page.locator("#sidebar")).toBeHidden();
  await expect(page.locator("#header")).toBeHidden();
  await page.keyboard.type("g");
  await program.gets("abdefg");
  await other.gets("c");
});

test("WUI-02: a sidebar that was closed before opens expanded, by its button and by Open sessions drawer @all", async ({ page, web }) => {
  const closed = { ...PREFERENCES, sidebar: "closed" };
  const list = sessions([row("1", { title: "vim" })]);
  const live = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
  for (const by of [
    () => page.getByRole("button", { name: "Show sessions" }).click(),
    () => page.keyboard.press("Control+s"),
  ]) {
    await fed(page, web, [closed, list, live]);
    await expect(page.locator("#load-screen")).toBeHidden();
    await expect(page.locator("#sidebar")).toBeHidden();
    await by();
    await expect(page.locator("#sidebar")).toBeVisible();
    await expect(page.locator("#sidebar")).not.toHaveClass(/collapsed/);
  }
});

/** Statuses and colours of rows, with the fill and the letter's colour of their circles. */
const CIRCLES = [
  ["Needs attention", "N", "yellow", "rgb(229, 192, 123)", "rgb(0, 0, 0)"],
  ["Failed (exit 3)", "F", "bright-red", "rgb(255, 139, 148)", "rgb(0, 0, 0)"],
  ["Link lost", "L", "black", "rgb(0, 0, 0)", "rgb(255, 255, 255)"],
  ["Idle", "I", null, "rgb(92, 99, 112)", "rgb(255, 255, 255)"],
];

test("WUI-02: a circle has its session's colour and its status's letter @all", async ({ page, web }) => {
  const rows = CIRCLES.map(([status, letter, colour], at) =>
    row(`${at}`, { name: `s${at}`, title: "vim", status, letter, colour, order: at }),
  );
  await fed(page, web, [{ ...PREFERENCES, sidebar: "collapsed" }, sessions(rows)]);
  for (const [at, [status, letter, , fill, ink]] of CIRCLES.entries()) {
    const circle = page.getByRole("button", { name: `s${at} • vim ${status}`, exact: true });
    await expect(circle).toHaveAttribute("title", `s${at} • vim\n${status}`);
    await expect(circle).toHaveAttribute("data-letter", letter as string);
    await expect(circle).toHaveCSS("background-color", fill as string);
    await expect(circle).toHaveCSS("color", ink as string);
    // The name and the status in words have no room beside it.
    await expect(circle.locator("bdi").first()).toBeHidden();
  }
});

/** Where the parts of the header are, and the heights of the band's headings. */
function band(page: Page) {
  return page.evaluate(() => {
    const place = (selector: string) =>
      (document.querySelector(selector) as HTMLElement).getBoundingClientRect();
    const [items, links, toolbar] = ["#header .items", "#links", "#toolbar"].map(place);
    return {
      // What stands under the items is on the second row.
      folded: [links, toolbar].map(({ top }) => top >= items.bottom),
      inside: toolbar.right <= innerWidth && links.right <= toolbar.left,
      heights: ["#header", "#sidebar .heading"].map((part) => place(part).height),
    };
  });
}

test("WUI-03: the links slot and the buttons fold together, once, and the headings grow with them @all", async ({ page, web, clocks }) => {
  const selection = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
  const chosen = { ...selection, message: null, older_omitted: false };
  const listed = (rest: object) => sessions([row("1", { title: "vim", ...rest })]);
  // The slot holds a mark for this machine and one for a relay, and names where the session comes from.
  const relays = { type: "relays", rows: [{ relay: "aa".repeat(32), name: "yak", down: false }], notice: false };
  await fed(page, web, [PREFERENCES, relays, listed({}), chosen]);
  await expect(page.locator("#links")).toBeVisible();

  const [least, most] = [860, 1200];
  const down = Array.from({ length: most - least + 1 }, (_, at) => most - at);
  const seen = new Map<number, boolean>();
  for (const width of [...down, ...[...down].reverse()]) {
    await resizeWindow(page, width, 600);
    const now = await band(page);
    const [folded] = now.folded;
    // Both parts at once, in sight, with every heading as high as the header.
    expect(now, `${width}`).toEqual({
      folded: [folded, folded],
      inside: true,
      heights: folded ? [103, 103] : [52, 52],
    });
    // It is as folded on the way back, and stays so with time.
    expect(seen.get(width) ?? folded, `${width}`).toBe(folded);
    if (!seen.has(width)) {
      await clocks.advance(FRAME);
      expect(await band(page), `${width}`).toEqual(now);
    }
    seen.set(width, folded);
  }
  const states = down.map((width) => seen.get(width));
  expect([states[0], states[states.length - 1]]).toEqual([false, true]);
  // One width at which it folds, and none at which it unfolds again.
  expect(states.filter((folded, at) => at > 0 && folded !== states[at - 1])).toEqual([true]);

  // No text of a session folds it, just before it would fold.
  const edge = down[states.indexOf(true) - 1];
  await resizeWindow(page, edge, 600);
  await feed(page, [
    PREFERENCES,
    relays,
    listed({ name: "n".repeat(200), status: "Awaiting resources" }),
    { ...chosen, message: "m".repeat(200) },
  ]);
  await expect(page.locator("#links")).toBeVisible();
  expect(await band(page)).toMatchObject({ folded: [false, false], heights: [52, 52] });

  // The heading of the large list grows too.
  for (const [width, height] of [
    [edge, 52],
    [edge - 1, 103],
  ]) {
    await resizeWindow(page, width, 600);
    await page.keyboard.press("Control+g");
    expect((await box(page, "#list .heading")).height).toBe(height);
    await page.keyboard.press("Escape");
  }
});
