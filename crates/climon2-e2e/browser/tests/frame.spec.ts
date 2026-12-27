// WUI-02 at the Page layer (#2511): the frame round the session in the
// session's colour, in the wide layout alone. Every expectation is written
// from that ticket: 8 pixels on each side, the colours that a label and a row
// have, written here by hand, and nothing seen of it without a colour.
//
// The columns and rows inside it are those of a real session. Elsewhere a
// test feeds the page what a web monitor would tell it.
import type { Page } from "@playwright/test";
import { FAILED, picker, result, saves, swatch } from "../annotations";
import { letter, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { enters } from "../full-screen";
import { given, input } from "../given";
import { type Clocks, expect, test } from "../harness";
import { PHONE } from "../phone";
import { FRAMED, REST, inFrame, resizeWindow } from "../room";
import { shown } from "../shown";
import { freezes, picture } from "../snapshot-mode";
import type { WebMonitor } from "../web-monitor";

const WIDE = { width: 1280, height: 800 };
const CLEAR = "rgba(0, 0, 0, 0)";
const RED = "rgb(224, 108, 117)";
const GREY = "rgb(161, 161, 161)";
/** The colour of the edge of a row for each colour that a session can have. The two blacks are drawn as a grey that is seen on black. */
const COLOURS: [string | null, string][] = [
  ["black", "rgb(150, 157, 171)"],
  ["red", RED],
  ["green", "rgb(152, 195, 121)"],
  ["yellow", "rgb(229, 192, 123)"],
  ["blue", "rgb(97, 175, 239)"],
  ["magenta", "rgb(198, 120, 221)"],
  ["cyan", "rgb(86, 182, 194)"],
  ["white", "rgb(171, 178, 191)"],
  ["bright-black", "rgb(150, 157, 171)"],
  ["bright-red", "rgb(255, 139, 148)"],
  ["bright-green", "rgb(181, 232, 144)"],
  ["bright-yellow", "rgb(255, 217, 138)"],
  ["bright-blue", "rgb(140, 200, 255)"],
  ["bright-magenta", "rgb(226, 160, 245)"],
  ["bright-cyan", "rgb(127, 219, 230)"],
  ["bright-white", "rgb(255, 255, 255)"],
  [null, CLEAR],
];

const LIVE = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
/** The session 1 in `colour`, beside one in green and one with no colour. */
const listed = (colour: string | null) =>
  sessions([row("1", { title: "Fixture", name: "api", colour }), row("2", { title: "green one", name: "green", colour: "green" }), row("3", { title: "plain one", name: "plain" })]);

/** The frame of `page` as it is drawn: how wide each side is, and the one colour of all four. */
async function frame(page: Page): Promise<{ widths: string[]; colour: string }> {
  const { widths, colours } = await page.locator("#terminal").evaluate((terminal) => {
    const style = getComputedStyle(terminal);
    const sides = ["top", "right", "bottom", "left"];
    const all = (what: string) => sides.map((side) => style.getPropertyValue(`border-${side}-${what}`));
    return { widths: all("width"), colours: [...new Set(all("color")), ...new Set(all("style"))] };
  });
  expect(colours.slice(1)).toEqual(["solid"]);
  return { widths, colour: colours[0] };
}

/** The wide layout's frame in `colour`. */
const framed = (colour: string) => ({ widths: Array(4).fill(`${FRAMED}px`), colour });
const NONE = { widths: Array(4).fill("0px") };

/** Where `selector` is on the page. */
async function box(page: Page, selector: string) {
  return (await page.locator(selector).boundingBox()) as { x: number; y: number; width: number; height: number };
}

/** Has `page` show the session 1 in `colour`, which wrote `output`. */
async function stands(page: Page, web: WebMonitor, clocks: Clocks, colour: string | null, output = "ready", size = WIDE): Promise<void> {
  await page.setViewportSize(size);
  await given(page, web, output);
  await tell(page, [listed(colour), LIVE]);
  await shows(page, clocks, output.split("\r\n").at(-1) as string);
  await page.locator("#terminal textarea").focus();
}

test("WUI-02: in the wide layout a frame of 8 pixels in the session's colour is round it, and no change of colour changes a size @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, null);
  await page.clock.runFor(REST);
  const room = async () => [await box(page, "#terminal"), await box(page, "#terminal .xterm"), await box(page, "#terminal .xterm-screen")];
  const before = { room: await room(), reports: (await asked(page, "report")).length };
  for (const [colour, drawn] of COLOURS) {
    // No time passes on the page's clock: it is there at once.
    await tell(page, [listed(colour)]);
    expect(await frame(page), `${colour}`).toEqual(framed(drawn));
    if (colour) {
      // The label has it, and so has the edge of the row.
      await expect(page.locator("#header-items .label")).toHaveCSS("color", drawn);
      expect(await page.locator('#sessions [data-session="1"]').evaluate((one) => getComputedStyle(one).boxShadow), colour).toContain(drawn);
    }
    expect(await room(), `${colour}`).toEqual(before.room);
  }
  await page.clock.runFor(10 * REST);
  expect((await asked(page, "report")).length).toBe(before.reports);

  // Another session has its own, and none selected has none.
  await tell(page, [listed("red"), { ...LIVE, session: "2" }]);
  expect(await frame(page)).toEqual(framed("rgb(152, 195, 121)"));
  await tell(page, [{ ...LIVE, session: "3" }]);
  expect(await frame(page)).toEqual(framed(CLEAR));
  await tell(page, [LIVE]);
  expect(await frame(page)).toEqual(framed(RED));
  await tell(page, [{ ...LIVE, session: null, view: "none", control: null }]);
  expect(await frame(page)).toEqual(framed(CLEAR));
  expect((await room())[0]).toEqual(before.room[0]);
});

