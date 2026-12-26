// WUI-08 (#1344): every panel closes the same way in both layouts, and
// nothing of what closes it reaches what is under it. The keyboard's part of
// it is WACC-04's too: a panel takes the keyboard, keeps it and gives it
// back. The one confirmation there is, of a Delete (#1373), lies over the
// panel that it was asked for in.
import type { Page } from "@playwright/test";
import { FRAME, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { does } from "../input-method";
import { CONFIRMATION, PANELS, type Panel, confirms, opens } from "../panels";
import { PHONE, type Point, Touch, middle, takesText } from "../phone";
import { Program } from "../program";
import { resizeWindow } from "../room";
import { seen } from "../scrolling";
import { shown } from "../shown";

const PANEL = "#list";

/** Both layouts, each with a point of the page that the session covers and that no panel does but, in the wide one, Settings. */
const LAYOUTS = [
  { name: "wide", width: 1280, height: 720, outside: { x: 1240, y: 600 } },
  { name: "phone", ...PHONE, outside: { x: 100, y: 60 } },
] as const;
type Layout = (typeof LAYOUTS)[number];

/** A point of the session in `layout` that `panel` does not cover. */
function beside(panel: Panel, { name, outside }: Layout): Point {
  return panel.title && name === "wide" ? { x: 320, y: 600 } : outside;
}

/** The ways to close a panel. */
const WAYS: Record<string, (page: Page, panel: Panel, outside: Point) => Promise<void>> = {
  "its button": (page) => page.getByRole("button", { name: "Close", exact: true }).click(),
  Escape: (page) => page.keyboard.press("Escape"),
  async "a tap outside"(page, { dialog }, outside) {
    await page.mouse.move(outside.x, outside.y);
    await page.mouse.wheel(0, 200);
    await expect(page.locator(dialog)).toBeVisible();
    await page.mouse.click(outside.x, outside.y);
  },
};

/** The keyboard focus of `page`, as the ID of what has it or of the nearest part with one. */
function focus(page: Page): Promise<string | undefined> {
  return page.evaluate(() => document.activeElement?.closest("[id]")?.id);
}

/** A web view that shows the session `alpha` of three. */
function three(...names: string[]): object[] {
  const live = { view: "live", control: "controlling", message: null, older_omitted: false };
  const rows = names.map((title, order) => row(title, { title, order }));
  return [PREFERENCES, sessions(rows), { type: "selection", session: "alpha", ...live }];
}

/** The session of `page` has the keyboard. */
async function sessionHasKeyboard(page: Page): Promise<void> {
  await expect(page.getByRole("textbox", { name: "Terminal input" })).toBeFocused();
}

for (const layout of LAYOUTS) {
  test(`WUI-08: every panel closes by its button, Escape and a tap outside, and the session hears of none of them: ${layout.name} @all`, async ({ page, web, clocks, used }) => {
    const frames = new Frames(page);
    const program = await shown(page, web, clocks, used);
    // The program has the mouse: each press, release and turn of the wheel over the session is told to it.
    await program.writes("\x1b[?1002h\x1b[?1006h mouse");
    await shows(page, clocks, "mouse");
    let typed = "";
    for (const panel of PANELS) {
      for (const [way, closes] of Object.entries(WAYS)) {
        await test.step(`${panel.name} by ${way}`, async () => {
          await opens(page, panel, layout);
          const dialog = page.getByRole("dialog", { name: panel.title ?? panel.name });
          await expect(dialog).toHaveAttribute("aria-modal", "true");
          await expect.poll(() => frames.presence).toBe("covered");
          // One close button, at the top right, and no other that only closes.
          const close = dialog.getByRole("button", { name: /^(close|done|cancel|ok)$/i });
          await expect(close).toHaveCount(1);
          const [around, button] = [await dialog.boundingBox(), await close.boundingBox()];
          if (!around || !button) {
            throw new Error("the panel is not to be seen");
          }
          expect(button.y - around.y).toBeLessThan(20);
          expect(around.x + around.width - (button.x + button.width)).toBeLessThan(20);
          // The page is what it does not cover, and that is under the scrim.
          expect(around.y + around.height).toBeLessThanOrEqual(layout.height);
          await page.screenshot({ path: test.info().outputPath(`${panel.name}.png`) });

          await closes(page, panel, beside(panel, layout));
          await expect(page.locator(panel.dialog)).toBeHidden();
          await expect(page.locator("#scrim")).toBeHidden();
          await sessionHasKeyboard(page);
          await expect.poll(() => frames.presence).toBe("viewed");
          // What is typed next is all that the program ever got.
          await page.keyboard.type("k");
          typed += "k";
          await program.gets(typed);
        });
      }
    }
    // The control: over the session itself the program is told of a press.
    await page.mouse.click(layout.outside.x, layout.outside.y);
    await expect.poll(() => program.got()).toContain("\x1b[<0;");
  });
}

test("WUI-08: a key that is held down closes or opens one panel, and nothing gets the rest of it @all", async ({ page, web, clocks, used }) => {
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  const program = await shown(page, web, clocks, used);
  const list = page.locator(PANEL);
  /** Holds `key` until the keyboard has repeated it three times. */
  const holds = async (key: string) => {
    for (let time = 0; time < 4; time += 1) {
      await page.keyboard.down(key);
    }
    await page.keyboard.up(key);
  };
  await page.keyboard.press("Control+g");
  await holds("Escape");
  await expect(list).toBeHidden();
  await page.keyboard.type("a");
  await program.gets("a");

  // The keyboard's own press of the close button.
  await page.keyboard.press("Control+g");
  await page.locator("#close-list").focus();
  await holds("Enter");
  await expect(list).toBeHidden();
  await page.keyboard.type("b");
  await program.gets("ab");

  // One that opens the list chooses no session in it.
  await page.locator("#open-list").focus();
  await holds("Enter");
  await expect(page.getByRole("combobox", { name: "Search sessions" })).toBeFocused();
  // One that chooses a session there types nothing into it.
  await page.keyboard.type("oth");
  await expect(page.locator("#list-rows li")).toHaveCount(1);
  await holds("Enter");
  await expect(list).toBeHidden();
  await shows(page, clocks, "other");
  await page.keyboard.type("c");
  await other.gets("c");
  await program.gets("ab");
});

test("WUI-08: what is under a tap outside is not pressed @all", async ({ page, web }) => {
  await fed(page, web, three("alpha", "beta", "gamma"));
  await expect(page.locator("#load-screen")).toBeHidden();
  const [, commands] = PANELS;
  const [wide] = LAYOUTS;
  const under = ['#sessions button[data-session="gamma"]', "#collapse", "#open-list", "#edge", "#label", "#terminal"];
  for (const selector of under) {
    await opens(page, commands, wide);
    const place = await page.locator(selector).boundingBox();
    if (!place) {
      throw new Error(`${selector} is not to be seen`);
    }
    // The bottom right of the session is beside the dialog, as its middle is not.
    const inset = selector === "#terminal" ? 20 : place.width / 2;
    await page.mouse.click(place.x + place.width - inset, place.y + place.height / 2);
    await expect(page.locator(PANEL), selector).toBeHidden();
    await sessionHasKeyboard(page);
  }
  // A press that began in the panel and ends outside it is no tap outside.
  await opens(page, commands, wide);
  const { x, y } = await middle(page, `${PANEL} .heading`);
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(wide.outside.x, wide.outside.y);
  await page.mouse.up();
  await expect(page.locator(PANEL)).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(PANEL)).toBeHidden();
  expect(await asked(page, "session_select")).toEqual([]);
  expect(await asked(page, "preference_set")).toEqual([]);
});

