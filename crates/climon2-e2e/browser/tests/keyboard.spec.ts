// Where the keyboard is, and that it reaches everything (#1425): WACC-02 and
// WACC-03 at the Page layer. The page is fed three sessions, or given one
// directly where what is typed into it matters. What the keyboard does in a
// panel is in panels.spec.ts, and in each panel's own file.
import type { Page } from "@playwright/test";
import { ROWS, drawer, field, inSidebar, result, saves, selection, stands as shows, stores, terminal } from "../annotations";
import { keepsWrites } from "../clipboard";
import { shows as draws } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { pastes } from "../input-method";
import { PHONE, Touch } from "../phone";
import { resizeWindow } from "../room";
import type { WebMonitor } from "../web-monitor";

const PREFIX = "Control+5";
const LINE = "Keys go to the panel · Esc returns to the session";
const line = (page: Page) => page.getByText(LINE);

/** Focus next area, or Focus previous area, by its key. */
async function crosses(page: Page, key: "Tab" | "Shift+Tab"): Promise<void> {
  await page.keyboard.press(PREFIX);
  await page.keyboard.press(key);
}

/** The control that has the keyboard: its ID, the session of its row, or nothing where none has it. */
function at(page: Page): Promise<string> {
  return page.evaluate(() => {
    const { id, dataset, className } = document.activeElement as HTMLElement;
    return dataset.session ?? (className.includes("xterm") ? "the session" : id);
  });
}

/** Whether the control that has the keyboard is drawn with a ring, or as a row in the colour of the highlight. */
function marked(page: Page): Promise<boolean> {
  return page.evaluate(() => {
    const { outlineStyle, outlineWidth } = getComputedStyle(document.activeElement as HTMLElement);
    return outlineStyle !== "none" && Number.parseFloat(outlineWidth) >= 2;
  });
}

/** Presses `key` until the keyboard is where it was first, and returns each control on the way. Each is marked, and so is that it is not the session. */
async function walks(page: Page, key: "Tab" | "Shift+Tab"): Promise<string[]> {
  const been = [await at(page)];
  for (;;) {
    await page.keyboard.press(key);
    const now = await at(page);
    expect(await marked(page), now).toBe(true);
    await expect(line(page)).toBeVisible();
    if (now === been[0]) {
      return been;
    }
    been.push(now);
    expect(been.length, been.join(" ")).toBeLessThan(60);
  }
}

/** What a click can be made on beside the session: each button that shows and can be pressed, but the rows of the sidebar, which are one stop, and a toast, which is none. */
function buttons(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    [...document.querySelectorAll<HTMLButtonElement>("#view button")]
      .filter((one) => one.getClientRects().length > 0 && !one.disabled && !one.closest("#sessions, #toast"))
      .map(({ id }) => id),
  );
}

/** The page has the preferences `rest`, and shows `alpha` among three sessions with the keyboard in it. */
async function stands(page: Page, web: WebMonitor, rest: object = {}): Promise<void> {
  await fed(page, web, [{ ...PREFERENCES, ...rest }, sessions(ROWS), selection("alpha")]);
  await expect(page.locator("#load-screen")).toBeHidden();
  await terminal(page).focus();
}

for (const [name, chosen] of Object.entries({
  expanded: {},
  collapsed: { sidebar: "collapsed" },
  closed: { sidebar: "closed" },
  "hidden with all drawers": { sidebar: "collapsed", drawers_hidden: true },
})) {
  test(`WACC-03: the keyboard leaves the session for the expanded sidebar and goes round the areas, with the sidebar ${name} @all`, async ({ page, web }) => {
    await stands(page, web, chosen);
    await expect(line(page)).toBeHidden();
    for (const key of ["Tab", "Shift+Tab"] as const) {
      await tell(page, [{ ...PREFERENCES, ...chosen }]);
      await crosses(page, key);
      await expect(inSidebar(page, "alpha")).toBeFocused();
      await expect(page.locator("#sidebar")).not.toHaveClass(/collapsed/);
      await expect(drawer(page)).toBeVisible();
      await expect(line(page)).toBeVisible();
      // The collapse is forgotten, and so is that the drawers were hidden.
      const saved = Object.fromEntries((await asked(page, "preference_set")).map(({ name, value }) => [name, value]));
      expect({ ...chosen, ...saved }).toMatchObject(name === "expanded" ? {} : { sidebar: "expanded" });
      expect({ drawers_hidden: false, ...chosen, ...saved }).toMatchObject({ drawers_hidden: false });
      await crosses(page, "Shift+Tab");
      await expect(terminal(page)).toBeFocused();
      await expect(drawer(page)).toBeHidden();
      await expect(line(page)).toBeHidden();
    }
    await crosses(page, "Tab");
    await crosses(page, "Tab");
    expect(await at(page)).toBe("commands");
    await expect(line(page)).toBeVisible();
    await crosses(page, "Tab");
    await expect(field(page, "Name")).toBeFocused();
    await crosses(page, "Shift+Tab");
    expect(await at(page)).toBe("commands");
    await crosses(page, "Shift+Tab");
    await expect(inSidebar(page, "alpha")).toBeFocused();
    await crosses(page, "Tab");
    await crosses(page, "Tab");
    await crosses(page, "Tab");
    await expect(terminal(page)).toBeFocused();
    await expect(drawer(page)).toBeHidden();
  });
}