test("WUI-02: a colour that the user chooses shows round the session at once @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red");
  await page.keyboard.press("Control+u");
  await expect(picker(page)).toBeFocused();
  await swatch(page, "blue").click();
  const [{ id }] = await saves(page);
  await tell(page, [result(id), listed("blue")]);
  expect(await frame(page)).toEqual(framed("rgb(97, 175, 239)"));
  // The line of the drawer under it has the same.
  await expect(page.locator("#annotations-drawer")).toHaveCSS("border-top-color", "rgb(97, 175, 239)");
  await swatch(page, "none").click();
  const last = (await saves(page)).at(-1) as { id: number };
  await tell(page, [result(last.id, FAILED)]);
  expect(await frame(page)).toEqual(framed("rgb(97, 175, 239)"));
});

test("WUI-02: the phone layout has no frame, and the band of its strip has the colour @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red", "ready", PHONE);
  expect(await frame(page)).toMatchObject(NONE);
  expect(await box(page, "#terminal")).toMatchObject({ x: 0, y: 0, width: PHONE.width });
  expect(await inFrame(page)).toEqual(await box(page, "#terminal"));
  expect(await page.locator("#strip").evaluate((strip) => getComputedStyle(strip, "::after").backgroundColor)).toBe(RED);
  // It comes and goes with the layout.
  await resizeWindow(page, WIDE.width, WIDE.height);
  expect(await frame(page)).toEqual(framed(RED));
  await resizeWindow(page, PHONE.width, PHONE.height);
  expect(await frame(page)).toMatchObject(NONE);
});

test("WUI-02: the columns and rows that the page reports fit inside the frame @all", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  await page.setViewportSize(WIDE);
  await shown(page, web, clocks, used);
  const [whole, room] = [await box(page, "#terminal"), await inFrame(page)];
  expect(room).toEqual({ x: whole.x + 8, y: whole.y + 8, width: whole.width - 16, height: whole.height - 16 });
  const wide = await letter(page);
  const high = (await page.locator("#terminal .xterm-rows > div").first().boundingBox())?.height as number;
  // xterm.js keeps 14 pixels for its scroll bar.
  expect(frames.latest).toMatchObject({ columns: Math.floor((room.width - 14) / wide), rows: Math.floor(room.height / high) });
  const screen = await box(page, "#terminal .xterm-screen");
  expect([screen.x, screen.y]).toEqual([room.x, room.y]);
  expect(screen.x + screen.width).toBeLessThanOrEqual(room.x + room.width);
  expect(screen.y + screen.height).toBeLessThanOrEqual(room.y + room.height);
});

test("WUI-02: while the connection is lost the frame is grey, and the session keeps its colours @all", async ({ page, web, clocks }) => {
  for (const contrast of [false, true]) {
    for (const [colour, before, after] of [["red", RED, GREY], [null, CLEAR, CLEAR]] as const) {
      await stands(page, web, clocks, colour, "ready");
      await tell(page, [{ ...PREFERENCES, minimum_contrast: contrast }]);
      await page.evaluate(() => gives("\r\n\x1b[32mleaf\x1b[0m"));
      await shows(page, clocks, "leaf");
      const ink = () => page.locator("#terminal .xterm-rows span", { hasText: "leaf" }).evaluate((one) => getComputedStyle(one).color);
      const [room, leaf] = [await box(page, "#terminal"), await ink()];
      expect(await frame(page)).toEqual(framed(before));
      await page.evaluate(() => ends());
      await expect(page.locator("#lost")).toBeVisible();
      expect(await frame(page), `${colour}`).toEqual(framed(after));
      expect(await box(page, "#terminal")).toEqual(room);
      expect(await ink()).toBe(leaf);
      for (const part of ["#terminal", "#view"]) {
        await expect(page.locator(part)).toHaveCSS("filter", "none");
      }
    }
  }
});

