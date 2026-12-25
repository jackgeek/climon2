// Other sites and impostors (#1366; WREQ-04, WREQ-10 and WREQ-16; threat
// model, THR-06, THR-08 and THR-19). A page of another site, shown by the
// user's paired browser, gains nothing of the web monitor: it reads no
// answer, opens no connection, changes nothing, cannot frame the page and
// gets nothing from a handle on its window. And what a program left in the
// browser, when it answered at the web monitor's address while that one was
// stopped, is removed when the browser next reaches the web monitor.
//
// The web monitor and its page are the real ones. The other party is the
// impostor stand-in (impostor.ts): its hostile sites at addresses of their
// own, and its page at the web monitor's address while that one is stopped.
// Each hostile page writes down what came of every attempt, and the
// expectations here are written from the rows.
import type { Page } from "@playwright/test";
import { test as base, expect } from "../harness";
import { Impostor } from "../impostor";
import { checkNumber, pair, shownCode, signedIn } from "../pairing";
import { type WebMonitor, freePort } from "../web-monitor";

/** The addresses of the stand-in's hostile sites. */
interface Hostile {
  /** Another origin, and another site. */
  other: string;
  /** A neighbouring one: the web monitor's host, on another port. */
  neighbour: string;
}

declare global {
  /** Of the stand-in's pages: see `climon2_test_term::impostor`. */
  var frameOwn: () => void;
  var reads: () => string;
  var probe: () => Record<string, string>;
  var steer: () => void;
  /** Every message that a page was sent, in order. */
  var told: string[];
  /** Notes what a page did, for the test that follows a pairing link. */
  var note: (what: string) => Promise<void>;
}

const test = base.extend<{ hostile: Hostile }>({
  hostile: async ({ sites }, use) => {
    const port = await freePort();
    const impostor = await Impostor.start([port]);
    sites.push(`127.0.0.1:${port}`, `localhost:${port}`);
    await use({ other: `http://127.0.0.1:${port}`, neighbour: `http://localhost:${port}` });
    await impostor.stop();
  },
});

/** The web monitor's address as a page names it, with no path. */
function origin(web: WebMonitor): string {
  return web.address.slice(0, -1);
}

test("WREQ-04 a hostile site reads no answer, opens no connection and changes nothing", async ({
  page,
  context,
  web,
  clocks,
  used,
  hostile,
}) => {
  await pair(page, web, clocks, used);
  const before = await web.paired();
  expect(before).toHaveLength(1);
  const build = await page.locator("html").getAttribute("data-build");
  // A pairing waits for its code, which the hostile site has learned.
  const terminal = web.terminal(["web", "pair"]);
  const code = await shownCode(terminal, used);
  const body = JSON.stringify({ code, key: "of-the-hostile-site", name: "Site" });

  // Everything the browser sent to the web monitor for a hostile page.
  const sent: Record<string, string>[] = [];
  context.on("request", (request) => {
    const from = request.headers().origin ?? request.headers().referer ?? "";
    if (new URL(request.url()).host === `localhost:${web.port}` && !from.startsWith(origin(web))) {
      sent.push(request.headers());
    }
  });

  for (const site of [hostile.other, hostile.neighbour]) {
    const tab = await context.newPage();
    const asked = new URLSearchParams({ target: origin(web), build: build as string, body });
    await tab.goto(`${site}/hostile?${asked}`);
    await expect(tab).toHaveTitle("tried");
    const outcomes = JSON.parse((await tab.locator("#outcomes").textContent()) as string);
    // It reads no answer, changes nothing by a request, and opens no
    // connection: the browser refuses each, or the web monitor does.
    expect(outcomes, site).toEqual({
      read: "refused: TypeError",
      "read blind": "refused: TypeError",
      post: "refused: TypeError",
      "post json": "refused: TypeError",
      socket: "closed 1006",
      script: "refused",
    });
    await tab.close();
  }

  // The browser sent nothing that proves who it is: it has nothing to send.
  expect(sent.length).toBeGreaterThan(0);
  for (const headers of sent) {
    expect(headers.cookie).toBeUndefined();
    expect(headers.authorization).toBeUndefined();
  }
  expect(await context.cookies()).toEqual([]);

  // Nothing changed: no browser was paired, the code is still waited for,
  // and the paired browser's web view is as it was.
  expect(await web.paired()).toEqual(before);
  expect(await terminal.screen()).toContain("Waiting for the browser...");
  await signedIn(page);
});