test("WUI-08: nor by a finger, and no on-screen keyboard comes up", async ({ page, web }) => {
  await fed(page, web, three("alpha", "beta", "gamma"));
  await expect(page.locator("#load-screen")).toBeHidden();
  const touch = await Touch.on(page);
  await touch.primary(true);
  for (const under of ['#sessions button[data-session="gamma"]', "#collapse", "#header", "#header-sessions"]) {
    const point = await middle(page, under);
    await touch.taps(await middle(page, "#header-sessions"));
    await expect(page.locator(PANEL)).toBeVisible();
    // From the list, which is docked over the sidebar, to the dialog in the middle.
    await resizeWindow(page, PHONE.width, PHONE.height);
    await touch.taps(await middle(page, "#tab-commands"));
    await resizeWindow(page, 1280, 720);
    await touch.taps(point);
    await expect(page.locator(PANEL), under).toBeHidden();
    expect(await takesText(page), under).toBe(false);
  }
  expect(await asked(page, "session_select")).toEqual([]);
  expect(await asked(page, "preference_set")).toEqual([]);
});

test("WUI-08: a panel over retained history has the keys, and the history stays where it is @all", async ({ page, web, clocks }) => {
  await given(page, web, "live");
  const kept = { view: "history", control: "history", message: "Session no longer exists", older_omitted: false };
  await tell(page, [
    three("1", "other")[1],
    { type: "selection", session: "1", ...kept },
    { type: "show", restoration: 2, session: "1", columns: 60, rows: 40 },
  ]);
  const rows = Array.from({ length: 200 }, (_, at) => `row ${at + 1}.`);
  await page.evaluate((output) => gives(output), rows.join("\r\n"));
  await shows(page, clocks, "row 200.");
  await expect(page.locator("#banner")).toBeVisible();
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await page.keyboard.press("PageUp");
  await clocks.advance(FRAME);
  const before = await seen(page);
  expect(before).not.toContain("row 200.");

  await page.keyboard.press("Control+g");
  const search = page.getByRole("combobox", { name: "Search sessions" });
  const highlighted = page.locator('#list-rows [aria-selected="true"]');
  await expect(search).toBeFocused();
  await expect(highlighted).toHaveAttribute("id", "row-1");
  await page.keyboard.press("ArrowDown");
  await expect(highlighted).toHaveAttribute("id", "row-other");
  for (const key of ["PageUp", "Home", "End"]) {
    await page.keyboard.press(key);
  }
  await page.keyboard.press("Shift+Tab");
  await expect(page.locator("#close-list")).toBeFocused();
  // The wheel over the scrim, and then an Escape that is held down.
  await page.mouse.move(LAYOUTS[0].outside.x, LAYOUTS[0].outside.y);
  await page.mouse.wheel(0, -400);
  for (let time = 0; time < 3; time += 1) {
    await page.keyboard.down("Escape");
  }
  await page.keyboard.up("Escape");
  await expect(page.locator(PANEL)).toBeHidden();
  await sessionHasKeyboard(page);
  await clocks.advance(FRAME);
  expect(await seen(page)).toEqual(before);
  // The keys are the history's again.
  await page.keyboard.press("Home");
  await clocks.advance(FRAME);
  expect(await seen(page)).toContain("row 1.");
  expect(await input(page)).toEqual([]);
});

