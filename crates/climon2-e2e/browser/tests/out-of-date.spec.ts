// A page of another build than the web monitor's (#1390, WMSG-04): it
// reloads itself once, and stops with a Reload button when that did not help.
//
// The web monitor is real, and so is each of its refusals. The page is made
// one build behind on its way to the browser: its document, or one request
// of it, states another build.
import type { Page } from "@playwright/test";
import { expect, test } from "../harness";
import { ASK_EVERY, checkNumber, enterCode, pair, shownCode, signedIn } from "../pairing";
import type { WebMonitor } from "../web-monitor";

/** The build of a page from before an upgrade. */
const OLDER = "0123456789abcdef";

/**
 * Serves `page` a document of an older build, `times` times or always.
 * Chromium does not know that a document which the test hands it came from
 * this machine, and would ask the user before it opens a socket to it.
 */
async function olderDocument(page: Page, web: WebMonitor, times?: number): Promise<void> {
  await page.context().grantPermissions(["local-network-access"]);
  await page.route(
    web.address,
    async (route) => {
      const headers = { ...route.request().headers(), "accept-encoding": "identity" };
      const response = await route.fetch({ headers });
      const document = await response.text();
      const older = document.replace(/data-build="[0-9a-f]{16}"/, `data-build="${OLDER}"`);
      expect(older).not.toBe(document);
      await route.fulfill({ response, body: older });
    },
    { times },
  );
}

/** What `page` does from now on. */
function watched(page: Page) {
  const seen = {
    /** How many documents it has loaded. */
    loads: 0,
    /** For each socket it opened, how many messages came on it. */
    sockets: [] as number[],
    /** The status of each answer to a pairing request. */
    answers: [] as number[],
  };
  page.on("domcontentloaded", () => {
    seen.loads += 1;
  });
  page.on("websocket", (socket) => {
    const at = seen.sockets.push(0) - 1;
    socket.on("framereceived", () => {
      seen.sockets[at] += 1;
    });
  });
  page.on("response", (response) => {
    if (new URL(response.url()).pathname.startsWith("/pair")) {
      seen.answers.push(response.status());
    }
  });
  return seen;
}

/** Waits until `page` says that it is out of date and offers Reload, and nothing else. */
async function stopped(page: Page): Promise<void> {
  await expect(page.getByRole("heading", { name: "This page is out of date." })).toBeVisible();
  await expect(page.getByRole("button", { name: "Reload" })).toBeFocused();
  for (const part of ["#pairing", "#sessions", "#terminal"]) {
    await expect(page.locator(part)).toBeHidden();
  }
}

/** How many things the tab's session storage holds. */
function markers(page: Page): Promise<number> {
  return page.evaluate(() => sessionStorage.length);
}

test("WMSG-04 at sign-in a page one build behind reloads itself once and signs in", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const seen = watched(page);
  await olderDocument(page, web, 1);
  await page.goto(web.address, { waitUntil: "commit" });

  await signedIn(page);
  expect(seen.loads).toBe(2);
  // The older page's socket was closed before any challenge.
  expect(seen.sockets.length).toBe(2);
  expect(seen.sockets[0]).toBe(0);
  await expect(page.locator("#out-of-date")).toBeHidden();
  expect(await markers(page)).toBe(0);
});

test("WMSG-04 a page still behind after its reload stops and offers Reload", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  const seen = watched(page);
  await olderDocument(page, web);
  await page.goto(web.address, { waitUntil: "commit" });

  await expect.poll(() => seen.loads).toBe(2);
  await stopped(page);
  // It does nothing more by itself.
  await clocks.advance(10 * 60_000);
  await stopped(page);
  expect(seen.loads).toBe(2);
  expect(seen.sockets).toEqual([0, 0]);
  expect(await markers(page)).toBe(0);

  // Reload, by the keyboard, is a new start: one reload, and it stops again.
  await page.keyboard.press("Enter");
  await expect.poll(() => seen.loads).toBe(4);
  await stopped(page);
  expect(seen.sockets).toEqual([0, 0, 0, 0]);

  // Once the page is of the web monitor's build, Reload signs it in.
  await page.unroute(web.address);
  await page.keyboard.press("Enter");
  await signedIn(page);
  expect(seen.loads).toBe(5);
});

test("WMSG-04 a pairing request of a page one build behind reloads it once, then stops it", async ({
  page,
  web,
  used,
}) => {
  const seen = watched(page);
  await olderDocument(page, web);
  await page.goto(web.address);
  const terminal = web.terminal(["web", "pair"]);
  const code = await shownCode(terminal, used);
  await enterCode(page, code);
  await expect.poll(() => seen.loads).toBe(2);
  await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();

  await enterCode(page, code);
  await stopped(page);
  expect(seen.loads).toBe(2);
  expect(seen.answers).toEqual([409, 409]);

  // Neither request spent the code: a page of the web monitor's build enters it.
  await page.unroute(web.address);
  await page.keyboard.press("Enter");
  await enterCode(page, code);
  await checkNumber(page);
  expect(seen.answers).toEqual([409, 409, 200]);
});

test("WMSG-04 a page that falls behind in the middle of a pairing reloads itself", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await page.goto(web.address);
  const seen = watched(page);
  const terminal = web.terminal(["web", "pair"]);
  await enterCode(page, await shownCode(terminal, used));
  await checkNumber(page);
  await page.route(
    /\/pair\/status\?build=/,
    (route) => route.continue({ url: route.request().url().replace(/[0-9a-f]{16}$/, OLDER) }),
    { times: 1 },
  );
  await clocks.advance(ASK_EVERY);

  await expect.poll(() => seen.loads).toBe(1);
  expect(seen.answers).toEqual([200, 409]);
  // The pairing page is as new, and no pairing is under way on it.
  await expect(page.locator("#pairing .box").first()).toBeFocused();
  await expect(page.locator("#pairing-said")).toHaveText("");
  await expect(page.locator("#out-of-date")).toBeHidden();
  await clocks.advance(ASK_EVERY);
  expect(seen.loads).toBe(1);
  expect(seen.answers).toEqual([200, 409]);
  expect(await markers(page)).toBe(0);
  expect(await web.paired()).toEqual([]);
});