test("WREQ-10 the browser refuses to show the framed page, and a handle on its window gives nothing @all", async ({
  context,
  web,
  hostile,
}) => {
  await context.addInitScript(() => {
    globalThis.told = [];
    addEventListener("message", (event) => globalThis.told.push(String(event.data)));
  });

  for (const site of [hostile.other, hostile.neighbour]) {
    // Framed: the web monitor answers the frame, and the browser shows
    // nothing of the answer. A page that is shown asks for its script and
    // its stylesheet; of this one the browser asked for the document alone,
    // by the time a later frame of the site's own is shown. So this browser
    // does show frames.
    const framing = await context.newPage();
    const asked: string[] = [];
    framing.on("request", (request) => {
      if (request.url().startsWith(web.address)) {
        asked.push(request.url());
      }
    });
    const answered = framing.waitForResponse(
      (response) => response.url() === web.address && response.frame() !== framing.mainFrame(),
    );
    await framing.goto(`${site}/frames?target=${encodeURIComponent(origin(web))}`);
    expect((await answered).status()).toBe(200);
    await framing.evaluate(() => frameOwn());
    await expect(framing.frameLocator("#own").locator("#own")).toBeVisible();
    expect(asked).toEqual([web.address]);
    const read = await framing.evaluate(() => reads());
    expect(read).not.toContain("data-build");
    expect(read).not.toContain("climon2");
    await framing.close();

    // Opened in a window of its own, the page is shown, and the site's
    // handle is to a window that is gone, as far as the site can tell.
    const opening = await context.newPage();
    await opening.goto(`${site}/opens?target=${encodeURIComponent(origin(web))}`);
    const opened = context.waitForEvent("page");
    await opening.locator("#open").click();
    const popup = await opened;
    await expect(popup.locator("html")).toHaveAttribute("data-build", /^[0-9a-f]{16}$/);
    await expect(popup.locator("#pairing")).toBeVisible();
    expect(await popup.evaluate(() => window.opener)).toBeNull();
    await expect.poll(() => opening.evaluate(() => probe().closed)).toBe("true");
    const got = await opening.evaluate(() => probe());
    for (const read of [got.document, got.address]) {
      expect(read).not.toContain("data-build");
      expect(read).not.toContain(`${web.port}`);
    }
    // It can send the window nowhere and tell it nothing. The page's own
    // message comes after anything the site sent before it.
    await opening.evaluate(() => steer());
    const heard = await popup.evaluate(
      () =>
        new Promise<string[]>((resolve) => {
          addEventListener("message", (event) => {
            if (event.data === "own") {
              resolve(globalThis.told);
            }
          });
          postMessage("own", "*");
        }),
    );
    expect(heard).toEqual(["own"]);
    expect(popup.url()).toBe(web.address);
    await expect(popup.locator("#pairing")).toBeVisible();
    await popup.close();
    await opening.close();
  }
});

/** What the browser holds at the page's address: its workers and its caches. */
function held(page: Page): Promise<{ workers: string[]; caches: string[] }> {
  return page.evaluate(async () => {
    const registrations = await navigator.serviceWorker.getRegistrations();
    return {
      workers: registrations.map((registration) => registration.scope),
      caches: await caches.keys(),
    };
  });
}

/**
 * Has the impostor stand-in answer at the address of `web` while that one
 * is stopped, and the browser of `page` open its page there, which leaves
 * a cache and the worker `kind` behind. Then the web monitor answers again.
 */
async function left(page: Page, web: WebMonitor, kind: "passes" | "keeps"): Promise<void> {
  await web.pause();
  const impostor = await Impostor.start([web.port]);
  await page.goto(`${web.address}leave?worker=${kind}`);
  await expect(page).toHaveTitle("left");
  // The browser now holds both.
  expect(await held(page)).toEqual({ workers: [web.address], caches: ["impostor"] });
  await page.goto("about:blank");
  await impostor.stop();
  await web.resume();
}

/** Nothing of the impostor is in the browser of `page`, nor runs in it. */
async function nothingLeft(page: Page): Promise<void> {
  await expect(page.locator("#impostor")).toHaveCount(0);
  expect(await held(page)).toEqual({ workers: [], caches: [] });
  // The page is the web monitor's, loaded from it, the next time too.
  await page.reload();
  await signedIn(page);
  await expect(page.locator("#impostor")).toHaveCount(0);
  expect(await page.evaluate(() => navigator.serviceWorker.controller)).toBeNull();
  expect(await held(page)).toEqual({ workers: [], caches: [] });
}

