// A pairing that a paired web view starts (#1360): WSIGN-04 for a pairing
// started in a web view, and WSIGN-08. A user chooses Pair a browser in
// Settings, the new browser enters the code, both show the same check
// number, and only the approval in a web view of the browser that started
// the pairing admits the new one. Each expectation is written from those
// rows, from resolution #236, items 4 to 8, resolution #1015, items 31 to
// 34, and resolution #1139, items 9 and 29.
//
// The web monitor is real, and so is each browser: every one is a browser
// context of its own, with its own key.
import type { Page } from "@playwright/test";
import { cut, watched } from "../attempts";
import { stored } from "../blanket";
import { PREFERENCES, asked, fed, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { cards, dialog, passes, settings, starts } from "../paired";
import {
  ASK_EVERY,
  SUGGESTED,
  another,
  answered,
  approve,
  checkNumber,
  enterCode,
  keptRecords,
  pair,
  paste,
  shownCode,
  signedIn,
  statusAnswers,
} from "../pairing";
import { PHONE } from "../phone";
import type { WebMonitor } from "../web-monitor";

const MINUTE = 60_000;

/** What the page says of what just happened, for as long as a toast stays. */
const said = (page: Page) => page.locator("#said");

/** The address that a browser at `localhost` is paired at. */
const here = (web: WebMonitor) => web.address.slice(0, -1);

/** The name that the first paired browser of `web` has. */
async function firstName(web: WebMonitor): Promise<string> {
  const [{ name }] = await web.paired();
  return name as string;
}

/** The ways a user enters the code `ABCD EFGH`, and approves the browser. */
const WAYS = [
  { how: "typed with a space", typed: (code: string) => code, press: "click", name: undefined },
  {
    how: "typed with a hyphen",
    typed: (code: string) => code.replace(" ", "-"),
    press: "keys",
    name: "My phone",
  },
  {
    how: "typed in lower case",
    typed: (code: string) => code.replace(" ", "").toLowerCase(),
    press: "keys",
    name: undefined,
  },
  { how: "pasted", typed: undefined, press: "click", name: "Büro-Laptop" },
] as const;

for (const { how, typed, press, name } of WAYS) {
  test(`WSIGN-04 a code of a web view's pairing, ${how}, pairs the browser once it is approved there @all`, async ({
    page,
    browser,
    web,
    clocks,
    used,
    browserName,
  }) => {
    await pair(page, web, clocks, used);
    const starter = await firstName(web);
    const fresh = await another(browser, clocks);
    await fresh.goto(web.address);
    await expect(fresh.getByRole("heading", { name: "Pair this browser" })).toBeVisible();

    await settings(page, "Paired browsers");
    const code = await starts(page, used);
    const [cancel, approval] = ["Cancel", "Approve"].map((button) =>
      dialog(page).getByRole("button", { name: button, exact: true }),
    );
    // Cancel is chosen at the start, and nothing can be approved yet.
    await expect(cancel).toBeFocused();
    await expect(approval).toBeDisabled();
    await expect(dialog(page).locator("#pair-address")).toHaveText(here(web));
    await expect(dialog(page).locator("#pair-left")).toHaveText("It works for 2:00 more.");
    await expect(dialog(page).getByRole("status")).toHaveText("Waiting for a browser to enter the code.");

    if (typed) {
      await enterCode(fresh, typed(code));
    } else {
      await expect(fresh.locator("#pairing .box").first()).toBeFocused();
      await paste(fresh, `  ${code}\n`);
      await fresh.keyboard.press("Enter");
    }

    // Both sides show the same six digits, each by its own reckoning and as
    // text. The new browser says where its approval is waited for, and the
    // dialog says the address that the new browser used.
    const number = await checkNumber(fresh, starter);
    await expect(dialog(page).locator("#pair-number")).toHaveText(number);
    await expect(dialog(page).getByText(number, { exact: true })).toBeVisible();
    await expect(dialog(page).getByRole("status")).toHaveText(
      `A browser entered the code at ${here(web)}. Its check number is ${number}.`,
    );
    await expect(dialog(page).locator("#pair-code")).toHaveText("");
    const field = dialog(page).getByRole("textbox", { name: "Name" });
    await expect(field).toHaveValue(SUGGESTED[browserName]);
    // Cancel is still the one that is chosen.
    await expect(cancel).toBeFocused();
    await expect(approval).toBeEnabled();

    // Entering the code admits nobody, however long the browser asks.
    const answers = statusAnswers(fresh);
    await answered(clocks, answers, "waiting");
    expect((await web.paired()).length).toBe(1);
    expect(await keptRecords(fresh)).toBe(0);
    await expect(fresh.locator("#terminal")).toBeHidden();

    if (press === "click") {
      if (name !== undefined) {
        await field.fill(name);
      }
      await approval.click();
    } else {
      // By the keyboard alone, from Cancel: back to the name, on to Approve.
      if (name !== undefined) {
        await page.keyboard.press("Shift+Tab");
        await expect(field).toBeFocused();
        await page.keyboard.press("ControlOrMeta+a");
        await page.keyboard.type(name);
        await page.keyboard.press("Tab");
        await expect(cancel).toBeFocused();
      }
      await page.keyboard.press("Tab");
      await expect(approval).toBeFocused();
      await page.keyboard.press("Enter");
    }
    const paired = name ?? SUGGESTED[browserName];
    await expect(dialog(page)).toBeHidden();
    await expect(said(page)).toHaveText("The browser is paired.");
    await answered(clocks, answers, "paired");
    await signedIn(fresh);
    expect(answers.results.slice(0, -1).every((result) => result === "waiting")).toBe(true);
    const browsers = await web.paired();
    expect(browsers.map((one) => one.name)).toEqual([starter, paired]);
    expect(browsers[1].address).toBe(here(web));
    // Settings are there again, and list the new browser.
    await expect(page.locator("#browsers > li")).toHaveCount(2);
    await expect(page.locator("#browsers-summary")).toHaveText("2 paired browsers, 2 connected");
    // Neither the code nor the check number is kept by the browser that showed them.
    const kept = (await stored(page.context(), web)).join("\n");
    for (const shown of [code, code.replace(" ", ""), number, number.replace(" ", "")]) {
      expect(kept).not.toContain(shown);
      expect(page.url()).not.toContain(shown);
    }
    await fresh.context().close();
  });
}

test("WSIGN-04 in a web view Enter alone admits nobody, and neither does Escape, a tap outside or another code @all", async ({
  page,
  browser,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const starter = await firstName(web);
  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);
  await settings(page, "Paired browsers");

  const ways = [
    () => page.keyboard.press("Enter"),
    () => page.keyboard.press("Escape"),
    () => page.locator("#scrim").click({ position: { x: 10, y: 10 } }),
    () => page.getByRole("dialog", { name: "Pair a browser" }).getByRole("button", { name: "Close" }).click(),
  ];
  for (const [at, closes] of ways.entries()) {
    const code = await starts(page, used);
    if (at === 0) {
      // Another code than the one shown.
      const reversed = [...code].reverse().join("");
      const wrong = reversed === code ? "2345 6789" : reversed;
      used.pairingCode(wrong);
      await enterCode(fresh, wrong);
      await expect(fresh.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
      await expect(dialog(page).locator("#pair-code")).toHaveText(code);
    }
    await enterCode(fresh, code);
    const number = await checkNumber(fresh, starter);
    await expect(dialog(page).locator("#pair-number")).toHaveText(number);

    await closes();
    await expect(dialog(page)).toBeHidden();
    await expect(said(page)).toHaveText("No browser was paired: it was cancelled.");
    // Settings stay open under it, with the keyboard where it was.
    await expect(page.locator("#settings-panel")).toBeVisible();
    await expect(page.getByRole("tab", { name: "Paired browsers", exact: true })).toBeFocused();
    await clocks.advance(ASK_EVERY);
    await expect(fresh.locator("#pairing-said")).toHaveText(/^The pairing ended/);
    await expect(fresh.locator("#pairing .box").first()).toBeFocused();
    expect((await web.paired()).length).toBe(1);
    expect(await keptRecords(fresh)).toBe(0);
    // The code is worth nothing now.
    await enterCode(fresh, code);
    await expect(fresh.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
  }
  await fresh.context().close();
});

test("WSIGN-04 a web view's pairing left unanswered ends at five minutes, and both sides say so @all", async ({
  page,
  browser,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const starter = await firstName(web);
  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);
  await settings(page, "Paired browsers");
  const code = await starts(page, used);
  const answers = statusAnswers(fresh);
  await enterCode(fresh, code);
  const number = await checkNumber(fresh, starter);
  await expect(dialog(page).locator("#pair-number")).toHaveText(number);

  // A millisecond before the five minutes are over the browser still waits,
  // and the dialog still offers to approve it.
  await passes(clocks, 5 * MINUTE - 1);
  await expect.poll(() => answers.results.length).toBeGreaterThan(0);
  expect(answers.results.every((result) => result === "waiting")).toBe(true);
  await expect(fresh.locator("#pairing-said")).toHaveText(`Waiting for approval in ${starter}`);
  await expect(dialog(page).locator("#pair-number")).toHaveText(number);
  await expect(said(page)).toHaveText("");

  await clocks.advance(1);
  await expect(dialog(page)).toBeHidden();
  await expect(said(page)).toHaveText("No browser was paired: nobody approved the browser within five minutes.");
  await answered(clocks, answers, "unanswered");
  await expect(fresh.locator("#pairing-said")).toHaveText(/^The time to approve this browser ran out/);
  expect((await web.paired()).length).toBe(1);
  await fresh.context().close();
});

test("WSIGN-04 a code that nobody enters ends at two minutes, and the dialog counts them down", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  await settings(page, "Paired browsers");
  await starts(page, used);
  await passes(clocks, 61_000);
  await expect(dialog(page).locator("#pair-left")).toHaveText("It works for 0:59 more.");
  await passes(clocks, 59_000 - 1);
  await expect(dialog(page).locator("#pair-left")).toHaveText("It works for 0:01 more.");
  await expect(dialog(page)).toBeVisible();
  await clocks.advance(1);
  await expect(dialog(page)).toBeHidden();
  await expect(said(page)).toHaveText("No browser was paired: the code expired.");
});

/** A web view that the test feeds, which is told of a pairing with a code. */
const CODE = { state: "code", address: "http://localhost:7280", code: "7KQ2MZ4T", expires_ms: 120_000 };
const CHECK = {
  state: "check",
  address: "http://localhost:7280",
  check_number: "249807",
  suggested_name: "Safari, iPhone",
};

for (const [layout, viewport] of [
  ["wide", { width: 1280, height: 720 }],
  ["phone", PHONE],
] as const) {
  test(`WSIGN-04 nothing pressed before the check number is drawn approves, and no button moves, in the ${layout} layout`, async ({
    page,
    web,
  }) => {
    await page.setViewportSize(viewport);
    await fed(page, web, [
      PREFERENCES,
      sessions([]),
      { type: "selection", session: null, view: "none", control: null, message: null, older_omitted: false },
      { type: "pairing", pairing: CODE },
    ]);
    const [cancel, approval] = ["Cancel", "Approve"].map((button) =>
      dialog(page).getByRole("button", { name: button, exact: true }),
    );
    await expect(dialog(page).locator("#pair-code")).toHaveText("7KQ2 MZ4T");
    await expect(cancel).toBeFocused();
    const before = [await cancel.boundingBox(), await approval.boundingBox(), await dialog(page).boundingBox()];

    // A press that is on its way to where Approve is while the browser enters the code.
    const { x, y, width, height } = before[1] as { x: number; y: number; width: number; height: number };
    await page.mouse.move(x + width / 2, y + height / 2);
    await page.mouse.down();
    await tell(page, [{ type: "pairing", pairing: CHECK }]);
    await expect(dialog(page).locator("#pair-number")).toHaveText("249 807");
    // The dialog shows the address that the browser used, and a screen reader is told both.
    await expect(dialog(page).locator("#pair-from")).toBeVisible();
    await expect(dialog(page).locator("#pair-from")).toHaveText("http://localhost:7280");
    await expect(dialog(page).getByRole("status")).toHaveText(
      "A browser entered the code at http://localhost:7280. Its check number is 249 807.",
    );
    await page.mouse.up();
    // The dialog is where it was, and so is each button.
    expect([await cancel.boundingBox(), await approval.boundingBox(), await dialog(page).boundingBox()]).toEqual(before);
    // The press left the keyboard nowhere that approves.
    await expect(approval).not.toBeFocused();
    // Enter in the name approves nobody either.
    await dialog(page).getByRole("textbox", { name: "Name" }).press("Enter");
    expect(await asked(page, "pairing_approve")).toEqual([]);

    // A press of Approve that began once the number was shown.
    await approval.click();
    expect(await asked(page, "pairing_approve")).toEqual([
      { type: "pairing_approve", id: expect.any(Number), name: "Safari, iPhone" },
    ]);
    expect(await asked(page, "pairing_cancel")).toEqual([]);
  });
}

test("WSIGN-08 a pairing survives its web view's loss and returns in its browser's web views alone", async ({
  page,
  context,
  browser,
  web,
  clocks,
  used,
}) => {
  await watched(page);
  await pair(page, web, clocks, used);
  const starter = await firstName(web);
  // Another paired browser, with a web view open.
  const rival = await another(browser, clocks);
  await pair(rival, web, clocks, used);
  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);

  await settings(page, "Paired browsers");
  const code = await starts(page, used);
  // No other browser's web view is shown the pairing.
  await expect(dialog(rival)).toBeHidden();

  // The browser that started it loses its network, and its web view its connection.
  await context.setOffline(true);
  await cut(page);
  await expect(page.locator("#lost")).toBeVisible();
  // The dialog shows what it was last told, and asks for nothing.
  await expect(dialog(page).locator("#pair-code")).toHaveText(code);
  await expect(dialog(page).locator("#pair-lost")).toBeVisible();
  for (const button of ["Cancel", "Approve"]) {
    await expect(dialog(page).getByRole("button", { name: button, exact: true })).toBeDisabled();
  }

  // The code keeps its two minutes: most of them pass with no web view of
  // the browser that started the pairing, and the code is still taken.
  await passes(clocks, 100_000);
  await enterCode(fresh, code);
  const number = await checkNumber(fresh, starter);
  // The lost web view was told nothing of it.
  await expect(dialog(page).locator("#pair-code")).toHaveText(code);

  // Closing the dialog now closes it on this page and cancels nothing: the bar flashes.
  await dialog(page).getByRole("button", { name: "Close" }).click();
  await expect(dialog(page)).toBeHidden();
  await expect(page.locator("#lost")).toHaveClass(/flash/);
  await passes(clocks, 4_000);
  await expect(fresh.locator("#pairing-said")).toHaveText(`Waiting for approval in ${starter}`);

  // The network is back, and the web view connects again by itself: it
  // gets the dialog as it stands now, with the check number, and may approve.
  await context.setOffline(false);
  await expect(page.locator("#lost")).toBeHidden();
  await expect(dialog(page).locator("#pair-number")).toHaveText(number);
  await expect(dialog(page).locator("#pair-code")).toHaveText("");
  await expect(dialog(page).locator("#pair-lost")).toBeHidden();
  await expect(dialog(page).getByRole("button", { name: "Approve", exact: true })).toBeEnabled();
  // Another web view of the same paired browser gets it too. The other
  // paired browser's gets none, and nothing of it.
  const second = await context.newPage();
  await second.goto(web.address);
  await signedIn(second);
  await expect(dialog(second).locator("#pair-number")).toHaveText(number);
  await expect(dialog(second).getByRole("status")).toContainText(here(web));
  await expect(dialog(rival)).toBeHidden();
  const others = await rival.content();
  for (const secret of [code, code.replace(" ", ""), number, number.replace(" ", "")]) {
    expect(others).not.toContain(secret);
  }

  // The user approves in the first.
  expect((await web.paired()).length).toBe(2);
  await dialog(page).getByRole("button", { name: "Approve", exact: true }).click();
  await expect(dialog(page)).toBeHidden();
  await expect(dialog(second)).toBeHidden();
  await clocks.advance(ASK_EVERY);
  await signedIn(fresh);
  expect((await web.paired()).length).toBe(3);
  await rival.context().close();
  await fresh.context().close();
});

test("WSIGN-08 a pairing is cancelled when the browser that started it was away five minutes", async ({
  page,
  browser,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const starter = await firstName(web);
  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);
  await settings(page, "Paired browsers");
  const code = await starts(page, used);

  // Its one web view leaves, which the web monitor notes as its last use.
  // The new browser enters the code a minute later.
  await passes(clocks, 4_000);
  const lastUsed = async () => (await web.paired())[0].used as number;
  const before = await lastUsed();
  await page.goto("about:blank");
  await expect.poll(lastUsed).toBeGreaterThan(before);
  await clocks.advance(MINUTE);
  const answers = statusAnswers(fresh);
  await enterCode(fresh, code);
  await checkNumber(fresh, starter);

  // A millisecond before the browser was away five minutes the new browser still waits.
  await clocks.advance(4 * MINUTE - 1);
  await expect.poll(() => answers.results.length).toBeGreaterThan(0);
  expect(answers.results.every((result) => result === "waiting")).toBe(true);
  await expect(fresh.locator("#pairing-said")).toHaveText(`Waiting for approval in ${starter}`);

  await clocks.advance(1);
  await answered(clocks, answers, "ended");
  await expect(fresh.locator("#pairing-said")).toHaveText(/^The pairing ended/);
  expect((await web.paired()).length).toBe(1);

  // The browser that started it comes back to no dialog, and is told nothing of how it ended.
  await page.goto(web.address);
  await signedIn(page);
  await expect(dialog(page)).toBeHidden();
  await expect(said(page)).toHaveText("");
  await fresh.context().close();
});

test("WSIGN-08 a pairing that c2 web pair started is shown in no web view", async ({ page, browser, web, clocks, used }) => {
  await pair(page, web, clocks, used);
  await settings(page, "Paired browsers");
  const fresh = await another(browser, clocks);
  await fresh.goto(web.address);
  const terminal = web.terminal(["web", "pair"]);
  const code = await shownCode(terminal, used);
  await enterCode(fresh, code);
  const number = await checkNumber(fresh);
  await terminal.shows("[> Cancel <]");
  await expect(dialog(page)).toBeHidden();
  const shown = await page.content();
  for (const secret of [code, code.replace(" ", ""), number, number.replace(" ", "")]) {
    expect(shown).not.toContain(secret);
  }
  await approve(terminal, number, "keys", "From the terminal");
  await clocks.advance(ASK_EVERY);
  await signedIn(fresh);
  // The list has it, as it has every paired browser.
  await expect(cards(page, "From the terminal")).toHaveCount(1);
  await fresh.context().close();
});