test("WACC-03: every key goes to the session while it has the keyboard, and none while the page around it has @all", async ({ page, web, clocks }) => {
  await keepsWrites(page);
  await given(page, web, "ready");
  await draws(page, clocks, "ready");
  await tell(page, [sessions([row("1", { annotate: null })])]);
  await terminal(page).focus();
  const typed = ["Tab", "Shift+Tab", "Escape", "Enter", "a"];
  for (const key of typed) {
    await page.keyboard.press(key);
  }
  const before = ["input \t", "input \x1b[Z", "input \x1b", "input \r", "input a"];
  await expect.poll(() => input(page)).toEqual(before);
  await expect(terminal(page)).toBeFocused();

  // Of each place that Tab comes to, nothing typed or pasted reaches the session.
  await crosses(page, "Tab");
  const all = await walks(page, "Tab");
  for (const _ of all) {
    await page.keyboard.press("x");
    await page.keyboard.press("ArrowLeft");
    await pastes(page, "pasted");
    await page.keyboard.press(PREFIX);
    await page.keyboard.press("q");
    await page.keyboard.press("Tab");
  }
  expect(await input(page)).toEqual(before);
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  await page.keyboard.press("b");
  await expect.poll(() => input(page)).toEqual([...before, "input b"]);
});

test("WACC-02 and WACC-03: Tab reaches every control of the wide layout and wraps, the lists one stop each, and never enters the session @all", async ({ page, web }, info) => {
  await stands(page, web);
  await crosses(page, "Tab");
  await page.screenshot({ path: info.outputPath("wide.png") });
  const all = await walks(page, "Tab");
  // The sidebar's row, its edge, the header, the drawer, and round to the top of the sidebar.
  expect([all[0], all[1], all.at(-1), all.at(-2)]).toEqual(["alpha", "edge", "collapse", "open-list"]);
  expect(all).not.toContain("the session");
  expect(all.filter((one) => ROWS.some((row) => (row as { session: string }).session === one))).toEqual(["alpha"]);
  expect(all).toEqual(expect.arrayContaining([...(await buttons(page)), "annotations-edge", "annotations-name", "annotations-colour", "annotations-note"]));
  expect(await walks(page, "Shift+Tab")).toEqual([all[0], ...all.slice(1).reverse()]);
  // The arrow keys go from row to row, and Tab goes on from the one they came to.
  await page.keyboard.press("ArrowDown");
  await expect(inSidebar(page, "beta")).toBeFocused();
  await page.keyboard.press("Tab");
  expect(await at(page)).toBe("edge");
  await page.keyboard.press("Shift+Tab");
  await expect(inSidebar(page, "alpha")).toBeFocused();

  // Its circles are one stop too, and each says which session it is.
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Enter");
  await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
  expect(await at(page)).toBe("collapse");
  await page.keyboard.press("Tab");
  await expect(inSidebar(page, "alpha")).toBeFocused();
  await expect(inSidebar(page, "alpha")).toHaveAccessibleName(/name alpha.*Idle/s);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  expect((await asked(page, "session_select")).at(-1)).toMatchObject({ session: "beta" });
  await expect(terminal(page)).toBeFocused();
});

