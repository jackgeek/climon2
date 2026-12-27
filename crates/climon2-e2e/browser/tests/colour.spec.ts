// WANN-07 at the Page layer (#1405): the colour picker of the annotations
// drawer. Every expectation is written from that row, from resolutions #1138
// (items 19 to 22) and #1139 (item 35), and where they are silent from what a
// TUI monitor does (ANN-03).
//
// One test has real sessions. The others feed the page what a web monitor
// would tell it, so that an answer comes, late or as a failure, when the test
// says so.
import type { Page } from "@playwright/test";
import { FAILED, ROWS, colour, drawer, error, field, heading, inSidebar, leavesWindow, picker, result, revert, saves, selection, stands, swatch, terminal } from "../annotations";
import { choose, drawing, shows } from "../drawn";
import { sessions, tell } from "../fed";
import { type Clocks, expect, test } from "../harness";
import { signedIn } from "../pairing";
import { Touch, middle } from "../phone";
import { shown } from "../shown";

const FIRST = ["none", "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
const SECOND = FIRST.slice(1).map((name) => `bright ${name}`);

/** Opens the drawer on the picker, by its key. */
async function opens(page: Page): Promise<void> {
  await page.keyboard.press("Control+u");
  await expect(picker(page)).toBeFocused();
}

/** The picker is on the choice `name`: it alone is chosen, and is named in words. */
async function isOn(page: Page, name: string): Promise<void> {
  await expect(colour(page)).toHaveText(name);
  await expect(picker(page).getByRole("option", { selected: true })).toHaveAccessibleName(name);
  const id = await swatch(page, name).getAttribute("id");
  await expect(picker(page)).toHaveAttribute("aria-activedescendant", id as string);
}

/** The colours that were asked for, in order, all of `alpha`. */
async function colours(page: Page): Promise<unknown[]> {
  const all = await saves(page);
  for (const save of all) {
    expect(save).toEqual({ id: expect.any(Number), session: "alpha", colour: save.colour });
  }
  return all.map(({ colour }) => colour);
}

/** Answers the last save, with `failed` or as saved. */
async function answers(page: Page, failed: object | null = null): Promise<void> {
  await tell(page, [result((await saves(page)).at(-1)?.id, failed)]);
}

/** The row of `alpha` says `colour`. */
const says = (page: Page, colour: string | null) => tell(page, [{ type: "sessions", rows: [{ ...ROWS[0], colour }], gone: [], complete: true }]);

test("WANN-07: none and the sixteen colours are in two rows, each named in words @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  const all = picker(page).getByRole("option");
  await expect(all).toHaveCount(17);
  const places = new Map<string, { x: number; y: number }>();
  for (const name of [...FIRST, ...SECOND]) {
    const box = await swatch(page, name).boundingBox();
    // A finger can hit it.
    expect(Math.min(box?.width ?? 0, box?.height ?? 0), name).toBeGreaterThanOrEqual(24);
    places.set(name, { x: box?.x ?? 0, y: box?.y ?? 0 });
  }
  const at = (name: string) => places.get(name) as { x: number; y: number };
  for (const row of [FIRST, SECOND]) {
    expect(new Set(row.map((name) => at(name).y)).size).toBe(1);
    expect(row.map((name) => at(name).x)).toEqual(row.map((name) => at(name).x).sort((one, other) => one - other));
  }
  expect(at("bright red").y).toBeGreaterThan(at("red").y);
  for (const name of FIRST.slice(1)) {
    expect(at(`bright ${name}`).x).toBe(at(name).x);
  }
  // Each of the sixteen is drawn in a colour of its own.
  const drawn = await all.evaluateAll((all) => all.slice(1).map((one) => getComputedStyle(one).backgroundColor));
  expect(new Set(drawn).size).toBe(16);
  await isOn(page, "none");
});

test("WANN-07: at the drawer's least height all of the picker is in it, also beside a message @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  const edge = page.getByRole("separator", { name: "Height of the annotations" });
  await edge.focus();
  for (let step = 0; step < 10; step += 1) {
    await page.keyboard.press("ArrowDown");
  }
  await opens(page);
  await page.keyboard.press("ArrowRight");
  await answers(page, FAILED);
  await expect(error(page)).toBeVisible();
  const [outer, inner, says] = [await drawer(page).boundingBox(), await picker(page).boundingBox(), await error(page).boundingBox()];
  expect(outer?.height).toBe(180);
  for (const box of [inner, says]) {
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual((outer?.y ?? 0) + 180);
  }
});

