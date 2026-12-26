// The browser's key (#1360): WSIGN-13 at the Page layer. A refusal leaves
// the key where the browser kept it, a pairing that fails leaves it too,
// only a completed pairing puts another in its place, and only "Forget this
// browser" deletes it and unregisters the notification worker. Each
// expectation is written from that row, from resolution #1015, items 28 to
// 30, and resolution #1014, item 24.
//
// The web monitor and the browsers are real. The notification worker is
// not: no browser registers one until notifications can be turned on from
// the page, so the browser's answers about its workers are set, and say
// that the notification worker is registered.
import type { Page } from "@playwright/test";
import { cut, made, watched } from "../attempts";
import { expect, test } from "../harness";
import { cards, settings } from "../paired";
import {
  ASK_EVERY,
  SUGGESTED,
  another,
  approve,
  checkNumber,
  enterCode,
  keptRecords,
  pair,
  shownCode,
  signedIn,
} from "../pairing";

const NO_LONGER_PAIRED =
  "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.";
const FORGOTTEN =
  "This browser has deleted its key and is no longer paired. If it is still listed among the paired browsers, revoke it there.";

/**
 * Has the browser of `page` say that the notification worker is registered,
 * and a worker of another scope beside it, and writes down each that the
 * page unregisters. Gives the list.
 */
async function workers(page: Page): Promise<string[]> {
  const did: string[] = [];
  await page.exposeFunction("note", (what: string) => {
    did.push(what);
  });
  await page.addInitScript(() => {
    const registration = (scope: string, script: string) => ({
      scope: `${location.origin}${scope}`,
      installing: null,
      waiting: null,
      active: { scriptURL: `${location.origin}${script}` },
      async unregister() {
        void globalThis.note(`unregistered ${scope}`);
        return true;
      },
    });
    const listed = [registration("/notify/", "/notify/worker.js")];
    navigator.serviceWorker.getRegistrations = async () => listed as unknown as ServiceWorkerRegistration[];
  });
  return did;
}

/** The public half of the key that the browser of `page` keeps, as text, or nothing where it keeps none. */
function keptKey(page: Page): Promise<string | undefined> {
  return page.evaluate(async () => {
    const done = <T>(request: IDBRequest<T>) =>
      new Promise<T>((resolve, reject) => {
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
    const names = (await indexedDB.databases()).map(({ name }) => name as string);
    if (names.length === 0) {
      return undefined;
    }
    const database = await done(indexedDB.open(names[0]));
    const [store] = [...database.objectStoreNames];
    const records = await done(database.transaction(store).objectStore(store).getAll());
    database.close();
    if (records.length === 0) {
      return undefined;
    }
    const raw = await crypto.subtle.exportKey("raw", (records[0] as CryptoKeyPair).publicKey);
    return btoa(String.fromCharCode(...new Uint8Array(raw)));
  });
}

test("WSIGN-13 a refusal leaves the key, a completed pairing replaces it, and only Forget this browser deletes it @all", async ({
  page,
  browser,
  web,
  clocks,
  used,
  browserName,
}) => {
  const did = await workers(page);
  await pair(page, web, clocks, used);
  const first = await keptKey(page);
  expect(first).toBeDefined();
  const name = SUGGESTED[browserName];

  // Revoked from another paired browser while it shows no page of the web monitor.
  const other = await another(browser, clocks);
  await pair(other, web, clocks, used);
  await page.goto("about:blank");
  await settings(other, "Paired browsers");
  await expect(other.locator("#browsers-summary")).toHaveText("2 paired browsers, 1 connected");
  const card = cards(other, name).first();
  await card.locator(".card").click();
  await card.getByRole("button", { name: "Revoke" }).click();
  await expect(other.locator("#browsers > li")).toHaveCount(1);
  expect((await web.paired()).length).toBe(1);

  // The page returns: its key is refused, and stays where it was kept.
  await page.goto(web.address);
  await expect(page.locator("#pairing-said")).toHaveText(NO_LONGER_PAIRED);
  const forget = page.getByRole("button", { name: "Forget this browser" });
  await expect(forget).toBeVisible();
  expect(await keptKey(page)).toBe(first);
  // Nor does a code that is refused, or a pairing that is cancelled, take it.
  used.pairingCode("2345 6789");
  await enterCode(page, "2345 6789");
  await expect(page.locator("#pairing-said")).toHaveText(/^That code was not accepted\./);
  const cancelled = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(cancelled, used));
  await checkNumber(page);
  // Not while a pairing is under way.
  await expect(forget).toBeHidden();
  await cancelled.shows("[> Cancel <]");
  await cancelled.dialogReadsKeys();
  await cancelled.send("\r");
  expect(await cancelled.exit()).toBe(125);
  await clocks.advance(ASK_EVERY);
  await expect(page.locator("#pairing-said")).toHaveText(/^The pairing ended/);
  expect(await keptKey(page)).toBe(first);
  await page.reload();
  await expect(page.locator("#pairing-said")).toHaveText(NO_LONGER_PAIRED);
  expect(await keptKey(page)).toBe(first);
  // A page that signed in and was told that its notifications are off
  // removed the worker once already (notifications.spec.ts).
  await expect.poll(() => did).toEqual(["unregistered /notify/"]);
  did.length = 0;

  // Forget this browser, by the keyboard: the key is gone, and the notification worker with it.
  await forget.focus();
  await page.keyboard.press("Enter");
  await expect(page.locator("#pairing-said")).toHaveText(FORGOTTEN);
  await expect(forget).toBeHidden();
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  expect(await keptRecords(page)).toBe(0);
  expect(did).toEqual(["unregistered /notify/"]);
  // Loaded again it is a browser that was never paired.
  await page.reload();
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText("");
  await expect(forget).toBeHidden();

  // A completed pairing keeps a new key.
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(terminal, used));
  await approve(terminal, await checkNumber(page), "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);
  const second = await keptKey(page);
  expect(second).toBeDefined();
  expect(second).not.toBe(first);
  expect(await keptRecords(page)).toBe(1);

  // And a pairing that completes over a key that was refused puts the new one in its place.
  const revoke = web.terminal(["web", "revoke", "--all"]);
  expect(await revoke.exit()).toBe(0);
  await expect(page.locator("#pairing-said")).toHaveText(NO_LONGER_PAIRED);
  expect(await keptKey(page)).toBe(second);
  const again = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(again, used));
  await approve(again, await checkNumber(page), "keys");
  await clocks.advance(ASK_EVERY);
  await signedIn(page);
  const third = await keptKey(page);
  expect(third).toBeDefined();
  expect([first, second]).not.toContain(third);
  expect(await keptRecords(page)).toBe(1);
  // Forgetting removed it once, and so did the page each time it signed in since, with its notifications off.
  await expect.poll(() => did).toEqual(Array(3).fill("unregistered /notify/"));
  await other.context().close();
});