test("WACC-03: Escape goes back to the session from every control @all", async ({ page, web }) => {
  await stands(page, web);
  await crosses(page, "Tab");
  const all = await walks(page, "Tab");
  await page.keyboard.press("Escape");
  for (const stops of all.keys()) {
    await crosses(page, "Tab");
    for (let stop = 0; stop < stops; stop += 1) {
      await page.keyboard.press("Tab");
    }
    expect(await at(page)).toBe(all[stops]);
    await page.keyboard.press("Escape");
    await expect(terminal(page), all[stops]).toBeFocused();
    await expect(drawer(page), all[stops]).toBeHidden();
    await expect(line(page)).toBeHidden();
  }
});

test("WACC-03: a click on a button, or on nothing, leaves the keyboard where it is, and one on the session brings it back @all", async ({ page, web }) => {
  await stands(page, web);
  const clicks = async () => {
    await page.locator("#larger-font").click();
    await page.locator("#collapse").click();
    await page.locator("#collapse").click();
    // Beside every control: the sidebar's name and what is under its rows, and the header.
    await page.locator("#sidebar .heading .name").click();
    await page.locator("#sessions").click({ position: { x: 100, y: 400 } });
    await page.locator("#header").click({ position: { x: 3, y: 3 } });
  };
  await clicks();
  await expect(terminal(page)).toBeFocused();
  await crosses(page, "Tab");
  await clicks();
  await expect(inSidebar(page, "alpha")).toBeFocused();
  await crosses(page, "Tab");
  await clicks();
  expect(await at(page)).toBe("commands");
  await page.locator("#terminal").click({ position: { x: 200, y: 100 } });
  await expect(terminal(page)).toBeFocused();
  await expect(drawer(page)).toBeHidden();
});

test("WACC-03: the drawer that opened as the keyboard left saves and goes with it, and one that the user opened stays @all", async ({ page, web }) => {
  await shows(page, web);
  const edits = async (text: string) => {
    for (const _ of ["the sidebar", "the header", "the drawer"]) {
      await crosses(page, "Tab");
    }
    await expect(field(page, "Name")).toBeFocused();
    await page.keyboard.press("End");
    await page.keyboard.type(text);
  };
  await edits("x");
  await crosses(page, "Tab");
  await expect(terminal(page)).toBeFocused();
  expect(await saves(page)).toMatchObject([{ session: "alpha", name: "name alphax" }]);
  // It goes once that is stored.
  await expect(drawer(page)).toBeVisible();
  await stores(page);
  await expect(drawer(page)).toBeHidden();
  // One that could not be saved keeps the text, and the drawer.
  await edits("y");
  await page.keyboard.press("Tab");
  await crosses(page, "Tab");
  await expect(terminal(page)).toBeFocused();
  const [last] = (await saves(page)).slice(-1);
  await tell(page, [result(last.id, { code: "unavailable", text: "Not connected" })]);
  await expect(field(page, "Name")).toHaveValue("name alphaxy");
  await expect(drawer(page)).toBeVisible();
  // It is as one that the user opened: the keyboard comes and goes, and it stays.
  await crosses(page, "Tab");
  await page.keyboard.press("Escape");
  await expect(terminal(page)).toBeFocused();
  await expect(drawer(page)).toBeVisible();
});

test("WACC-02: the sidebar's edge moves by the arrow keys, and its width is saved as a drag's is @all", async ({ page, web }) => {
  await stands(page, web);
  await crosses(page, "Tab");
  await page.keyboard.press("Tab");
  const edge = page.getByRole("separator", { name: "Width of the sidebar" });
  await expect(edge).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowLeft");
  await expect(edge).toHaveAttribute("aria-valuenow", "266");
  expect((await page.locator("#sidebar").boundingBox())?.width).toBe(266);
  expect((await asked(page, "preference_set")).filter(({ name }) => name === "sidebar_width").map(({ value }) => value)).toEqual([266, 282, 266]);
  await expect(edge).toBeFocused();
});

