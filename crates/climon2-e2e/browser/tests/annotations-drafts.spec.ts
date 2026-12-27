// WANN-05, WANN-09 and WANN-10 at the Page layer (#1407): what becomes of a
// name or a note that is not saved. Every expectation is written from those
// rows, from resolution #1138 (items 17 and 32 to 39) and from the owner's
// decision on #1455 that another monitor's change takes the place of a draft
// with no word of it.
//
// Where a draft outlives a real loss of ten minutes, and where two web views
// save one field, the web monitor and its session are real. The other tests
// feed the page, so that a save is answered, late or never, and a session is
// removed when the test says so.
import type { Page } from "@playwright/test";
import { FAILED, ROWS, colour, drawer, error, field, heading, picker, result, revert, saves, selection, sheet, stands, stores, swatch, terminal, unsaved } from "../annotations";
import { cut, lastHeard, waits, watched } from "../attempts";
import { FRAME, drawing, shows } from "../drawn";
import { PREFERENCES, feed, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { remembered, written } from "../memory";
import { signedIn } from "../pairing";
import { PHONE } from "../phone";
import { resizeWindow } from "../room";
import { shown } from "../shown";

/** For how long a page keeps what it shows after it was last told something, in ms. */
const KEPT = 600_000;
const WARNING = "Not saved. Close again discards it";
const GONE = "Session no longer exists";
const NAMES = ["Name", "Note"] as const;

/** The editor of each layout. */
const LAYOUTS = [
  { layout: "the drawer", editor: drawer, width: 1280, height: 720 },
  { layout: "the sheet", editor: sheet, ...PHONE },
];

/** The rows of `stands`, of which `session` has `rest`, or is not there. */
const rows = (session: string, rest?: object) =>
  sessions(ROWS.flatMap((row) => ((row as { session: string }).session !== session ? [row] : rest ? [{ ...row, ...rest }] : [])));

/** Opens the editor on the name of `alpha`, and has `texts` in its fields, the last of which keeps the keyboard. */
async function drafts(page: Page, texts: Partial<Record<(typeof NAMES)[number], string>>): Promise<void> {
  await page.keyboard.press("Control+e");
  await expect(field(page, "Name")).toBeFocused();
  for (const name of NAMES) {
    const text = texts[name];
    if (text !== undefined) {
      await field(page, name).fill(text);
    }
  }
}

async function loses(page: Page): Promise<void> {
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
}

/** Has `page` connected again on another socket, which tells it of `listed`, and that `session` is selected. What it sends is counted anew. */
async function returns(page: Page, listed: object, session: string | null = "alpha"): Promise<void> {
  await feed(page, [listed, selection(session), PREFERENCES]);
  await expect(page.locator("#lost")).toBeHidden();
}

test("WANN-05: a change from elsewhere shows at once in the edited field, in place of the draft, and in the others @all", async ({ page, web }) => {
  await stands(page, web);
  await drafts(page, { Name: "draft" });
  await tell(page, [rows("alpha", { name: "theirs", note: "their note" })]);
  await expect(field(page, "Name")).toHaveValue("theirs");
  await expect(field(page, "Name")).toBeFocused();
  await expect(field(page, "Note")).toHaveValue("their note");
  await expect(error(page)).toBeHidden();
  await expect(page.locator("#said")).toBeEmpty();
  await expect(unsaved(page, "Name")).toBeEmpty();
  await expect(revert(page)).toHaveCount(0);
  // Revert gives that value, and leaving the field sends nothing until it is changed again.
  await field(page, "Name").fill("again");
  await page.keyboard.press("Control+r");
  await expect(field(page, "Name")).toHaveValue("theirs");
  await field(page, "Note").focus();
  expect(await saves(page)).toEqual([]);
  await field(page, "Name").fill("mine");
  await field(page, "Note").focus();
  expect(await saves(page)).toMatchObject([{ session: "alpha", name: "mine" }]);
});

test("WANN-05: of two web views that save one field the last wins, and both show it @all", async ({ page, context, web, clocks, used }) => {
  for (const text of ["of the first", "of the second", "still typed"]) {
    used.sessionText(text);
  }
  await shown(page, web, clocks, used);
  const other = await context.newPage();
  await other.goto(web.address);
  await signedIn(other);
  await shows(other, clocks, "ready");
  /** Waits until `view` shows `text` in its name, which another web view saved. */
  const has = (view: Page, text: string) =>
    drawing(clocks, `the name ${text}`, async () => (await field(view, "Name").inputValue()) === text || undefined);
  await drafts(other, {});
  await page.bringToFront();
  await terminal(page).focus();
  await drafts(page, { Name: "of the first" });
  await page.keyboard.press("Enter");
  await has(other, "of the first");
  // The first types again as the second saves.
  await field(page, "Name").fill("still typed");
  await other.bringToFront();
  await field(other, "Name").fill("of the second");
  await other.keyboard.press("Enter");
  await has(page, "of the second");
  await page.bringToFront();
  await page.keyboard.press("Escape");
  await expect(drawer(page)).toBeHidden();
  await expect(heading(other)).toHaveText("of the second • Fixture");
});

test("WANN-09: a draft stays while the connection is lost and after it, marked, and is sent only when its field is left @all", async ({ page, web }) => {
  await stands(page, web);
  await drafts(page, { Name: "draft" });
  await expect(unsaved(page, "Name")).toBeEmpty();
  await loses(page);
  await expect(unsaved(page, "Name")).toHaveText("Not saved");
  await expect(field(page, "Name")).toHaveAccessibleDescription("Not saved");
  await expect(unsaved(page, "Note")).toBeEmpty();
  await expect(field(page, "Note")).toHaveAccessibleDescription("");
  // It can be edited, and so can the other field.
  await expect(field(page, "Name")).toBeFocused();
  await page.keyboard.press("End");
  await page.keyboard.type("ed");
  await field(page, "Note").fill("text");
  await expect(unsaved(page, "Note")).toHaveText("Not saved");
  // No colour can be chosen.
  await swatch(page, "red").click();
  await expect(colour(page)).toHaveText("none");
  await page.screenshot({ path: test.info().outputPath("not-saved.png") });
  expect(await saves(page)).toEqual([]);

  // The name was changed elsewhere before the page is connected again.
  await returns(page, rows("alpha", { name: "theirs" }));
  await expect(field(page, "Name")).toHaveValue("drafted");
  await expect(field(page, "Note")).toHaveValue("text");
  for (const name of NAMES) {
    await expect(unsaved(page, name)).toHaveText("Not saved");
  }
  // For less long than the page waits for a word of the web monitor.
  await page.clock.runFor(10_000);
  expect(await saves(page)).toEqual([]);
  // Revert gives what is stored now. The other is saved as it is left.
  await field(page, "Name").focus();
  await page.keyboard.press("Control+r");
  await expect(field(page, "Name")).toHaveValue("theirs");
  await expect(unsaved(page, "Name")).toBeEmpty();
  await field(page, "Note").focus();
  await field(page, "Name").focus();
  expect(await saves(page)).toMatchObject([{ session: "alpha", note: "text" }]);
  await expect(unsaved(page, "Note")).toBeEmpty();
});

for (const { stored, saved } of [
  { stored: "in flight", saved: true },
  { stored: "name alpha", saved: false },
  { stored: "theirs", saved: false },
]) {
  test(`WANN-09: a save in flight as the connection is lost is ${saved ? "done" : "not done"} where ${stored} is stored then @all`, async ({ page, web }) => {
    await stands(page, web);
    await drafts(page, { Name: "in flight" });
    await page.keyboard.press("Enter");
    expect(await saves(page)).toHaveLength(1);
    await expect(unsaved(page, "Name")).toBeEmpty();
    await loses(page);
    await expect(unsaved(page, "Name")).toHaveText("Not saved");
    await returns(page, rows("alpha", { name: stored }));
    await expect(field(page, "Name")).toHaveValue("in flight");
    await expect(unsaved(page, "Name")).toHaveText(saved ? "" : "Not saved");
    // It is never sent again by itself. Closing sends what is not saved.
    expect(await saves(page)).toEqual([]);
    await page.keyboard.press("Escape");
    expect(await saves(page)).toMatchObject(saved ? [] : [{ session: "alpha", name: "in flight" }]);
    if (!saved) {
      await stores(page);
    }
    await expect(drawer(page)).toBeHidden();
  });
}

for (const { layout, editor, width, height } of LAYOUTS) {
  test(`WANN-09: closing ${layout} with unsaved text warns first, and closing again discards it @all`, async ({ page, web }) => {
    await stands(page, web);
    await resizeWindow(page, width, height);
    const closes = [
      () => page.keyboard.press("Escape"),
      () => page.locator("#close-annotations").click(),
      () => (editor === sheet ? page.mouse.click(200, 20) : page.keyboard.press("Control+o")),
    ];
    for (const close of closes) {
      await terminal(page).focus();
      await drafts(page, {});
      await loses(page);
      await field(page, "Name").fill("draft");
      await field(page, "Note").fill("other");
      await close();
      await expect(error(page)).toHaveText(WARNING);
      await expect(error(page)).toBeInViewport({ ratio: 1 });
      await expect(field(page, "Name")).toHaveValue("draft");
      await expect(field(page, "Note")).toBeFocused();
      // The user who goes on with the text is warned anew.
      await page.keyboard.type("!");
      await expect(error(page)).toBeHidden();
      await close();
      await expect(error(page)).toHaveText(WARNING);
      await close();
      await expect(editor(page)).toBeHidden();
      await expect(terminal(page)).toBeFocused();
      expect(await saves(page)).toEqual([]);
      await returns(page, sessions(ROWS));
      await drafts(page, {});
      await expect(field(page, "Name")).toHaveValue("name alpha");
      await expect(field(page, "Note")).toHaveValue("note alpha");
      await page.keyboard.press("Escape");
      await expect(editor(page)).toBeHidden();
    }
  });

  test(`WANN-09: an Escape that is held warns in ${layout} and discards nothing @all`, async ({ page, web }) => {
    await stands(page, web);
    await resizeWindow(page, width, height);
    await drafts(page, { Name: "draft" });
    await loses(page);
    // Every press after the first is a repeat until the key is let go.
    for (let held = 0; held < 4; held += 1) {
      await page.keyboard.down("Escape");
    }
    await page.keyboard.up("Escape");
    await expect(error(page)).toHaveText(WARNING);
    await expect(field(page, "Name")).toHaveValue("draft");
    await page.keyboard.press("Escape");
    await expect(editor(page)).toBeHidden();
  });

  test(`WANN-09: closing ${layout} after a save that failed saves again, and warns when that fails too @all`, async ({ page, web }) => {
    await stands(page, web);
    await resizeWindow(page, width, height);
    await drafts(page, { Name: "draft" });
    await page.keyboard.press("Enter");
    await tell(page, [result((await saves(page)).at(-1)?.id, FAILED)]);
    await expect(error(page)).toHaveText("Name not saved: Not connected");
    await expect(unsaved(page, "Name")).toHaveText("Not saved");
    await page.keyboard.press("Escape");
    expect(await saves(page)).toHaveLength(2);
    // The keyboard stays until it is known whether the editor does.
    await expect(editor(page).locator(":focus")).toHaveCount(1);
    await tell(page, [result((await saves(page)).at(-1)?.id, FAILED)]);
    await expect(error(page)).toHaveText(`Name not saved: Not connected\n${WARNING}`);
    await page.keyboard.press("Escape");
    await expect(editor(page)).toBeHidden();
    await expect(terminal(page)).toBeFocused();
    expect(await saves(page)).toHaveLength(2);
  });

  test(`WANN-10: ${layout} of a session that is removed stays with unsaved text, read-only, until the user closes it @all`, async ({ page, web }) => {
    await stands(page, web);
    await resizeWindow(page, width, height);
    await drafts(page, { Note: "text to keep" });
    await tell(page, [{ type: "sessions", rows: [], gone: ["alpha"], complete: true }, selection("beta")]);
    await expect(error(page)).toHaveText(GONE);
    await expect(heading(page)).toHaveText("name alpha • title alpha");
    const note = field(page, "Note");
    await expect(note).toHaveValue("text to keep");
    await expect(note).toBeFocused();
    await expect(unsaved(page, "Note")).toHaveText("Not saved");
    for (const name of NAMES) {
      await expect(field(page, name)).not.toBeEditable();
    }
    await expect(picker(page)).toHaveAttribute("aria-disabled", "true");
    // Playwright does not click what is disabled unless it is told to.
    await swatch(page, "red").click({ force: true });
    await expect(colour(page)).toHaveText("none");
    await expect(revert(page)).toHaveCount(0);
    // The text can be selected, and neither changed nor given up by a key.
    await note.focus();
    await page.keyboard.press("ControlOrMeta+a");
    await page.keyboard.type("x");
    await page.keyboard.press("Control+r");
    await expect(note).toHaveValue("text to keep");
    expect(await note.evaluate(({ value, selectionStart, selectionEnd }: HTMLTextAreaElement) => value.slice(selectionStart, selectionEnd))).toBe("text to keep");
    await page.screenshot({ path: test.info().outputPath("gone.png") });
    // Leaving a field tries nothing. Closing warns first.
    await field(page, "Name").focus();
    await page.keyboard.press("Escape");
    await expect(error(page)).toHaveText(`${GONE}\n${WARNING}`);
    await page.keyboard.press("Escape");
    await expect(editor(page)).toBeHidden();
    expect(await saves(page)).toEqual([]);
  });

  test(`WANN-10: ${layout} of a session that is removed ${editor === sheet ? "closes" : "follows the selection"} without unsaved text @all`, async ({ page, web }) => {
    await stands(page, web);
    await resizeWindow(page, width, height);
    await drafts(page, {});
    await tell(page, [{ type: "sessions", rows: [], gone: ["alpha"], complete: true }, selection("beta")]);
    if (editor === sheet) {
      await expect(sheet(page)).toBeHidden();
    } else {
      await expect(heading(page)).toHaveText("name beta • title beta");
      await expect(field(page, "Name")).toHaveValue("name beta");
      await expect(field(page, "Name")).toBeEditable();
    }
    await expect(error(page)).toBeHidden();
    expect(await saves(page)).toEqual([]);
  });
}

test("WANN-09: a session whose annotations cannot be changed says why, and a draft of it can be saved once they can @all", async ({ page, web }) => {
  await stands(page, web);
  await drafts(page, { Name: "draft" });
  await tell(page, [rows("alpha", { annotate: "Not connected" })]);
  await expect(error(page)).toHaveText("Not connected");
  await expect(field(page, "Name")).toHaveValue("draft");
  await expect(field(page, "Name")).not.toBeEditable();
  await expect(unsaved(page, "Name")).toHaveText("Not saved");
  await field(page, "Note").focus();
  expect(await saves(page)).toEqual([]);
  await tell(page, [sessions(ROWS)]);
  await expect(error(page)).toBeHidden();
  await expect(field(page, "Name")).toBeEditable();
  await page.keyboard.press("Escape");
  expect(await saves(page)).toMatchObject([{ session: "alpha", name: "draft" }]);
  await stores(page);
  await expect(drawer(page)).toBeHidden();
});

test("WANN-10: crossing the width threshold keeps the session, the field, every draft and what is said of them @all", async ({ page, web }) => {
  await stands(page, web);
  await drafts(page, { Name: "one", Note: "two" });
  const crosses = async (at: () => Promise<void>) => {
    for (const { editor, width, height } of [...LAYOUTS].reverse()) {
      await resizeWindow(page, width, height);
      await expect(editor(page)).toBeVisible();
      await expect(heading(page)).toHaveText("name alpha • title alpha");
      await expect(field(page, "Name")).toHaveValue("one");
      await expect(field(page, "Note")).toHaveValue("two");
      await at();
    }
  };
  // `fill` left the name, which was saved.
  await tell(page, [result((await saves(page)).at(-1)?.id, FAILED)]);
  await crosses(() => expect(field(page, "Note")).toBeFocused());
  await expect(unsaved(page, "Name")).toHaveText("Not saved");
  // On each of its stops, and with nothing of it sent.
  await loses(page);
  await field(page, "Name").focus();
  await crosses(() => expect(field(page, "Name")).toBeFocused());
  await picker(page).focus();
  await crosses(() => expect(picker(page)).toBeFocused());
  await page.keyboard.press("Escape");
  await crosses(() => expect(error(page)).toHaveText(`Name not saved: Not connected\n${WARNING}`));
  for (const name of NAMES) {
    await expect(unsaved(page, name)).toHaveText("Not saved");
  }
  await returns(page, rows("alpha"));
  await crosses(() => expect(error(page)).toHaveText(GONE));
  expect(await saves(page)).toEqual([]);
});

test("WANN-09: at ten minutes only the draft is left, unseen, and the editor is there with it once the page is connected @all", async ({ page, web, used, browserName }) => {
  const [stored, draft] = ["Garnet stored", "a draft of the user's"];
  used.sessionText(stored);
  used.sessionText(draft);
  await stands(page, web);
  await tell(page, [rows("alpha", { name: stored, note: stored, title: stored })]);
  await drafts(page, { Note: draft });
  const holds = async () => ({
    document: await written(page, [stored, draft]),
    memory: browserName === "chromium" ? await remembered(page, [stored, draft]) : [],
  });
  const heard = await page.evaluate(() => Date.now());
  await loses(page);
  await page.clock.runFor(heard + KEPT - 1 - (await page.evaluate(() => Date.now())));
  expect(await written(page, [stored, draft])).toEqual([stored, draft]);
  // Not by its name, of which Playwright's own search by names would keep a copy in the browser.
  await expect(page.locator("#annotations-drawer")).toBeVisible();
  await page.clock.runFor(1);
  await expect(drawer(page)).toBeHidden();
  expect(await holds()).toEqual({ document: [], memory: browserName === "chromium" ? [draft] : [] });

  await returns(page, rows("alpha", { name: "theirs", note: "their note" }));
  await expect(drawer(page)).toBeVisible();
  await expect(heading(page)).toHaveText("theirs • title alpha");
  await expect(field(page, "Name")).toHaveValue("theirs");
  await expect(field(page, "Note")).toHaveValue(draft);
  await expect(unsaved(page, "Note")).toHaveText("Not saved");
  expect(await saves(page)).toEqual([]);

  // It is lost for as long again, and its session is removed meanwhile.
  await loses(page);
  await page.clock.runFor(KEPT);
  await returns(page, rows("alpha"), "beta");
  await expect(error(page)).toHaveText(GONE);
  await expect(heading(page)).toBeEmpty();
  await expect(field(page, "Note")).toHaveValue(draft);
  await expect(field(page, "Note")).not.toBeEditable();

  // A page that its user leaves keeps nothing. It is emptied first: the
  // test's own trace keeps what a field showed last in the page's memory.
  await loses(page);
  await page.clock.runFor(KEPT);
  expect(await holds()).toEqual({ document: [], memory: browserName === "chromium" ? [draft] : [] });
  await page.evaluate(() => void window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true })));
  expect(await holds()).toEqual({ document: [], memory: [] });
});