for (const layout of LAYOUTS) {
  test(`WUI-08: a confirmation over a panel closes alone, and what is under it hears of nothing: ${layout.name} @all`, async ({ page, web, clocks, used }) => {
    const program = await shown(page, web, clocks, used);
    const other = await Program.start(web, "Other", used);
    await other.writes("other");
    const search = page.getByRole("combobox", { name: "Search sessions" });
    const confirmation = page.getByRole("dialog", { name: CONFIRMATION.name });
    const press = (name: string) => () => confirmation.getByRole("button", { name, exact: true }).click();
    // The panel under it has a close button too, which is inert.
    const ways: typeof WAYS = { ...WAYS, "its button": press("Close"), "its Cancel": press("Cancel") };
    let typed = "";
    for (const [way, closes] of Object.entries(ways)) {
      await test.step(way, async () => {
        await confirms(page, "Other", layout);
        await expect(confirmation).toHaveAttribute("aria-modal", "true");
        // What is abandoned has a Cancel, beside the one close button that every heading has.
        await expect(confirmation.getByRole("button")).toHaveText(["", "Cancel", "Terminate and remove"]);
        await expect(confirmation.getByRole("button", { name: "Close", exact: true })).toHaveCount(1);
        await page.screenshot({ path: test.info().outputPath("confirmation.png") });
        await closes(page, PANELS[0], layout.outside);
        await expect(confirmation).toBeHidden();
        // The panel under it is as it was, and has the keyboard again.
        await expect(page.locator(PANEL)).toBeVisible();
        await expect(page.locator("#scrim")).toBeVisible();
        await expect(search).toBeFocused();
        await expect(search).toHaveValue("Other");
        await expect(page.locator("#list-rows li")).toHaveCount(1);
        await page.keyboard.press("Escape");
        await expect(page.locator(PANEL)).toBeHidden();
        await sessionHasKeyboard(page);
        await page.keyboard.type("k");
        typed += "k";
        await program.gets(typed);
      });
    }
    expect(await other.got()).toBe("");
  });

  test(`WACC-04: Tab, Shift+Tab, Left and Right stay in the confirmation, whose Cancel has the keyboard first: ${layout.name} @all`, async ({ page, web }) => {
    await fed(page, web, three("alpha", "beta"));
    await confirms(page, "beta", layout);
    const [close, cancel, confirm] = CONFIRMATION.controls;
    const presses: [string, string][] = [
      ["Tab", confirm],
      ["Tab", close],
      ["Tab", cancel],
      ["Shift+Tab", close],
      ["Shift+Tab", confirm],
      ["ArrowLeft", cancel],
      ["ArrowLeft", cancel],
      ["ArrowRight", confirm],
      ["ArrowRight", confirm],
    ];
    expect(await focus(page)).toBe(cancel);
    for (const [key, to] of presses) {
      await page.keyboard.press(key);
      expect(await focus(page), key).toBe(to);
    }
    expect(await asked(page, "session_delete")).toEqual([]);
  });
}

