// WUI-11 and WLOSS-04 at the Page layer (#1398): the composer. Every
// expectation is written from those two rows, from resolutions #241
// ("Composer"), #1015 (items 6, 10, 23 and 29), #1136 (item 11) and #1139
// (item 29), and from the prototypes that they name, whose words the
// composer has.
//
// Programs, sessions and pairings are real where a text reaches a session
// or a connection is lost and made again. The test feeds the page where it
// must know the moment at which the page is told something. The simulated
// finger and on-screen keyboard are Chromium's alone: no real phone has a
// part in it. That a page which is emptied keeps the draft, and one that is
// left does not, is emptied.spec.ts's and leaving.spec.ts's.
import type { Page } from "@playwright/test";
import { connected, cut, waits, watched } from "../attempts";
import { NOT_CONNECTED, NOT_DRIVEN, composer, composes, field, press } from "../composing";
import { choose, shows } from "../drawn";
import { PREFERENCES, asked, fed, feed, row, sessions, tell } from "../fed";
import { given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { pastes } from "../input-method";
import { another, pair, signedIn } from "../pairing";
import { KEYBOARD, PHONE, Touch, middle, onScreenKeyboard, takesText } from "../phone";
import { Program } from "../program";
import { resizeWindow } from "../room";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

/** The prefix of a program that asks for pastes in brackets, and what it then gets of `text`. */
const BRACKETS = "\x1b[?2004h";
const bracketed = (text: string) => `\x1b[200~${text}\x1b[201~`;

const LIVE = { view: "live", control: "controlling", message: null, older_omitted: false };
const PLACEHOLDER = { view: "placeholder", control: "not_controlling", message: "This session is not controlled here.", older_omitted: false };

/** The keyboard focus of `page`, as the ID of what has it. */
const focus = (page: Page) => page.evaluate(() => document.activeElement?.id);

/** The texts that a page of `fed` or `given` sent as pastes, in order. */
const inserted = async (page: Page) => (await asked(page, "part")).map(({ text }) => text);

/** Takes `page` through every way, by the button `name`, and returns the texts that it showed. */
async function goes(page: Page, name: "Back" | "Forward"): Promise<string[]> {
  const texts: string[] = [];
  while ((await press(page, name).getAttribute("aria-disabled")) === "false" && texts.length < 10) {
    await press(page, name).click();
    texts.push(await field(page).inputValue());
  }
  return texts;
}

/** Opens the page of `web` with a live session on a socket of the test's, which it has drawn. */
async function live(page: Page, web: WebMonitor): Promise<void> {
  await given(page, web, "live session");
  await page.clock.runFor(100);
}

test("WUI-11: Insert pastes the text once, with no Enter after it, into the session shown @all", async ({ page, web, clocks, used }, info) => {
  const program = await shown(page, web, clocks, used);
  await composes(page);
  await expect(press(page, "Insert")).toBeEnabled();
  await page.keyboard.type("first line\n  second\n\nlast\n\n");
  await page.screenshot({ path: info.outputPath("wide.png") });
  expect(await program.got()).toBe("");
  await press(page, "Insert").click();
  await expect(composer(page)).toBeHidden();
  let all = "first line\r  second\r\rlast";
  await program.gets(all);
  // The keyboard is the session's again.
  await page.keyboard.type("k");
  all += "k";
  await program.gets(all);

  // One paste, for a program that asked to be told of each.
  await program.writes(`${BRACKETS}asked`);
  await shows(page, clocks, "asked");
  await composes(page);
  await expect(field(page)).toHaveValue("");
  await page.keyboard.type("one\ntwo\n");
  await press(page, "Insert").click();
  all += bracketed("one\rtwo");
  await program.gets(all);

  // With nothing to insert it closes, and the session gets nothing.
  await composes(page);
  await press(page, "Insert").click();
  await expect(composer(page)).toBeHidden();
  await page.keyboard.type("z");
  await program.gets(`${all}z`);
});

test("WUI-11: Cancel keeps the draft, each session has its own earlier inserts, and a reload ends them all @all", async ({ page, web, clocks, used }) => {
  for (const text of ["draft of mine", "inserted in Fixture", "inserted in Other"]) {
    used.sessionText(text);
  }
  const program = await shown(page, web, clocks, used);
  const other = await Program.start(web, "Other", used);
  await other.writes("other");
  await composes(page);
  await field(page).fill("inserted in Fixture");
  await press(page, "Insert").click();
  await program.gets("inserted in Fixture");
  await composes(page);
  await field(page).fill("draft of mine");
  await press(page, "Cancel").click();
  await expect(composer(page)).toBeHidden();

  await choose(page, "Other");
  await shows(page, clocks, "other");
  await composes(page);
  // The draft is there, and nothing that was inserted into the other session.
  await expect(field(page)).toHaveValue("draft of mine");
  expect(await goes(page, "Back")).toEqual([]);
  await field(page).fill("inserted in Other");
  await press(page, "Insert").click();
  await other.gets("inserted in Other");
  await composes(page);
  expect(await goes(page, "Back")).toEqual(["inserted in Other"]);
  expect(await goes(page, "Forward")).toEqual([""]);
  await field(page).fill("draft of mine");
  await press(page, "Cancel").click();

  await choose(page, "Fixture");
  await shows(page, clocks, "ready");
  await composes(page);
  expect(await goes(page, "Back")).toEqual(["inserted in Fixture"]);
  expect(await goes(page, "Forward")).toEqual(["draft of mine"]);

  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "ready");
  await composes(page);
  await expect(field(page)).toHaveValue("");
  expect(await goes(page, "Back")).toEqual([]);
  const stored = await page.evaluate(() => localStorage.length + sessionStorage.length);
  expect(stored).toBe(0);
  expect(await program.got()).toBe("inserted in Fixture");
});