test("WACC-02: what a pointer does in the wide layout, the keyboard does from the header and the sidebar @all", async ({ page, web }) => {
  await stands(page, web);
  /** Has the control `id` pressed, which Tab reaches from the sidebar. */
  const presses = async (id: string) => {
    await crosses(page, "Tab");
    while ((await at(page)) !== id) {
      await page.keyboard.press("Tab");
    }
    await page.keyboard.press("Enter");
  };
  for (const [button, panel] of [
    ["open-list", "#list"],
    ["commands", "#palette-search"],
    ["compose", "#compose-panel"],
    ["copy", "#copy-panel"],
    ["keys", "#keys-search"],
    ["settings", "#settings-panel"],
  ]) {
    await presses(button);
    await expect(page.locator(panel), button).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator(panel), button).toBeHidden();
    // The button has the keyboard again, and one more Escape leads to the session.
    expect(await at(page)).toBe(button);
    await page.keyboard.press("Escape");
    await expect(terminal(page)).toBeFocused();
  }
  await presses("larger-font");
  expect((await asked(page, "preference_set")).at(-1)).toMatchObject({ name: "font_size_wide", value: 14 });
  await page.keyboard.press("Escape");
  // The label of the header, the links slot, and a drawer that closes and comes back.
  await page.keyboard.press("Control+e");
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+l");
  await expect(page.locator("#links-panel")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+o");
  await expect(page.locator("#show-drawers")).toBeVisible();
  await crosses(page, "Shift+Tab");
  await expect(page.locator("#show-drawers")).toBeHidden();
  // Delete is the row's.
  await page.keyboard.press("Delete");
  await expect(page.locator("#delete-panel")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(inSidebar(page, "alpha")).toBeFocused();
  await page.keyboard.press("Escape");
  // The take control screen has a button.
  await tell(page, [{ ...selection("alpha", "placeholder", "not_controlling"), message: "Elsewhere" }]);
  await presses("take-control-button");
  expect(await asked(page, "session_take_control")).toMatchObject([{ session: "alpha" }]);
});

test("WACC-02 and WACC-03: the phone layout has the same rules @all", async ({ page, web }, info) => {
  await resizeWindow(page, PHONE.width, PHONE.height);
  await stands(page, web);
  for (const key of ["Tab", "Shift+Tab"] as const) {
    await crosses(page, key);
    expect(await at(page)).toBe("strip-sessions");
    await expect(line(page)).toBeVisible();
    // Nothing opened over the session.
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(terminal(page)).toBeFocused();
    await expect(line(page)).toBeHidden();
  }
  await crosses(page, "Tab");
  await page.screenshot({ path: info.outputPath("phone.png") });
  expect(await walks(page, "Tab")).toEqual(await buttons(page));
  await page.keyboard.press("Enter");
  await expect(page.locator("#list")).toBeVisible();
  // The button beside a row, which opens its annotations.
  await page.locator("#search").focus();
  for (let stops = 0; !(await page.evaluate(() => document.activeElement?.matches(".more"))); stops += 1) {
    expect(stops).toBeLessThan(20);
    await page.keyboard.press("Tab");
  }
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Annotations" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  expect(await at(page)).toBe("strip-sessions");
  await crosses(page, "Tab");
  await expect(terminal(page)).toBeFocused();
  // What a swipe along the strip does, a tap on its label and one on its links.
  await page.keyboard.press("Alt+ArrowDown");
  expect(await asked(page, "session_select")).toMatchObject([{ session: "beta" }]);
  await page.keyboard.press("Control+e");
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+l");
  await expect(page.locator("#links-panel")).toBeVisible();
});

test("WACC-03: on a touch device with a keyboard the strip and the key row are the areas, and a keyboard that rests is not said to be elsewhere", async ({ page, web }) => {
  await resizeWindow(page, PHONE.width, PHONE.height);
  await stands(page, web, { key_row: ["Esc", "web.settings"] });
  const touch = await Touch.on(page);
  await touch.primary(true);
  await terminal(page).focus();
  await crosses(page, "Tab");
  expect(await at(page)).toBe("strip-sessions");
  await expect(line(page)).toBeVisible();
  await crosses(page, "Tab");
  expect(await page.evaluate(() => (document.activeElement as HTMLElement).dataset.key)).toBe("Esc");
  await expect(line(page)).toBeHidden();
  await crosses(page, "Tab");
  await expect(terminal(page)).toBeFocused();
  await crosses(page, "Tab");
  const all = new Set<string>();
  for (let presses = 0; presses < 12; presses += 1) {
    await page.keyboard.press("Tab");
    all.add(await at(page));
  }
  expect([...all].sort()).toEqual((await buttons(page)).sort());
  // Tapped, the keyboard button gives it to the session.
  await page.locator("#strip-keyboard").click();
  await expect(terminal(page)).toBeFocused();
});