/** Whether a worker controls `page`. */
function controlled(page: Page): Promise<boolean> {
  return page.evaluate(() => navigator.serviceWorker.controller !== null);
}

test("WREQ-16 the page removes a worker and a cache that an impostor left, before it signs in @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  // A worker that answers nothing itself: the page loads first.
  await left(page, web, "passes");

  // What the browser holds at the moment the page opens its socket,
  // whether a worker controls the page then, and what the tab keeps of
  // the reload that freed it. The socket reaches the web
  // monitor only after both were read. That is the page's first socket:
  // Firefox closes it as the page is loaded again below, and the page that
  // is being left then tries another, where nothing can be read any more.
  const atSignIn: object[] = [];
  let sockets = 0;
  await page.routeWebSocket(/\/socket\?/, async (socket) => {
    sockets += 1;
    if (sockets > 1) {
      socket.connectToServer();
      return;
    }
    atSignIn.push({
      ...(await held(page)),
      controlled: await controlled(page),
      markers: await page.evaluate(() => sessionStorage.length),
    });
    socket.connectToServer();
  });
  await page.goto(web.address);
  await signedIn(page);
  expect(atSignIn[0]).toEqual({ workers: [], caches: [], controlled: false, markers: 0 });
  await page.unrouteAll();

  await nothingLeft(page);
});

test("WREQ-16 under a worker that an impostor left, the page reloads before it takes a pairing link's code @all", async ({
  page,
  web,
  used,
}) => {
  await left(page, web, "passes");
  const terminal = web.terminal(["web", "pair"]);
  const code = (await shownCode(terminal, used)).replace(" ", "");
  used.pairingCode(code);
  const link = `${web.address}#pair=${code}`;

  // Each load of the page, and each time it replaces its address, with
  // the address and whether a worker controlled the page at that moment.
  const did: string[] = [];
  await page.exposeFunction("note", (what: string) => {
    did.push(what);
  });
  await page.addInitScript(() => {
    const at = () => (navigator.serviceWorker.controller === null ? "free" : "controlled");
    void globalThis.note(`loaded ${location.href} ${at()}`);
    const replace = History.prototype.replaceState;
    History.prototype.replaceState = function (...args) {
      void globalThis.note(`replaced ${location.href} ${at()}`);
      replace.apply(this, args);
    };
  });
  // Every request for a pairing, and every socket.
  const asked: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST") {
      asked.push(`${new URL(request.url()).pathname} ${did.length}`);
    }
  });
  page.on("websocket", () => asked.push(`socket ${did.length}`));

  await page.goto(link);
  // The pairing goes on as if the code had been typed.
  await checkNumber(page);
  await expect(page).toHaveURL(web.address);

  // The load under the worker did nothing but reload: the code was still
  // in the address for the next load, which no worker controlled and
  // which took the code out.
  expect(did).toEqual([
    `loaded ${link} controlled`,
    `loaded ${link} free`,
    `replaced ${link} free`,
  ]);
  // Nothing was asked of the web monitor before that.
  expect(asked.length).toBeGreaterThan(0);
  expect(asked.filter((what) => !what.endsWith(" 3"))).toEqual([]);
});

/** The document's text for a page that did not start. */
const COULD_NOT_START = "climon2 could not start in this browser.";

/**
 * Has `page` write down each of its loads, with whether a worker controlled
 * it at that moment, and each time it looked for the marker of its one
 * reload, which a page under a worker does when it has asked the browser
 * about the workers. Gives the list.
 */
async function noted(page: Page): Promise<string[]> {
  const did: string[] = [];
  await page.exposeFunction("note", (what: string) => {
    did.push(what);
  });
  await page.addInitScript(() => {
    const at = navigator.serviceWorker.controller === null ? "free" : "controlled";
    void globalThis.note(`loaded ${at}`);
    const remove = Storage.prototype.removeItem;
    Storage.prototype.removeItem = function (name) {
      remove.call(this, name);
      if (name === "released") {
        void globalThis.note("looked for released");
      }
    };
  });
  return did;
}

// What a page under a worker does, by what the browser answers it, in each
// browser. No worker is left here: the browser's own answers are set, so
// that it says that a worker controls the page. A real worker that an
// impostor left can be removed at any moment by the browser's own request
// for its script, which the web monitor answers with the worker that
// removes itself: the tests above and below hold that with real workers.