test("WANN-09: a draft outlives ten minutes without a web monitor, on a phone too, and is stored once the user closes the editor", async ({ page, context, web, clocks, used }) => {
  const draft = "typed before the loss";
  used.sessionText(draft);
  await watched(page);
  await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  await terminal(page).focus();
  await drafts(page, { Name: draft });
  await context.setOffline(true);
  await cut(page);
  await waits(page);
  const until = (await lastHeard(page)) + KEPT;
  for (let left = until - (await page.evaluate(() => Date.now())); left > 0; left -= 60_000) {
    await clocks.advance(Math.min(left, 60_000));
  }
  await expect(sheet(page)).toBeHidden();
  expect(await written(page, [draft])).toEqual([]);
  await context.setOffline(false);
  await drawing(clocks, "the web view again", async () => ((await sheet(page).isVisible()) ? true : undefined));
  await expect(field(page, "Name")).toHaveValue(draft);
  await expect(unsaved(page, "Name")).toHaveText("Not saved");
  await expect(heading(page)).toHaveText("Fixture");
  await clocks.advance(FRAME);
  await page.keyboard.press("Escape");
  await drawing(clocks, "the sheet closed", async () => ((await sheet(page).isHidden()) ? true : undefined));
  await expect(page.locator("#strip-label")).toHaveText(`${draft} • Fixture`);
});
