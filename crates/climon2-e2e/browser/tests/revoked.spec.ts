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
import { expect, test } from "../harness";
import { ASK_EVERY, approve, checkNumber, enterCode, pair, shownCode, signedIn } from "../pairing";

/** What a page says whose browser is paired no longer. */
const NO_LONGER_PAIRED =
  "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.";

/** A session's title, which the page lists. */
const TITLE = "quarterly-figures.ods";

/** How many records the browser's databases hold, all told. */
function keptRecords(page: Page): Promise<number> {
  return page.evaluate(async () => {
    const done = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
    let records = 0;
    for (const { name } of await indexedDB.databases()) {
      const database = await done(indexedDB.open(name as string));
      for (const store of database.objectStoreNames) {
        records += await done(database.transaction(store).objectStore(store).count());
      }
      database.close();
    }
    return records;
  });
}

/**
 * Has the page of a browser that has signed in list a session with the
 * title `TITLE`, as the web monitor would tell it of one: the harness starts
 * no session yet.
 */
async function listsASession(page: Page): Promise<void> {
  const script = await page.locator("script[type=module]").getAttribute("src");
  await page.evaluate(
    async ([script, title]) => {
      const { signedIn } = await import(script);
      const socket = { onmessage: null as ((event: object) => void) | null, send() {}, close() {} };
      signedIn(socket, () => {});
      const row = { session: "1", name: null, title, command: "bash", status: "Running" };
      const message = { type: "sessions", rows: [{ ...row, changed: 1, order: 1 }], gone: [] };
      socket.onmessage?.({ data: JSON.stringify({ ...message, complete: true }) });
    },
    [script as string, TITLE],
  );
  await expect(page.locator("#sessions li")).toHaveText([`${TITLE} Running`]);
}

/** Waits until `page` shows the pairing page with the agreed sentence, and nothing else. */
async function noLongerPaired(page: Page): Promise<void> {
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText(NO_LONGER_PAIRED);
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  for (const part of ["#sessions", "#terminal", "#out-of-date"]) {
    await expect(page.locator(part)).toBeHidden();
  }
  // Nothing of a session is left in the document, shown or hidden.
  await expect(page.locator("#sessions > *")).toHaveCount(0);
  await expect(page.locator("#terminal > *")).toHaveCount(0);
  expect(await page.content()).not.toContain(TITLE);
}

test("WREV-01 a revoked browser's page holds only the pairing page and can pair again @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  used.sessionText(TITLE);
  let sockets = 0;
  page.on("websocket", () => {
    sockets += 1;
  });
  await pair(page, web, clocks, used);
  await listsASession(page);
  expect(sockets).toBe(1);
  const [{ name }] = await web.paired();

  // Revoked on the serving machine while it is connected: nothing is asked.
  const revoke = web.terminal(["web", "revoke", name as string]);
  await revoke.shows(`Revoked "${name}" (browser ID `);
  expect(await revoke.exit()).toBe(0);
  await noLongerPaired(page);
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