for (const layout of [
  { name: "wide", width: 1280, height: 720, outside: { x: 1240, y: 600 } },
  { name: "phone", ...PHONE, outside: { x: 100, y: 60 } },
]) {
  test(`WUI-11: each way to close the composer keeps what is in it and inserts nothing: ${layout.name} @all`, async ({ page, web }) => {
    await live(page, web);
    const ways: Record<string, () => Promise<void>> = {
      Close: () => press(page, "Close").click(),
      Cancel: () => press(page, "Cancel").click(),
      Escape: () => page.keyboard.press("Escape"),
      "a tap outside": () => page.mouse.click(layout.outside.x, layout.outside.y),
    };
    let text = "";
    for (const [way, closes] of Object.entries(ways)) {
      await resizeWindow(page, 1280, 720);
      await composes(page);
      await resizeWindow(page, layout.width, layout.height);
      await expect(composer(page)).toHaveAttribute("aria-modal", "true");
      await expect(field(page)).toHaveValue(text);
      await field(page).focus();
      await page.keyboard.press("ControlOrMeta+End");
      await page.keyboard.type(`${way}\n`);
      text += `${way}\n`;
      await closes();
      await expect(composer(page), way).toBeHidden();
      await expect(page.locator("#scrim")).toBeHidden();
      await expect(page.getByRole("textbox", { name: "Terminal input" })).toBeFocused();
      // The document holds the text only while the composer is open.
      await expect(page.locator("#compose-text")).toHaveValue("");
    }
    expect(await inserted(page)).toEqual([]);
  });
}

test("WUI-11: the composer is used by the keyboard alone, and Tab stays in it @all", async ({ page, web }) => {
  await live(page, web);
  const open = async () => {
    await page.locator("#compose").focus();
    await page.keyboard.press("Enter");
    // The Enter that opened it is not written in it.
    await expect(field(page)).toBeFocused();
  };
  await open();
  await expect(field(page)).toHaveValue("");
  await page.keyboard.type("echo one\necho two");
  for (const stop of ["compose-back", "compose-forward", "compose-cancel", "compose-insert", "close-compose", "compose-text"]) {
    await page.keyboard.press("Tab");
    expect(await focus(page)).toBe(stop);
  }
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Shift+Tab");
  expect(await focus(page)).toBe("compose-insert");
  await page.keyboard.press("Enter");
  await expect(composer(page)).toBeHidden();
  expect(await inserted(page)).toEqual(["echo one\necho two"]);

  await open();
  await page.keyboard.type("draft");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Space");
  await expect(field(page)).toHaveValue("echo one\necho two");
  // Back leads nowhere now, and keeps the keyboard.
  await expect(press(page, "Back")).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Space");
  expect(await focus(page)).toBe("compose-back");
  await expect(field(page)).toHaveValue("echo one\necho two");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(field(page)).toHaveValue("draft");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(composer(page)).toBeHidden();
  expect(await focus(page)).toBe("compose");
  expect(await inserted(page)).toEqual(["echo one\necho two"]);
});