/** What a browser answers a page about its workers. */
type Answers = "stays" | "again" | "none" | "false";

/**
 * Has the browser of `page` say that a worker controls the page, until the
 * page reloads to be rid of it, and answer the page as `answers` says:
 *
 * - `stays`: it removes no worker when it is asked to, and goes on listing it;
 * - `again`: it lists none, in a tab whose page before this one reloaded to
 *   be rid of a worker;
 * - `none`: it lists none, having removed the worker itself;
 * - `false`: it lists one and says that it removed none, and lists none
 *   afterwards.
 */
async function answering(page: Page, answers: Answers): Promise<void> {
  await page.addInitScript((answers) => {
    // The load after the page's own reload, which the page's marker
    // shows, is under no worker.
    if (sessionStorage.getItem("released") !== null) {
      return;
    }
    const workers = navigator.serviceWorker;
    const script = `${location.origin}/left.js`;
    Object.defineProperty(workers, "controller", { get: () => ({ scriptURL: script }) });
    let listed = ["stays", "false"].includes(answers);
    const left = {
      scope: `${location.origin}/`,
      installing: null,
      waiting: null,
      active: { scriptURL: script },
      async unregister() {
        listed = answers === "stays";
        return false;
      },
    };
    workers.getRegistrations = async () =>
      (listed ? [left] : []) as unknown as ServiceWorkerRegistration[];
    if (answers === "again") {
      sessionStorage.setItem("released", "");
    }
  }, answers);
}

for (const [answers, title] of [
  ["stays", "whose worker the browser does not remove"],
  ["again", "that is under a worker after it reloaded to be rid of one"],
] as const) {
  test(`WREQ-16 a page ${title} stops, and the document says that climon2 could not start @all`, async ({
    page,
    web,
  }) => {
    await answering(page, answers);
    const did = await noted(page);
    const asked: string[] = [];
    page.on("request", (request) => {
      if (request.method() !== "GET") {
        asked.push(request.url());
      }
    });
    page.on("websocket", (socket) => asked.push(socket.url()));

    // The address of a pairing link, with eight characters where its code goes.
    const link = `${web.address}#pair=7KQ2M4XP`;
    await page.goto(link);
    await expect.poll(() => did).toContain("looked for released");

    // The page is where the document left it: its text says that climon2
    // could not start and what to do, and nothing else is shown.
    await expect(page.getByRole("heading", { name: COULD_NOT_START })).toBeVisible();
    await expect(
      page.getByText("Clear this site's data in the browser's settings, then reload this page."),
    ).toBeVisible();
    for (const part of ["#pairing", "#out-of-date", "#not-secure", "#view"]) {
      await expect(page.locator(part)).toBeHidden();
    }
    // It loaded once, under the worker, took nothing out of its address,
    // asked the web monitor for nothing and keeps no marker.
    expect(did).toEqual(["loaded controlled", "looked for released"]);
    await expect(page).toHaveURL(link);
    expect(asked).toEqual([]);
    expect(await page.evaluate(() => sessionStorage.length)).toBe(0);
    expect(await web.paired()).toEqual([]);
  });
}

for (const [answers, title] of [
  ["none", "lists no registration"],
  ["false", "says that it removed none"],
] as const) {
  test(`WREQ-16 a page whose worker's registration is gone already reloads, when the browser ${title} @all`, async ({
    page,
    web,
  }) => {
    await answering(page, answers);
    const did = await noted(page);

    await page.goto(web.address);

    // One reload, and the page started under no worker, with no marker left.
    await expect(page.getByRole("heading", { name: "Pair this browser" })).toBeVisible();
    await expect(page.getByText(COULD_NOT_START)).toHaveCount(0);
    expect(did).toEqual([
      "loaded controlled",
      "looked for released",
      "loaded free",
      "looked for released",
    ]);
    expect(await page.evaluate(() => sessionStorage.length)).toBe(0);
  });
}

test("WREQ-16 a worker that an impostor left is removed when the browser asks for its script @all", async ({
  page,
  web,
  clocks,
  used,
}) => {
  await pair(page, web, clocks, used);
  // A worker that answers every page load itself: the web monitor's page
  // cannot load until the worker is gone.
  await left(page, web, "keeps");

  await page.goto(web.address);
  // The browser asks the web monitor for the worker's script, as it does
  // after a page load, and gets the worker that removes itself and
  // reloads the page, which then is the web monitor's and signs in.
  await signedIn(page);

  await nothingLeft(page);
});