test("WUI-08: a panel that another lies over is under the scrim", async ({ page, web }) => {
  await fed(page, web, three("alpha", "beta"));
  await page.keyboard.press("Control+g");
  const layer = (selector: string) => page.locator(selector).evaluate((part) => Number(getComputedStyle(part).zIndex));
  // The scrim comes first in the document, so the panel lies over it.
  expect(await layer(PANEL)).toBe(await layer("#scrim"));
  await page.keyboard.press("Delete");
  await expect(page.locator(CONFIRMATION.dialog)).toBeVisible();
  expect(await layer(PANEL)).toBeLessThan(await layer("#scrim"));
  expect(await layer(CONFIRMATION.dialog)).toBe(await layer("#scrim"));
});

test("WUI-08: an Escape or a Tab that an input method took is not the panel's @all", async ({ page, web }) => {
  await fed(page, web, three("alpha", "beta"));
  await page.keyboard.press("Control+g");
  const search = page.getByRole("combobox", { name: "Search sessions" });
  await expect(search).toBeFocused();
  await does(page, [{ compose: ["に", "日"] }, { key: "Escape", code: 229 }, { key: "Tab", code: 229 }]);
  await expect(search).toBeFocused();
  await expect(search).toHaveValue("日");
  await page.keyboard.press("Escape");
  await expect(page.locator(PANEL)).toBeHidden();
});