test("WUI-11: a text that cannot be sent stays in the composer, and the user is told why @all", async ({ page, web }) => {
  await live(page, web);
  const said = page.locator("#said");
  await composes(page);
  await field(page).fill(`${"x".repeat(1_048_576)}y`);
  await press(page, "Insert").click();
  await expect(said).toHaveText("Paste not sent: it is over the limit of 1 MiB");
  await expect(said).toBeInViewport({ ratio: 1 });
  await expect(composer(page)).toBeVisible();
  expect(await inserted(page)).toEqual([]);
  // A paste whose parts wait for their acknowledgement.
  await press(page, "Cancel").click();
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await pastes(page, "p".repeat(1_000_000));
  const { length } = await inserted(page);
  expect(length).toBe(8);
  await composes(page);
  await field(page).fill("after it");
  await press(page, "Insert").click();
  await expect(said).toHaveText("Paste not sent: another paste is under way");
  await expect(field(page)).toHaveValue("after it");
  expect(await goes(page, "Back")).toEqual([]);
  expect((await inserted(page)).length).toBe(length);
});

test("WUI-11: by a finger, with the on-screen keyboard up, the text is written, inserted and kept", async ({ page, web }, info) => {
  await live(page, web);
  await tell(page, [
    { ...PREFERENCES, key_row: ["sessions.large", "web.compose", "web.font_smaller", "web.font_larger", "web.settings"] },
    sessions([row("1", { title: "Fixture" })]),
  ]);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  const tap = async (selector: string) => touch.taps(await middle(page, selector));
  const open = async () => {
    await tap("#key-compose");
    await expect(field(page)).toBeFocused();
    await onScreenKeyboard(page, KEYBOARD);
  };
  await open();
  await page.keyboard.type("tail -f \\\n  access.log\n");
  await page.screenshot({ path: info.outputPath("phone-keyboard.png") });
  // Everything of it is above the keyboard, each button large enough for a thumb, and all four in one line.
  const lines = new Set<number>();
  for (const id of ["compose-text", "compose-back", "compose-forward", "compose-cancel", "compose-insert"]) {
    const box = await page.locator(`#${id}`).boundingBox();
    if (!box) {
      throw new Error(`${id} is not to be seen`);
    }
    expect(box.y + box.height, id).toBeLessThanOrEqual(PHONE.height - KEYBOARD);
    expect(box.x + box.width, id).toBeLessThanOrEqual(PHONE.width);
    if (id !== "compose-text") {
      expect(box.height, id).toBeGreaterThanOrEqual(44);
      lines.add(box.y);
    }
  }
  expect(lines.size).toBe(1);
  // An iPhone zooms in on a field with a smaller font.
  await expect(field(page)).toHaveCSS("font-size", "16px");
  await tap("#compose-insert");
  await expect(composer(page)).toBeHidden();
  expect(await inserted(page)).toEqual(["tail -f \\\n  access.log"]);
  // Closing it does not bring the keyboard up.
  expect(await takesText(page)).toBe(false);
  await onScreenKeyboard(page, 0);

  await open();
  await page.keyboard.type("kept");
  await tap("#compose-back");
  await expect(field(page)).toHaveValue("tail -f \\\n  access.log");
  // The keyboard stays up while the user goes through the texts.
  expect(await takesText(page)).toBe(true);
  await tap("#compose-forward");
  await onScreenKeyboard(page, 0);
  await page.screenshot({ path: info.outputPath("phone.png") });
  await tap("#compose-cancel");
  await expect(composer(page)).toBeHidden();
  expect(await takesText(page)).toBe(false);
  await open();
  await expect(field(page)).toHaveValue("kept");
  // A key row that has no such button does not show it.
  await tap("#compose-cancel");
  await tell(page, [PREFERENCES]);
  await expect(page.locator("#key-compose")).toBeHidden();
});

/** `page` is connected again, on its own clock, and its web monitor answers. */
async function returns(page: Page, clocks: Clocks): Promise<void> {
  await expect
    .poll(async () => {
      await clocks.advance(20);
      return page.locator("#lost").isHidden();
    }, { intervals: [10, 50] })
    .toBe(true);
  await connected(page);
}