for (const from of ["This browser", "Paired browsers"] as const) {
  test(`WSIGN-13 Forget this browser in a web view, from ${from}, deletes the key and revokes the browser @all`, async ({
    page,
    context,
    browser,
    web,
    clocks,
    used,
    browserName,
  }) => {
    const did = await workers(page);
    await pair(page, web, clocks, used);
    const other = await another(browser, clocks);
    await pair(other, web, clocks, used);
    await settings(other, "Paired browsers");
    await expect(other.locator("#browsers > li")).toHaveCount(2);
    // A second web view of the browser that is forgotten.
    const second = await context.newPage();
    await second.goto(web.address);
    await signedIn(second);
    let sockets = 0;
    page.on("websocket", () => {
      sockets += 1;
    });

    await expect.poll(() => did).toEqual(["unregistered /notify/"]);
    did.length = 0;
    await settings(page, from);
    if (from === "Paired browsers") {
      await cards(page, SUGGESTED[browserName]).first().locator(".card").click();
    }
    // Nothing is asked first.
    await page.getByRole("tabpanel", { name: from }).getByRole("button", { name: "Forget this browser" }).click();
    await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
    await expect(page.locator("#pairing-said")).toHaveText(FORGOTTEN);
    await expect(page.locator("#view")).toBeHidden();
    await expect(page.getByRole("button", { name: "Forget this browser" })).toBeHidden();
    expect(await keptRecords(page)).toBe(0);
    expect(did).toEqual(["unregistered /notify/"]);

    // The web monitor has revoked it: the other browser's list has one card,
    // and its other web view is closed and told that it is paired no longer.
    await expect(other.locator("#browsers > li")).toHaveCount(1);
    expect((await web.paired()).length).toBe(1);
    await expect(second.locator("#pairing-said")).toHaveText(
      "This browser is no longer paired with this web monitor. It was revoked, or went unused too long.",
    );
    // The page stays as it is, and opens no socket by itself.
    await clocks.advance(60_000);
    await expect(page.locator("#pairing-said")).toHaveText(FORGOTTEN);
    expect(sockets).toBe(0);
    await page.reload();
    await expect(page.locator("#pairing-said")).toHaveText("");
    await other.context().close();
  });
}

test("WSIGN-13 Forget this browser deletes the key while the connection is lost, and says what may be left", async ({
  page,
  context,
  web,
  clocks,
  used,
}) => {
  const did = await workers(page);
  await watched(page);
  await pair(page, web, clocks, used);
  await expect.poll(() => did).toEqual(["unregistered /notify/"]);
  did.length = 0;
  await settings(page, "This browser");
  await context.setOffline(true);
  await cut(page);
  await expect(page.locator("#lost")).toBeVisible();
  const forget = page.getByRole("tabpanel", { name: "This browser" }).getByRole("button", { name: "Forget this browser" });
  await expect(forget).toBeEnabled();
  await forget.click();
  await expect(page.locator("#pairing-said")).toHaveText(FORGOTTEN);
  await expect(page.locator("#lost")).toBeHidden();
  expect(await keptRecords(page)).toBe(0);
  expect(did).toEqual(["unregistered /notify/"]);
  // The page tries to connect no more, with the network back and however long it waits.
  const attempts = await made(page);
  await context.setOffline(false);
  await clocks.advance(60_000);
  expect(await made(page)).toEqual(attempts);
  await expect(page.locator("#pairing-said")).toHaveText(FORGOTTEN);
  // The web monitor was told nothing, and lists it still: its key is gone, so nothing can sign in with it.
  expect((await web.paired()).length).toBe(1);
  await page.reload();
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
  await expect(page.locator("#pairing-said")).toHaveText("");
});