for (const layout of LAYOUTS) {
  test(`WACC-04: Tab and Shift+Tab reach every control of a panel and stay inside it: ${layout.name} @all`, async ({ page, web, browserName }) => {
    await fed(page, web, three("alpha", "beta", "gamma"));
    const wide = layout.name === "wide";
    // On a phone each row has its `⋯` after it, which has no ID of its own.
    const rows = ["row-alpha", "row-beta", "row-gamma"].flatMap((row) => (wide ? [row] : [row, "list-rows"]));
    for (const panel of PANELS) {
      await opens(page, panel, layout);
      const tab = wide ? [] : [panel.tab];
      const all = panel.title
        ? ["close-settings", panel.tab, ...(panel.passkeys && browserName === "webkit" ? [] : (panel.controls ?? []))]
        : [...tab, "close-list", ...(panel.name === "Sessions" ? ["search", ...rows] : (panel.controls ?? []))];
      await page.locator(`#${all[0]}`).focus();
      const walk = async (key: string) => {
        const seen: (string | undefined)[] = [];
        for (let step = 0; step <= all.length; step += 1) {
          seen.push(await focus(page));
          await page.keyboard.press(key);
        }
        return seen;
      };
      expect(await walk("Tab"), panel.name).toEqual([...all, all[0]]);
      await page.locator(`#${all[0]}`).focus();
      expect(await walk("Shift+Tab"), panel.name).toEqual([all[0], ...[...all].reverse()]);
      // A click on what is no control of the panel leaves the keyboard in it, and so does what takes it from everything.
      for (const lose of [
        () => page.locator(`${panel.dialog} .heading`).click({ position: { x: 2, y: 20 } }),
        () => page.evaluate(() => (document.activeElement as HTMLElement).blur()),
      ]) {
        await lose();
        await page.keyboard.press("Shift+Tab");
        expect(all, panel.name).toContain(await focus(page));
      }
      await page.evaluate(() => (document.activeElement as HTMLElement).blur());
      await page.keyboard.press("Escape");
      await expect(page.locator(panel.dialog)).toBeHidden();
    }
  });
}

test("WACC-04: a panel gives the keyboard back to what had it, or to the session @all", async ({ page, web }) => {
  await fed(page, web, three("alpha", "beta", "gamma"));
  const list = page.locator(PANEL);
  const beta = page.locator('#sessions button[data-session="beta"]');
  /** Opens the list by `key` with the keyboard on `from`, does `meanwhile`, and closes it. */
  const closed = async (from: string, key: string, meanwhile = async () => {}) => {
    await page.locator(from).focus();
    await page.keyboard.press(key);
    await expect(list).toBeVisible();
    await meanwhile();
    await page.keyboard.press("Escape");
    await expect(list).toBeHidden();
  };
  await closed('#sessions button[data-session="beta"]', "Control+g");
  await expect(beta).toBeFocused();
  await closed('#sessions button[data-session="beta"]', "/");
  await expect(beta).toBeFocused();
  await closed("#open-list", "Enter");
  await expect(page.locator("#open-list")).toBeFocused();
  await closed("#terminal textarea", "Control+g");
  await sessionHasKeyboard(page);
  // The row is gone, and then the whole sidebar.
  await closed('#sessions button[data-session="beta"]', "Control+g", async () => {
    await tell(page, [{ type: "sessions", rows: [], gone: ["beta"], complete: true }]);
    await expect(beta).toHaveCount(0);
  });
  await sessionHasKeyboard(page);
  await closed("#open-list", "Enter", () => tell(page, [{ ...PREFERENCES, sidebar: "closed" }]));
  await sessionHasKeyboard(page);
  // On a phone's layout the strip's button had it, and is gone in the other.
  await resizeWindow(page, PHONE.width, PHONE.height);
  await closed("#strip-sessions", "Enter");
  await expect(page.locator("#strip-sessions")).toBeFocused();
  await closed("#strip-sessions", "Enter", () => resizeWindow(page, 1280, 720));
  await sessionHasKeyboard(page);
  expect(await asked(page, "session_select")).toEqual([]);
});