test("WLOSS-04: the draft and the earlier inserts survive a loss and are changed meanwhile, and Insert waits for the session, also on the take control screen @all", async ({ page, context, browser, web, clocks, used }, info) => {
  await watched(page);
  const program = await shown(page, web, clocks, used);
  await composes(page);
  await field(page).fill("inserted before");
  await press(page, "Insert").click();
  await program.gets("inserted before");
  await composes(page);
  await page.keyboard.type("draft");
  await press(page, "Insert").focus();

  await context.setOffline(true);
  await cut(page);
  await waits(page);
  await expect(composer(page)).toContainText(NOT_CONNECTED);
  await expect(press(page, "Insert")).toBeDisabled();
  // It had the keyboard, which is still in the composer.
  await expect(press(page, "Cancel")).toBeFocused();
  await field(page).focus();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(", changed\nmeanwhile");
  await page.screenshot({ path: info.outputPath("lost.png") });
  expect(await goes(page, "Back")).toEqual(["inserted before"]);
  await page.keyboard.type("!");
  expect(await goes(page, "Forward")).toEqual(["draft, changed\nmeanwhile"]);
  // It is opened and closed as before the loss.
  await press(page, "Cancel").click();
  await composes(page);
  await expect(field(page)).toHaveValue("draft, changed\nmeanwhile");

  await context.setOffline(false);
  await returns(page, clocks);
  await expect(composer(page)).toBeVisible();
  await expect(field(page)).toHaveValue("draft, changed\nmeanwhile");
  await shows(page, clocks, "ready");
  await expect(press(page, "Insert")).toBeEnabled();
  await expect(composer(page)).not.toContainText("The text is kept");
  // Nothing was sent by itself.
  expect(await program.got()).toBe("inserted before");
  await press(page, "Insert").click();
  await program.gets("inserted beforedraft, changed\rmeanwhile");

  // Another browser takes the session while this one is away.
  await composes(page);
  await page.keyboard.type("second draft");
  await context.setOffline(true);
  await cut(page);
  await waits(page);
  const second = await another(browser, clocks);
  await pair(second, web, clocks, used);
  await choose(second, "Fixture");
  await shows(second, clocks, "ready");
  await context.setOffline(false);
  await returns(page, clocks);
  await expect(page.locator("#take-control")).toBeVisible();
  await expect(composer(page)).toContainText(NOT_DRIVEN);
  await expect(press(page, "Insert")).toBeDisabled();
  await expect(field(page)).toHaveValue("second draft");
  await page.screenshot({ path: info.outputPath("take-control.png") });
  await field(page).focus();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(", kept");
  expect(await goes(page, "Back")).toEqual(["draft, changed\nmeanwhile", "inserted before!"]);
  expect(await goes(page, "Forward")).toEqual(["draft, changed\nmeanwhile", "second draft, kept"]);
  await press(page, "Cancel").click();
  await page.getByRole("button", { name: "Take control" }).click();
  await shows(page, clocks, "ready");
  await composes(page);
  await expect(press(page, "Insert")).toBeEnabled();
  await press(page, "Insert").click();
  await program.gets("inserted beforedraft, changed\rmeanwhilesecond draft, kept");
  await second.context().close();
});

test("WLOSS-04: connected again, Insert waits until the session is on the page @all", async ({ page, web }) => {
  const told = (session: string, rest: object) => ({ type: "selection", session, ...rest });
  const rows = sessions([row("1", { title: "Fixture" }), row("2", { title: "Other" })]);
  const show = (restoration: number, session: string) => ({ type: "show", restoration, session, columns: 60, rows: 10 });
  await fed(page, web, [PREFERENCES, rows, told("1", LIVE)]);
  const insert = press(page, "Insert");
  await composes(page);
  await page.keyboard.type("draft");
  await expect(insert).toBeDisabled();
  await expect(composer(page)).toContainText(NOT_DRIVEN);
  await tell(page, [show(1, "1")]);
  await page.clock.runFor(100);
  await expect(insert).toBeEnabled();

  await page.evaluate(() => ends());
  await expect(composer(page)).toContainText(NOT_CONNECTED);
  await feed(page, [PREFERENCES, rows, told("1", LIVE)]);
  await expect(page.locator("#lost")).toBeHidden();
  await expect(composer(page)).toContainText(NOT_DRIVEN);
  await expect(insert).toBeDisabled();
  await tell(page, [show(1, "1")]);
  await page.clock.runFor(100);
  await expect(insert).toBeEnabled();

  // What else can stand in the session's place, and another session on its way.
  for (const [at, rest] of [
    PLACEHOLDER,
    { ...PLACEHOLDER, view: "history", control: "history", message: "Failed" },
    { ...PLACEHOLDER, view: "empty", control: null, message: "Starting" },
    { ...PLACEHOLDER, view: "too_large", control: "controlling", message: "This session's screen is too large to show here" },
  ].entries()) {
    await tell(page, [told("1", rest)]);
    await expect(insert, rest.view).toBeDisabled();
    await expect(field(page)).toHaveValue("draft");
    await tell(page, [told("2", LIVE)]);
    await expect(insert).toBeDisabled();
    await tell(page, [show(2 + at, "2")]);
    await page.clock.runFor(100);
    await expect(insert).toBeEnabled();
  }
  expect(await inserted(page)).toEqual([]);
  await insert.click();
  expect(await inserted(page)).toEqual(["draft"]);
  expect(await asked(page, "paste")).toMatchObject([{ session: "2" }]);
});