test("WANN-07: a click chooses a colour, which is saved at once and shows, also in another web view @all", async ({ page, context, web, clocks, used }) => {
  const program = await shown(page, web, clocks, used);
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  const until = (what: string, on: Page, clocks: Clocks, name: string) =>
    drawing(clocks, what, async () => (await colour(on).textContent()) === name || undefined);
  await choose(other, "Fixture");
  await shows(other, clocks, "ready");
  await other.locator("#terminal textarea").focus();
  await opens(other);
  await page.bringToFront();
  await terminal(page).focus();
  await opens(page);
  await swatch(page, "bright blue").click();
  await isOn(page, "bright blue");
  await expect(picker(page)).toBeFocused();
  await other.bringToFront();
  await until("the colour in the other web view", other, clocks, "bright blue");
  // The heading and the row have the stored colour.
  await expect(heading(other)).toHaveCSS("color", "rgb(140, 200, 255)");
  // The keys go on from there, and the last one is what both have.
  await page.bringToFront();
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowUp");
  await isOn(page, "yellow");
  await other.bringToFront();
  await until("the last colour in the other web view", other, clocks, "yellow");
  await expect(inSidebar(other, program.session)).toBeVisible();
  // It is stored.
  await other.reload();
  await signedIn(other);
  await shows(other, clocks, "ready");
  await other.locator("#terminal textarea").focus();
  await opens(other);
  await isOn(other, "yellow");
});

