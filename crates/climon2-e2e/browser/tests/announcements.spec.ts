// WACC-05 at the Page layer (#1427): each event that a screen reader is to be
// told of comes into one live region, once, with the agreed urgency, and what
// a session writes comes into none. Every expectation is written from that
// row and from resolution #1141 (items 9, 20 to 25 and 41).
//
// The toast of each kind is held in `toasts.spec.ts` and the modifiers of the
// key row in `key-row.spec.ts` too. Here all that is announced goes by one
// recorder over the whole document (heard.ts), which would find a second one.
import type { Page } from "@playwright/test";
import { keepsCopies, opensCopy, push, snaps } from "../copying";
import { shows } from "../drawn";
import { PREFERENCES, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { type Heard, heard, listens } from "../heard";
import { DEVICES, TOLD, selection } from "../places";
import { shown } from "../shown";

const ROWS = [row("1", { name: "api", title: "vim", order: 1 }), row("2", { title: "cargo build", machine: "desk", order: 2 })];
const START = [PREFERENCES, sessions(ROWS), selection()];

let toasts = 0;
/** A toast of its own: the same one is not said again. */
const toast = (kind: string, rest: object = {}) => [
  { type: "toast", toast: { id: (toasts += 1), kind, session: "2", machine: "desk", state: null, text: "cargo build", detail: null, remaining_ms: 3000, ...rest } },
];

/** A web view of the session `api`, whose user hears what is announced from now on. */
async function listening(page: Page, web: Parameters<typeof fed>[1], messages: object[] = START): Promise<void> {
  await fed(page, web, messages);
  if (await page.locator("#list").isVisible()) {
    await page.keyboard.press("Escape");
  }
  await page.locator("#terminal textarea").focus();
  await listens(page);
}

/** Holds that `page` announced exactly `news` since the last time. */
async function hears(page: Page, ...news: Heard[]): Promise<void> {
  expect(await heard(page)).toEqual(news);
}

for (const device of DEVICES.filter(({ name }) => ["computer", "phone"].includes(name))) {
  test.describe(device.name, () => {
    const { viewport, hasTouch, isMobile } = device.use;
    test.use({ viewport, hasTouch, isMobile });

    test(`WACC-05: each event is announced once, with its urgency: ${device.name}`, async ({ page, web }) => {
      await listening(page, web);

      // Toasts: one that needs the user interrupts, and so does what is said of a pairing.
      await tell(page, toast("succeeded"));
      await hears(page, ["polite", "desk cargo build Succeeded"]);
      await tell(page, toast("attention"));
      await hears(page, ["assertive", "desk cargo build Needs attention"]);
      await tell(page, toast("announcement", { session: null, machine: null, text: "A browser was paired" }));
      await hears(page, ["assertive", "A browser was paired"]);
      await tell(page, [{ type: "toast", toast: null }]);
      await hears(page);
      await tell(page, [{ type: "notice", text: "A notice" }]);
      await hears(page, ["polite", "A notice"]);

      // The session that comes to be shown, whose machine is a word of its own.
      await tell(page, [selection("live", "acquiring", { session: "2" })]);
      await hears(page, ["polite", "cargo build desk"]);
      await tell(page, [selection("live", "controlling", { session: "2" })]);
      await hears(page);
      // Its control, once it is settled.
      await tell(page, [selection("placeholder", "not_controlling", { session: "2", message: "Not controlled here" })]);
      await hears(page, ["polite", "Not controlling"]);
      await tell(page, [selection("live", "acquiring", { session: "2" })]);
      await hears(page);
      await tell(page, [selection("live", "controlling", { session: "2" })]);
      await hears(page, ["polite", "Controlling"]);
      await tell(page, [selection()]);
      await hears(page, ["polite", "api • vim"]);

      // The key mode that is chosen here, and not one that is only told.
      await tell(page, [{ ...PREFERENCES, key_mode: "prefixed" }]);
      await hears(page);
      await page.keyboard.press("Control+5");
      await hears(page, ["polite", "Prefix. Waiting for its key"]);
      await page.keyboard.press("Escape");
      await hears(page);
    });

    test(`WACC-05: nothing that a session writes, and no change of a list, is announced: ${device.name}`, async ({ page, web }) => {
      for (const screen_reader_mode of [false, true]) {
        await listening(page, web, [{ ...PREFERENCES, screen_reader_mode }, ...START.slice(1), { type: "show", restoration: 1, session: "1", columns: 40, rows: 10 }]);
        await page.evaluate(() => gives("one\r\ntwo\r\n\x07"));
        await page.clock.runFor(1000);
        await expect(page.locator("#terminal")).toContainText("two");
        await page.evaluate(() => gives("three\r\n".repeat(30)));
        await page.clock.runFor(1000);
        await expect(page.locator("#terminal")).toContainText("three");
        await hears(page);
        // A title that a program sets, and a status that changes with no toast.
        await tell(page, [sessions([row("1", { name: "api", title: "make", state: "running", letter: "R", status: "Running", order: 1 }), ROWS[1]])]);
        await hears(page);
      }
    });
  });
}

test("WACC-05: a key mode that is chosen, a history that is read and a text that is copied are each announced once", async ({ page, web }) => {
  await keepsCopies(page);
  await listening(page, web, [...TOLD]);
  const runs = async (command: string) => {
    await page.keyboard.press("Control+p");
    await page.locator("#palette-search").fill(command);
    await heard(page);
    await page.keyboard.press("Enter");
    await expect(page.locator("#list")).toBeHidden();
  };
  await runs("Prefixed mode");
  await hears(page, ["polite", "Prefixed mode"]);
  await tell(page, [PREFERENCES]);

  await tell(page, [{ type: "show", restoration: 1, session: "1", columns: 60, rows: 10 }]);
  await page.evaluate(() => gives("a row\r\n".repeat(40)));
  await page.clock.runFor(200);
  await heard(page);
  await page.locator("#terminal .xterm-screen").hover();
  await expect(async () => {
    await page.mouse.wheel(0, -200);
    await page.clock.runFor(200);
    expect(await page.locator("#live").isVisible()).toBe(true);
  }).toPass();
  await hears(page, ["polite", "History"]);
  await page.locator("#live").click();
  await page.clock.runFor(200);
  await hears(page, ["polite", "Controlling"]);

  await opensCopy(page);
  await snaps(page, ["one", "two"], true);
  await page.keyboard.press("Control+a");
  await heard(page);
  await push(page, "Copy").click();
  await expect.poll(() => heard(page)).toEqual([["polite", "Copied 7 characters"]]);
});

test("WACC-05: a lost connection, what is typed into it and its return are each announced once", async ({ page, web, clocks, used }) => {
  await shown(page, web, clocks, used);
  await listens(page);
  process.kill(web.pid, "SIGSTOP");
  try {
    await expect(async () => {
      await page.clock.runFor(15_000);
      expect(await page.locator("#lost-trying").isVisible()).toBe(true);
    }).toPass();
    await hears(page, ["assertive", expect.stringMatching(/last update \d\d:\d\d:\d\d Retry now$/) as unknown as string]);
    // What is typed in one go is one announcement, however long it is.
    await page.locator("#terminal textarea").focus();
    await page.keyboard.type("make");
    await hears(page, ["polite", "Not sent: the connection is lost"]);
    await page.clock.runFor(600);
    await page.keyboard.type("t");
    await hears(page, ["polite", "Not sent: the connection is lost"]);
    // More attempts, and more that the bar offers after a while.
    await page.clock.runFor(30_000);
    await expect(page.locator("#lost-reload")).toBeVisible();
    await hears(page);
  } finally {
    process.kill(web.pid, "SIGCONT");
  }
  await page.evaluate(() => dispatchEvent(new Event("online")));
  await expect(page.locator("#lost")).toBeHidden();
  await shows(page, clocks, "ready");
  await hears(page, ["polite", "Reconnected"]);
});
