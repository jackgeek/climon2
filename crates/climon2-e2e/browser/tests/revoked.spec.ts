// A browser whose pairing is revoked (#1355, WREV-01): its page discards
// everything it holds at once and shows only the pairing page, with the one
// sentence agreed for it. The browser keeps its key, which the web monitor
// refuses from then on, and can be paired again.
//
// The web monitor and `c2 web revoke` are real. That another paired browser,
// and the browser itself, revoke with the same effect on the web views is
// held at the Web layer (`tests/web_revoke.rs`): the page has no control for
// either yet.
import type { Page } from "@playwright/test";
import { composes, field, press } from "../composing";
import { shows } from "../drawn";
import { PREFERENCES, feed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { remembered, written } from "../memory";
import { ASK_EVERY, approve, checkNumber, enterCode, keptRecords, pair, shownCode, signedIn } from "../pairing";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

/** What a page says whose browser is paired no longer. */
const NO_LONGER_PAIRED =
  "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.";

/** A session's title, which the page lists. */
const TITLE = "quarterly-figures.ods";

/**
 * Has the page of a browser that has signed in list a session with the
 * title `TITLE` and show it, as the web monitor would tell it to, and
 * searches for it in the large list.
 */
async function listsASession(page: Page): Promise<void> {
  await feed(page, [
    PREFERENCES,
    sessions([row("1", { title: TITLE, status: "Running" })]),
    { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false },
  ]);
  await expect(page.locator("#sessions li")).toHaveText([`${TITLE} Running`]);
  // It is found by a search too, which the page holds while the list is open.
  await page.getByRole("button", { name: "Sessions list" }).click();
  await page.keyboard.type(TITLE);
  await expect(page.locator("#list-rows li")).toHaveText([`${TITLE} Running`]);
}

/** What the user inserted from the composer, and what they are writing in it. */
const [INSERTED, DRAFT] = ["insert of a revoked browser", "draft of a revoked browser"];

/** Has the page of `listsASession` hold an earlier insert and a draft, in the open composer. */
async function writes(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await tell(page, [{ type: "show", restoration: 1, session: "1", columns: 60, rows: 10 }]);
  await page.clock.runFor(100);
  await composes(page);
  await field(page).fill(INSERTED);
  await press(page, "Insert").click();
  await expect.poll(() => page.evaluate(() => sent.some((one) => one.includes('"part"')))).toBe(true);
  // What this test recorded of what the page sent is no memory of the page's.
  await page.evaluate(() => void sent.splice(0));
  await composes(page);
  await field(page).fill(DRAFT);
}

/** Has `c2 web revoke` on the serving machine revoke the one browser that is paired with `web`, which asks nothing. */
async function revokes(web: WebMonitor): Promise<void> {
  const [{ name }] = await web.paired();
  const revoke = web.terminal(["web", "revoke", name as string]);
  await revoke.shows(`Revoked "${name}" (browser ID `);
  expect(await revoke.exit()).toBe(0);
}

/** Waits until `page` shows the pairing page with the agreed sentence, and nothing else: none of `texts` is left in it. */
async function noLongerPaired(page: Page, texts = [TITLE, INSERTED, DRAFT]): Promise<void> {
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText(NO_LONGER_PAIRED);
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  for (const part of ["#sessions", "#terminal", "#out-of-date"]) {
    await expect(page.locator(part)).toBeHidden();
  }
  // Nothing of a session is left in the document, shown or hidden.
  await expect(page.locator("#sessions > *")).toHaveCount(0);
  await expect(page.locator("#terminal > *")).toHaveCount(0);
  await expect(page.locator("#list-rows > *")).toHaveCount(0);
  await expect(page.locator("#search")).toHaveValue("");
  expect(await written(page, texts)).toEqual([]);
}

test("WREV-01 a revoked browser's page holds only the pairing page and can pair again @all @windows", async ({
  page,
  web,
  clocks,
  used,
  browserName,
}) => {
  for (const text of [TITLE, INSERTED, DRAFT]) {
    used.sessionText(text);
  }
  let sockets = 0;
  page.on("websocket", () => {
    sockets += 1;
  });
  await pair(page, web, clocks, used);
  await listsASession(page);
  await writes(page);
  expect(sockets).toBe(1);

  // Revoked while it is connected.
  await revokes(web);
  await noLongerPaired(page);
  if (browserName === "chromium") {
    expect(await remembered(page, [INSERTED, DRAFT])).toEqual([]);
  }
  expect(await web.paired()).toEqual([]);

  // It does nothing more by itself, and the key stays where it was kept.
  await clocks.advance(10 * 60_000);
  await noLongerPaired(page);
  expect(sockets).toBe(1);
  expect(await keptRecords(page)).toBe(1);

  // Loaded again, it offers its key, is refused and says the same.
  await page.reload();
  await noLongerPaired(page);
  expect(sockets).toBe(2);
  expect(await keptRecords(page)).toBe(1);

  // A new pairing takes the sentence away and brings the web view back.
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(terminal, used));
  await approve(terminal, await checkNumber(page), "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);
  await expect(page.locator("#pairing-said")).toBeHidden();
  await expect(page.locator("#sessions > *")).toHaveCount(0);
  expect(await keptRecords(page)).toBe(1);
});

// The test above feeds the page its session. This one is a user's whole way:
// a real session, shown and typed into, until the browser is revoked.
test("WREV-01 a browser that is revoked while it shows a session holds nothing of it @windows", async ({
  page,
  web,
  clocks,
  used,
  browserName,
}) => {
  const [title, output] = ["Fixture", "output of a revoked browser"];
  used.sessionText(output);
  used.sessionText(DRAFT);
  const program = await shown(page, web, clocks, used);
  await program.writes(`\r\n${output}`);
  await shows(page, clocks, output);
  await page.keyboard.type("z");
  await program.gets("z");
  await composes(page);
  await field(page).fill(DRAFT);

  await revokes(web);
  await noLongerPaired(page, [title, output, DRAFT]);
  if (browserName === "chromium") {
    expect(await remembered(page, [output, DRAFT])).toEqual([]);
  }
  expect(await web.paired()).toEqual([]);
});