test("WANN-07: the arrow keys go along both rows and between a colour and its bright form, and Enter and Tab move on @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  const chosen: unknown[] = [];
  for (const [key, name] of [
    ["ArrowUp", "none"],
    ["ArrowDown", "none"],
    ["ArrowLeft", "white"],
    ["ArrowRight", "none"],
    ["ArrowRight", "black"],
    ["ArrowDown", "bright black"],
    ["ArrowLeft", "bright white"],
    ["ArrowRight", "bright black"],
    ["ArrowUp", "black"],
    ["ArrowUp", "bright black"],
  ]) {
    const before = (await colours(page)).length;
    await page.keyboard.press(key);
    await isOn(page, name);
    if ((await colours(page)).length > before) {
      chosen.push(name);
      await answers(page);
    }
  }
  const tokens = ["white", null, "black", "bright-black", "bright-white", "bright-black", "black", "bright-black"];
  expect(await colours(page)).toEqual(tokens);
  expect(chosen).toEqual(tokens.map((token) => token?.replace("-", " ") ?? "none"));
  // Neither sends anything, nor does any other key.
  await page.keyboard.press("x");
  await page.keyboard.press("Enter");
  await expect(field(page, "Note")).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(picker(page)).toBeFocused();
  await page.keyboard.press("Shift+Tab");
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(picker(page)).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(field(page, "Note")).toBeFocused();
  expect(await colours(page)).toEqual(tokens);
  // Every command runs from the picker too.
  await opens(page);
  await page.keyboard.press("Control+p");
  await expect(page.getByRole("combobox", { name: "Type a command" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(picker(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
  await expect(terminal(page)).toBeFocused();
});

test("WANN-07: of a held arrow key one colour is sent at a time, and then only the latest @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  const plain = await heading(page).evaluate((heading) => getComputedStyle(heading).color);
  for (let held = 0; held < 5; held += 1) {
    await page.keyboard.down("ArrowRight");
  }
  await page.keyboard.up("ArrowRight");
  await isOn(page, "blue");
  expect(await colours(page)).toEqual(["black"]);
  // Nothing is shown before it is stored but in the picker.
  await expect(heading(page)).toHaveCSS("color", plain);
  await answers(page);
  expect(await colours(page)).toEqual(["black", "blue"]);
  await says(page, "black");
  await isOn(page, "blue");
  // A drawer that is closed or goes to another session waits for the one that waits.
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Alt+ArrowDown");
  await tell(page, [selection("beta")]);
  await expect(page.locator("#label")).toHaveText("name beta • title beta");
  await answers(page);
  expect(await colours(page)).toEqual(["black", "blue", "magenta"]);
  await expect(heading(page)).toHaveText("name alpha • title alpha");
  await answers(page);
  await expect(heading(page)).toHaveText("name beta • title beta");
  await isOn(page, "none");
  await expect(picker(page)).toBeFocused();
});

test("WANN-07: a colour that is not saved puts the picker back, says why, and holds up neither a switch nor closing @all", async ({ page, web }) => {
  await stands(page, web);
  await says(page, "red");
  await opens(page);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await isOn(page, "yellow");
  await answers(page, FAILED);
  await isOn(page, "red");
  await expect(error(page)).toHaveText("Colour not saved: Not connected");
  await expect(picker(page)).toBeFocused();
  expect(await colours(page)).toEqual(["green"]);
  // The next choice goes on from the stored one.
  await page.keyboard.press("ArrowLeft");
  await isOn(page, "black");
  await expect(error(page)).toBeHidden();
  // The drawer goes with the selection, and the user is told whose it was.
  await page.keyboard.press("Alt+ArrowDown");
  await tell(page, [selection("beta")]);
  await answers(page, FAILED);
  await expect(heading(page)).toHaveText("name beta • title beta");
  await expect(error(page)).toBeHidden();
  await expect(page.locator("#said")).toHaveText("Colour of name alpha • title alpha not saved: Not connected");
  // With nothing unsaved it closes at once, without a warning.
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
});

test("WANN-07: a colour changed elsewhere shows at once with no message, and is what Revert restores @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await says(page, "cyan");
  await isOn(page, "cyan");
  await expect(error(page)).toBeHidden();
  await expect(revert(page)).toHaveCount(0);
  await answers(page);
  // The choice that waited is dropped.
  await isOn(page, "cyan");
  expect(await colours(page)).toEqual(["black"]);
  await page.keyboard.press("ArrowRight");
  await answers(page);
  await page.keyboard.press("Control+r");
  await isOn(page, "cyan");
  expect(await colours(page)).toEqual(["black", "white", "cyan"]);
});

test("WANN-07: Revert restores the colour from when the picker got the keyboard, and saves it, by its key and its button @all", async ({ page, web }) => {
  await stands(page, web);
  await says(page, "red");
  await field(page, "Name").waitFor({ state: "hidden" });
  await page.keyboard.press("Control+e");
  await expect(revert(page)).toHaveCount(0);
  // A press on a swatch brings the keyboard first.
  await swatch(page, "blue").click();
  await expect(picker(page)).toBeFocused();
  await expect(revert(page)).toHaveCount(1);
  await revert(page).click();
  await expect(picker(page)).toBeFocused();
  await isOn(page, "red");
  // It waits for its turn, as every choice does.
  expect(await colours(page)).toEqual(["blue"]);
  await answers(page);
  await answers(page);
  expect(await colours(page)).toEqual(["blue", "red"]);
  await expect(revert(page)).toHaveCount(0);
  // The window that comes back with the keyboard is no new start.
  await page.keyboard.press("ArrowRight");
  await answers(page);
  await leavesWindow(page);
  await picker(page).evaluate((picker) => picker.dispatchEvent(new FocusEvent("focus")));
  await page.keyboard.press("Control+r");
  await answers(page);
  await isOn(page, "red");
  // Another place of the page is.
  await page.keyboard.press("ArrowRight");
  await answers(page);
  await page.keyboard.press("Tab");
  await expect(revert(page)).toHaveCount(0);
  await page.keyboard.press("Shift+Tab");
  await expect(revert(page)).toHaveCount(0);
  await page.keyboard.press("Control+r");
  expect(await colours(page)).toEqual(["blue", "red", "green", "red", "green"]);
});

test("WANN-07: while the connection is lost no colour can be chosen, and the drawer closes @all", async ({ page, web }) => {
  await stands(page, web);
  await opens(page);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await swatch(page, "red").click();
  await isOn(page, "none");
  expect(await colours(page)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
});

test("WANN-07: on a row that is not selected the drawer sets that row's colour, and closes when the keyboard leaves it @all", async ({ page, web }) => {
  await stands(page, web);
  await page.keyboard.press("Control+s");
  await page.keyboard.press("ArrowDown");
  await opens(page);
  await expect(heading(page)).toHaveText("name beta • title beta");
  await page.keyboard.press("ArrowRight");
  expect(await saves(page)).toMatchObject([{ session: "beta", colour: "black" }]);
  await terminal(page).focus();
  await expect(drawer(page)).toBeVisible();
  await answers(page);
  await tell(page, [sessions(ROWS)]);
  await expect(drawer(page)).toBeHidden();
});

test("WANN-07: a tap chooses a colour", async ({ page, web }) => {
  await stands(page, web);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await field(page, "Name").waitFor({ state: "hidden" });
  await terminal(page).focus();
  await opens(page);
  await touch.taps(await middle(page, "#annotations-colour-bright-green"));
  await isOn(page, "bright green");
  expect(await colours(page)).toEqual(["bright-green"]);
});
