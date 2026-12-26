// WANN-08 at the Page layer (#1406): the annotations editor as the sheet of
// the phone layout. Every expectation is written from that row, from
// resolution #1138 (items 3, 13 and 29 to 31) and from resolution #1139
// (items 29, 32, 33 and 46).
//
// Where a session keeps its size or hears nothing, it
// is real. The other tests feed the page, so that a save is answered when the
// test says so. The finger and the on-screen keyboard are simulated, in
// Chromium alone.
import type { Page } from "@playwright/test";
import { FAILED, ROWS, drawer, error, field, heading, picker, result, revert, saves, selection, sheet, stands, stores, swatch, terminal } from "../annotations";
import { drawing } from "../drawn";
import { asked, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { KEYBOARD, PHONE, Touch, middle, onScreenKeyboard, takesText } from "../phone";
import { REST, resizeWindow } from "../room";
import { shown } from "../shown";

const LIST = "#list";
/** The button `⋯` of `session` in the sessions list. */
const more = (page: Page, session: string) => page.locator(`#list-rows li:has([data-session="${session}"]) .more`);
/** A point above every sheet. */
const OUTSIDE = { x: 200, y: 20 };

/** The page of `stands` on a phone, and a finger on it. */
async function phone(page: Page, web: Parameters<typeof stands>[1]): Promise<Touch> {
  await stands(page, web);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  return touch;
}

/** Taps the button `⋯` of `session`, in the sessions list that it opens. */
async function tapsMore(page: Page, touch: Touch, session: string): Promise<void> {
  await touch.taps(await middle(page, "#strip-sessions"));
  await expect(page.locator(LIST)).toBeVisible();
  await touch.taps(await middle(page, `#list-rows li:has([data-session="${session}"]) .more`));
  await expect(sheet(page)).toBeVisible();
}

async function box(page: Page): Promise<{ y: number; height: number; bottom: number }> {
  const { y, height } = (await sheet(page).boundingBox()) as { y: number; height: number };
  return { y, height, bottom: Math.round(y + height) };
}

test("WANN-08: a tap on the strip's label opens the sheet, which grows with the note up to the keyboard", async ({ page, web }) => {
  const touch = await phone(page, web);
  await touch.taps(await middle(page, "#strip-label"));
  await expect(sheet(page)).toBeVisible();
  await expect(heading(page)).toHaveText("name alpha • title alpha");
  await expect(sheet(page)).toHaveAttribute("aria-modal", "true");
  // It asks for no on-screen keyboard: the user has not said what to change.
  expect(await takesText(page)).toBe(false);
  // Nothing beside it can have the keyboard.
  await terminal(page).evaluate((one) => (one as HTMLElement).focus());
  await expect(terminal(page)).not.toBeFocused();
  const least = await box(page);
  expect(least.bottom).toBe(PHONE.height);
  await page.screenshot({ path: test.info().outputPath("sheet.png") });

  await touch.taps(await middle(page, "#annotations-note"));
  await expect(field(page, "Note")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+a");
  const heights = [];
  for (const lines of ["1\n2\n3", "\n4", "\n5\n6\n7\n8\n9\n10\n11\n12"]) {
    await page.keyboard.type(lines);
    heights.push(await box(page));
  }
  const [three, four, twelve] = heights;
  expect(three.height).toBeLessThan(four.height);
  expect(four.height).toBeLessThan(twelve.height);
  expect(heights.map(({ bottom }) => bottom)).toEqual([PHONE.height, PHONE.height, PHONE.height]);
  // It ends above the keyboard, and where a tap outside is still possible.
  await onScreenKeyboard(page, KEYBOARD);
  const above = PHONE.height - KEYBOARD;
  const most = await box(page);
  expect(most.bottom).toBe(above);
  expect(most.y).toBeGreaterThan(OUTSIDE.y);
  await page.keyboard.type("\n13\n14\n15");
  expect(await box(page)).toEqual(most);
  const note = field(page, "Note");
  expect(await note.evaluate(({ scrollHeight, clientHeight }) => scrollHeight > clientHeight)).toBe(true);
  // The line that is typed on is in sight, also where little is left of the page.
  expect(await note.evaluate(({ scrollTop, scrollHeight, clientHeight }) => scrollHeight - clientHeight - scrollTop)).toBeLessThan(12);
  await page.screenshot({ path: test.info().outputPath("grown.png") });
  await onScreenKeyboard(page, 500);
  await expect
    .poll(async () => {
      const { y, height } = (await note.boundingBox()) as { y: number; height: number };
      return y > (await box(page)).y + 48 && y + height <= PHONE.height - 500;
    })
    .toBe(true);
  await page.screenshot({ path: test.info().outputPath("little.png") });
  // Without the keyboard it is higher again, and it gets lower with the note too.
  await onScreenKeyboard(page, 0);
  await expect.poll(async () => (await box(page)).height).toBeGreaterThan(most.height);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Delete");
  expect((await box(page)).height).toBeLessThanOrEqual(least.height);
});

test("WANN-08: a row's button opens the sheet over the list, and selects nothing", async ({ page, web }) => {
  const touch = await phone(page, web);
  await tapsMore(page, touch, "beta");
  await expect(heading(page)).toHaveText("name beta • title beta");
  expect(await takesText(page)).toBe(false);
  await touch.taps(await middle(page, "#annotations-name"));
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("db");
  // The keyboard's Next saves the name and goes on to the note.
  await expect(field(page, "Name")).toHaveAttribute("enterkeyhint", "next");
  await page.keyboard.press("Enter");
  await expect(field(page, "Note")).toBeFocused();
  expect(await saves(page)).toMatchObject([{ session: "beta", name: "db" }]);
  await stores(page);
  await page.keyboard.type(" more");
  await touch.taps(OUTSIDE);
  expect(await saves(page)).toMatchObject([{ name: "db" }, { session: "beta", note: "note beta more" }]);
  await stores(page);
  await expect(sheet(page)).toBeHidden();
  // The list is as it was, and no on-screen keyboard comes up.
  await expect(page.locator(LIST)).toBeVisible();
  expect(await takesText(page)).toBe(false);
  expect(await asked(page, "session_select")).toEqual([]);
  await expect(page.locator("#strip-label")).toHaveText("name alpha • title alpha");
});

/** Every way out of the sheet, by a finger or a key, and the session that is shown then, which the page asks for by `asks`. */
const LEAVES: { name: string; leaves: (page: Page, touch: Touch) => Promise<void>; to?: string; asks?: { type: string; session?: string } }[] = [
  { name: "a tap outside", leaves: (_, touch) => touch.taps(OUTSIDE) },
  { name: "the Close button", leaves: async (page, touch) => touch.taps(await middle(page, "#close-annotations")) },
  {
    name: "a tap on a toast",
    async leaves(page, touch) {
      const about = { kind: "attention", state: null, session: "gamma", machine: null, text: "gamma", detail: null, remaining_ms: 3000 };
      await tell(page, [{ type: "toast", toast: { id: 1, ...about } }]);
      await touch.taps(await middle(page, "#toast-go"));
      await tell(page, [{ type: "toast", toast: null }]);
    },
    to: "gamma",
    asks: { type: "session_select", session: "gamma" },
  },
  {
    name: "the attention jump",
    async leaves(page) {
      await page.keyboard.press("Control+f");
      const [jump] = (await asked(page, "attention_jump")).slice(-1);
      await expect(sheet(page)).toBeVisible();
      await tell(page, [result(jump.id)]);
    },
    to: "gamma",
    asks: { type: "attention_jump" },
  },
];

for (const { name, leaves, to, asks } of LEAVES) {
  test(`WANN-08: the sheet saves and closes by ${name}, and stays with what was not saved`, async ({ page, web }) => {
    const touch = await phone(page, web);
    for (const saved of [true, false]) {
      await tell(page, [sessions(ROWS), selection("alpha")]);
      await tapsMore(page, touch, "beta");
      await touch.taps(await middle(page, "#annotations-note"));
      await page.keyboard.press("ControlOrMeta+a");
      await page.keyboard.type("draft");
      await onScreenKeyboard(page, KEYBOARD);
      await leaves(page, touch);
      expect((await saves(page)).at(-1)).toMatchObject({ session: "beta", note: "draft" });
      if (asks && to) {
        expect((await asked(page, asks.type)).at(-1)).toMatchObject(asks);
        await tell(page, [selection(to)]);
        await expect(page.locator("#strip-label")).toHaveText(`name ${to} • title ${to}`);
      } else {
        expect(await asked(page, "session_select")).toEqual([]);
      }
      if (saved) {
        await stores(page);
      } else {
        await tell(page, [result((await saves(page)).at(-1)?.id, FAILED)]);
        // Only the user who closes the sheet is told what closing it again does.
        await expect(error(page)).toHaveText(`Note not saved: Not connected${to ? "" : "\nNot saved. Close again discards it"}`);
        await expect(error(page)).toBeInViewport({ ratio: 1 });
        await expect.poll(async () => ((await error(page).boundingBox()) as { y: number }).y).toBeLessThan(PHONE.height - KEYBOARD - 20);
        await expect(field(page, "Note")).toHaveValue("draft");
        await expect(heading(page)).toHaveText("name beta • title beta");
        // The user gives the text up.
        await field(page, "Note").focus();
        await touch.taps(await middle(page, "#revert-note"));
        await expect(field(page, "Note")).toHaveValue("note beta");
        await touch.taps(OUTSIDE);
      }
      await expect(sheet(page)).toBeHidden();
      await onScreenKeyboard(page, 0);
      expect(await takesText(page)).toBe(false);
      // From a toast the user is at the session, and else in the list again.
      await expect(page.locator(LIST)).toBeVisible({ visible: !to });
      if (!to) {
        await touch.taps(OUTSIDE);
        await expect(page.locator(LIST)).toBeHidden();
      }
    }
    expect(await saves(page)).toHaveLength(2);
  });
}

test("WANN-08: the sheet never resizes the session, which hears nothing and is covered, also under the on-screen keyboard", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  /** How many sizes the session was given once nothing changes any more. */
  const sizes = async () => {
    await clocks.advance(REST);
    await drawing(clocks, "the session at its last size", async () => {
      const last = frames.sizes[frames.sizes.length - 1];
      return frames.latest.columns === last.columns && frames.latest.rows === last.rows ? true : undefined;
    });
    return frames.sizes.length;
  };
  const before = await sizes();
  await touch.taps(await middle(page, "#strip-label"));
  await expect(sheet(page)).toBeVisible();
  expect(frames.presence).toBe("covered");
  await touch.taps(await middle(page, "#annotations-note"));
  await onScreenKeyboard(page, KEYBOARD);
  await clocks.advance(10 * REST);
  await page.keyboard.type("one\ntwo\nthree\nfour\nfive\nsix\nseven");
  await clocks.advance(10 * REST);
  expect(frames.sizes.length).toBe(before);
  await touch.taps(OUTSIDE);
  await drawing(clocks, "the sheet closed", async () => ((await sheet(page).isHidden()) ? true : undefined));
  await onScreenKeyboard(page, 0);
  expect(await sizes()).toBe(before);
  expect(frames.presence).toBe("viewed");
  // It is stored, and the session has the room of the next change again.
  await touch.taps(await middle(page, "#strip-label"));
  await expect(field(page, "Note")).toHaveValue("one\ntwo\nthree\nfour\nfive\nsix\nseven");
  await touch.taps(OUTSIDE);
  await expect(sheet(page)).toBeHidden();
  await resizeWindow(page, PHONE.width, PHONE.height - 200);
  await drawing(clocks, "a smaller size", async () => {
    await clocks.advance(REST);
    return frames.sizes.length > before ? true : undefined;
  });
  await program.gets("");
});

test("WANN-08: the colours wrap onto as many rows as they need, a tap chooses one, and everything is large enough for a finger", async ({ page, web }) => {
  const touch = await phone(page, web);
  await resizeWindow(page, 320, 480);
  await touch.taps(await middle(page, "#strip-label"));
  await expect(sheet(page)).toBeVisible();
  const swatches = await picker(page).getByRole("option").all();
  expect(swatches).toHaveLength(17);
  const rows = new Set<number>();
  for (const one of [...swatches, field(page, "Name"), field(page, "Note"), page.locator("#close-annotations")]) {
    const { x, y, width, height } = (await one.boundingBox()) as { x: number; y: number; width: number; height: number };
    expect(Math.min(width, height)).toBeGreaterThanOrEqual(40);
    expect(x + width).toBeLessThanOrEqual(320);
    rows.add(y);
  }
  // Three rows and the three others.
  expect(rows.size).toBe(6);
  for (const name of ["Name", "Note"] as const) {
    await expect(field(page, name)).toHaveCSS("font-size", "16px");
  }
  await swatch(page, "bright green").scrollIntoViewIfNeeded();
  await touch.taps(await middle(page, "#annotations-colour-bright-green"));
  expect(await saves(page)).toMatchObject([{ session: "alpha", colour: "bright-green" }]);
  await expect(swatch(page, "bright green")).toHaveAttribute("aria-selected", "true");
  expect(await takesText(page)).toBe(false);
  await page.screenshot({ path: test.info().outputPath("small.png") });
});

test("WANN-08: the sheet is used by the keyboard alone, and nothing else acts while it is open @all", async ({ page, web }) => {
  await stands(page, web);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await terminal(page).focus();
  for (const [key, at] of [
    ["Control+e", field(page, "Name")],
    ["Control+u", picker(page)],
  ] as const) {
    await page.keyboard.press(key);
    await expect(sheet(page)).toBeVisible();
    await expect(at).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(sheet(page)).toBeHidden();
    await expect(terminal(page)).toBeFocused();
  }
  await page.keyboard.press("Control+e");
  // Tab goes round in it.
  for (const next of [picker(page), field(page, "Note"), page.locator("#close-annotations"), field(page, "Name")]) {
    await page.keyboard.press("Tab");
    await expect(next).toBeFocused();
  }
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("draft");
  await expect(revert(page)).toBeVisible();
  // Neither the palette, nor the sessions, nor the next one.
  for (const key of ["Control+p", "Control+g", "Control+s", "Alt+ArrowDown"]) {
    await page.keyboard.press(key);
    await expect(field(page, "Name")).toBeFocused();
    await expect(page.locator(LIST)).toBeHidden();
  }
  expect(await asked(page, "session_select")).toEqual([]);
  expect(await saves(page)).toEqual([]);
  await page.keyboard.press("Control+r");
  await expect(field(page, "Name")).toHaveValue("name alpha");
  await page.keyboard.press("End");
  await page.keyboard.type("!");
  await page.keyboard.press("Escape");
  expect(await saves(page)).toMatchObject([{ session: "alpha", name: "name alpha!" }]);
  await stores(page);
  await expect(sheet(page)).toBeHidden();
  await expect(terminal(page)).toBeFocused();

  // From a row: its button is a stop of the keyboard, which it has again.
  await page.keyboard.press("Control+g");
  await page.locator('#list-rows [data-session="beta"]').focus();
  await page.keyboard.press("Tab");
  await expect(more(page, "beta")).toBeFocused();
  await expect(page.locator('#list-rows [aria-selected="true"]')).toHaveAttribute("data-session", "beta");
  await expect(more(page, "beta")).toHaveAccessibleName("Edit annotations name beta • title beta");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("name beta • title beta");
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(sheet(page)).toBeHidden();
  await expect(more(page, "beta")).toBeFocused();
  // And from the palette, for the row that is highlighted.
  await page.getByRole("tab", { name: "Commands" }).click();
  await page.locator("#palette-search").fill("edit session note");
  await page.keyboard.press("Enter");
  await expect(heading(page)).toHaveText("name beta • title beta");
  await expect(field(page, "Note")).toBeFocused();
  expect(await asked(page, "session_select")).toEqual([]);
});

test("WANN-08: a swipe along the label opens no sheet, by a mouse too @all", async ({ page, web }) => {
  await stands(page, web);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const { x, y } = await middle(page, "#strip-label");
  await page.mouse.move(x - 40, y);
  await page.mouse.down();
  await page.mouse.move(x + 40, y);
  await page.mouse.up();
  await expect.poll(() => asked(page, "session_select")).toHaveLength(1);
  await expect(sheet(page)).toBeHidden();
  await page.mouse.click(x, y);
  await expect(sheet(page)).toBeVisible();
  // A mouse comes with a keyboard, which has the name at once.
  await expect(field(page, "Name")).toBeFocused();
});

test("the drawer that is open as the window gets narrow is the sheet, and a drawer again, with its text and the keyboard @all", async ({ page, web }) => {
  await stands(page, web);
  await page.keyboard.press("Control+e");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Tab");
  await expect(field(page, "Note")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("draft");
  for (const { width, on, off } of [
    { width: PHONE.width, on: sheet(page), off: drawer(page) },
    { width: 1280, on: drawer(page), off: sheet(page) },
  ]) {
    await resizeWindow(page, width, 720);
    await expect(on).toBeVisible();
    await expect(off).toBeHidden();
    await expect(field(page, "Note")).toBeFocused();
    await expect(field(page, "Note")).toHaveValue("draft");
    await expect(heading(page)).toHaveText("name alpha • title alpha");
  }
  expect(await saves(page)).toEqual([]);
  // The session can be used beside a drawer.
  await terminal(page).focus();
  await expect(terminal(page)).toBeFocused();
});