test("WUI-02: the frame stays with a collapsed sidebar, with all drawers hidden and in full screen @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red");
  await page.getByRole("button", { name: "Collapse sessions" }).click();
  expect(await frame(page)).toEqual(framed(RED));
  await page.keyboard.press("Control+o");
  await expect(page.locator("#header")).toBeHidden();
  expect(await frame(page)).toEqual(framed(RED));
  expect(await box(page, "#terminal")).toEqual({ x: 24, y: 0, width: WIDE.width - 24, height: WIDE.height });
  await page.keyboard.press("Control+o");
  await enters(page, () => page.locator("#full-screen").click());
  expect(await frame(page)).toEqual(framed(RED));
});

test("WUI-02: a click on the frame leaves the keyboard in the session @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red");
  const { x, y, width, height } = await box(page, "#terminal");
  // Beside the edge of the sidebar, which lies over the outer half of the left side.
  for (const [left, top] of [[x + 6, y + 100], [x + 100, y + 3], [x + width - 3, y + 100], [x + 100, y + height - 3]]) {
    await page.mouse.click(left, top);
    await expect(page.locator("#terminal textarea")).toBeFocused();
    await page.keyboard.type("k");
  }
  await expect.poll(async () => (await input(page)).filter((one) => one === "input k").length).toBe(4);
});

test("WUI-02: what stands in place of the session, and what is said over it, lies inside the frame @all", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red", Array.from({ length: 40 }, (_, at) => `row ${at}`).join("\r\n"));
  const room = await inFrame(page);
  const bottom = room.y + room.height;
  const at = async (selector: string) => {
    await expect(page.locator(selector)).toBeVisible();
    return box(page, selector);
  };
  // What the page says is 12 pixels from the last row's room, and the way back to the newest output 8.
  await page.evaluate(() => {
    (document.getElementById("said") as HTMLElement).textContent = "said";
  });
  const said = await at("#said");
  expect(said.y + said.height).toBeCloseTo(bottom - 12, 0);
  await page.evaluate(() => {
    (document.getElementById("said") as HTMLElement).textContent = "";
  });
  await page.mouse.move(room.x + 100, room.y + 50);
  await page.mouse.wheel(0, -200);
  await clocks.advance(REST);
  const back = await at("#history");
  expect(back.y + back.height).toBeCloseTo(bottom - 8, 0);
  await page.locator('#sessions [data-session="1"]').focus();
  const away = await at("#away");
  expect(away.y + away.height).toBeCloseTo(bottom - 48, 0);
  expect(away.y + away.height).toBeLessThanOrEqual(back.y);
  await page.keyboard.press("Escape");

  const covers: [string, object][] = [
    ["#take-control", { view: "placeholder", control: "not_controlling", message: "Shown elsewhere" }],
    ["#too-large", { view: "too_large", control: null, message: "This session's screen is too large to show here" }],
    ["#vacant", { view: "empty", control: null, message: "Starting" }],
  ];
  for (const [selector, rest] of covers) {
    await tell(page, [{ ...LIVE, ...rest }]);
    expect(await at(selector), selector).toEqual(room);
    expect(await frame(page), selector).toEqual(framed(RED));
  }
  // The banner of a history is at its top.
  await tell(page, [{ ...LIVE, view: "history", control: "history", message: "Disconnected" }]);
  expect(await at("#banner")).toMatchObject({ x: room.x, y: room.y, width: room.width });
});

test("WUI-02: the picture of Snapshot mode has the frame where the page had it, and no text that the frame cut", async ({ page, web, clocks }) => {
  await stands(page, web, clocks, "red", "first row");
  // A window in which the frame's side lies over the last characters of a row, whose session has no new size yet.
  const line = "0123456789".repeat(6);
  await page.evaluate((line) => gives(`\r\n${line}`), line);
  await shows(page, clocks, line);
  const wide = await letter(page);
  const { x } = await inFrame(page);
  await resizeWindow(page, Math.round(x + 57.5 * wide + FRAMED), WIDE.height);
  const right = await page.locator("#terminal").evaluate((terminal) => terminal.getBoundingClientRect().left + terminal.clientLeft + terminal.clientWidth);
  const seen = Math.floor((right - x + 1) / wide);
  const [before, at] = [await box(page, "#terminal"), await page.locator("#terminal .xterm-rows > div").first().boundingBox()];
  await freezes(page);
  const [copy, first] = await picture(page).evaluate((picture) => {
    const all = [...picture.querySelectorAll<HTMLElement>("div")];
    const framed = all.find((one) => one.style.borderLeftWidth === "8px") as HTMLElement;
    const { left, top, width, height } = framed.getBoundingClientRect();
    const { left: x, top: y } = (picture.querySelector("[data-row]") as HTMLElement).getBoundingClientRect();
    return [{ x: left, y: top, width, height, colour: framed.style.borderLeftColor }, { x, y }];
  });
  expect(copy).toEqual({ ...before, colour: RED });
  expect(first).toEqual({ x: at?.x, y: at?.y });
  await expect(picture(page).locator("[data-row]").nth(1)).toHaveText(line.slice(0, seen));
});
