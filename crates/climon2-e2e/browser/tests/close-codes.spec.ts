// WMSG-07, and the page's side of WMSG-02 and WLOSS-13, at the Page layer
// (#1387): what a page does once the web monitor closed its connection, for
// each close code, for one that the page does not know and for none. Every
// expectation is written from those rows, from the web view protocol's
// table of close codes and its section Hello, and from the agreed wording.
//
// Where a close cannot be brought about by the web monitor when the test
// wants it, the test closes the page's socket itself, with that code
// (`routeWebSocket`), and what comes after goes to the real one.
//
// The code 4000 is out-of-date.spec.ts's and 4003 is revoked.spec.ts's.
import type { Page, WebSocketRoute } from "@playwright/test";
import { DELAYS, after, connected, made, waits, watched } from "../attempts";
import { FRAME } from "../drawn";
import { expect, test } from "../harness";
import { pair, signedIn } from "../pairing";
import { shown } from "../shown";
import { carried } from "../transport";

const UNCERTAIN = "Connection lost. Reconnecting...";
const FULL = "Closed because too many web views were open";
const NO_ROOM = "The web monitor has no room for another web view";
const FAULT = "Connection closed because of an error";
const SIZES = { wide: { width: 1280, height: 800 }, phone: { width: 390, height: 844 } };

const bar = (page: Page) => page.locator("#lost");
const says = (page: Page) => page.locator("#lost-says");
const button = (page: Page) => page.locator("#lost-retry");

/** The `hello` of each connection of `page`, which has not connected yet. */
function hellos(page: Page): { opened: string; session: string | null }[] {
  const said: { opened: string; session: string | null }[] = [];
  page.on("websocket", (socket) => {
    socket.on("framesent", ({ payload }) => {
      const message = typeof payload === "string" ? JSON.parse(payload) : {};
      if (message.type === "hello") {
        said.push({ opened: message.opened, session: message.session });
      }
    });
  });
  return said;
}

/** The sockets of a page, of which the test may close the page's end. */
class Sockets {
  /** Whether nobody lets the page in. */
  refuses = false;
  private latest: WebSocketRoute | undefined;

  /** Those of `page`, whose attempts are watched too. It has loaded nothing yet. */
  static async of(page: Page): Promise<Sockets> {
    const sockets = new Sockets();
    await page.routeWebSocket(/\/socket/, (socket) => {
      if (sockets.refuses) {
        void socket.close({ code: 1011 });
      } else {
        sockets.latest = socket;
        socket.connectToServer();
      }
    });
    await watched(page);
    return sockets;
  }

  /** The web monitor closes the page's latest with `code`, or with none. */
  async closes(code?: number): Promise<void> {
    await this.latest?.close(code === undefined ? undefined : { code });
  }

  /** The web monitor says `message` to the page. */
  says(message: string): void {
    this.latest?.send(message);
  }
}

/** All of the bar of `page` is in sight in both layouts: its words uncut, and its one button, which says `offers`. */
async function fits(page: Page, words: string, offers: string, picture: (layout: string) => string): Promise<void> {
  for (const [layout, size] of Object.entries(SIZES)) {
    await page.setViewportSize(size);
    await expect(says(page)).toHaveText(words);
    await expect(button(page)).toHaveText(offers);
    await expect(button(page)).toBeInViewport({ ratio: 1 });
    await button(page).click({ trial: true });
    await page.screenshot({ path: picture(layout) });
    const looks = await page.evaluate(() => {
      const says = document.getElementById("lost-says") as HTMLElement;
      const retry = document.getElementById("lost-retry") as HTMLElement;
      const text = document.createRange();
      text.selectNodeContents(says);
      const cut = says.scrollWidth > says.clientWidth || says.scrollHeight > says.clientHeight;
      const [one, other] = [text, retry].map((part) => part.getBoundingClientRect());
      return { cut, over: one.right > other.left && one.bottom > other.top };
    });
    expect(looks, layout).toEqual({ cut: false, over: false });
  }
  await page.setViewportSize(SIZES.wide);
}

for (const [code, words] of [
  [4001, "The web monitor is restarting"],
  [4002, "The web monitor was stopped"],
  [4004, "This address is no longer served"],
  [4999, UNCERTAIN],
  [undefined, UNCERTAIN],
] as const) test(`WMSG-07: a page that is closed with ${code ?? "no code"} says so, tries at once and then on the usual schedule`, async ({ page, web, clocks, used }) => {
  const sockets = await Sockets.of(page);
  await pair(page, web, clocks, used);
  // Nobody lets it in for a while.
  sockets.refuses = true;
  const lost = await page.evaluate(() => Date.now());
  const { length } = await made(page);
  await sockets.closes(code);
  await waits(page);
  await expect(says(page)).toHaveText(words);
  await expect(button(page)).toHaveText("Retry now");
  expect((await made(page)).slice(length)).toEqual([lost]);
  for (const delay of DELAYS.slice(0, 3)) {
    await after(page, delay);
    await waits(page);
    // An attempt that fails for no reason leaves the last one that was given.
    await expect(says(page)).toHaveText(words);
  }
  sockets.refuses = false;
  await after(page, DELAYS[3]);
  await connected(page);
});

for (const [code, words] of [[4005, FULL], [4006, NO_ROOM]] as const) {
  test(`WMSG-07: a page that is closed with ${code} makes no attempt until its user presses Reconnect, which is the user's act @all`, async ({ page, web, clocks, used }, info) => {
    const said = hellos(page);
    const sockets = await Sockets.of(page);
    const program = await shown(page, web, clocks, used);
    const before = (await made(page)).length;
    await sockets.closes(code);
    await expect(bar(page)).toBeVisible();
    await expect(page.locator("#lost-trying")).toBeHidden();
    await fits(page, words, "Reconnect", (layout) => info.outputPath(`${code}-${layout}.png`));
    await page.clock.runFor(120_000);
    await expect(page.locator("#lost-more")).toBeHidden();
    expect((await made(page)).length).toBe(before);

    // Its session is shown again with no choice, and takes what is typed.
    const count = said.length;
    await button(page).click();
    await connected(page);
    expect((await made(page)).length).toBe(before + 1);
    expect(said.slice(count)).toEqual([{ opened: "user", session: null }]);
    await program.writes("\r\nagain");
    await expect
      .poll(async () => {
        await page.clock.runFor(FRAME);
        return page.locator("#terminal .xterm-rows").textContent();
      })
      .toContain("again");
    await page.locator("#terminal textarea").focus();
    await page.keyboard.type("z");
    await program.gets("z");
    // What it does by itself after that is no act of its user.
    await sockets.closes(1011);
    await connected(page);
    expect(said.slice(count + 1).map(({ opened }) => opened)).toEqual(["itself"]);
  });
}

test("WMSG-07: with 16 web views open, the page that gave way comes back with Reconnect, and another gives way to it", async ({ page, web, clocks, used, context }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  const others: Page[] = [];
  // Each is opened a second after the one before, so the first page is the one used longest ago.
  for (let opened = 0; opened < 16; opened += 1) {
    await clocks.advance(1000);
    const other = await context.newPage();
    await other.goto(web.address);
    await signedIn(other);
    others.push(other);
  }
  await expect(says(page)).toHaveText(FULL);
  await clocks.advance(1000);
  await button(page).click();
  await connected(page);
  await expect(says(others[0])).toHaveText(FULL);
  for (const other of others.slice(1)) {
    await expect(bar(other)).toBeHidden();
  }
});

test("WMSG-07 and WMSG-02: closed with 4007 the page says that there was an error, offers Reload and connects no more @all", async ({ page, web, clocks, used }, info) => {
  const sockets = await Sockets.of(page);
  await pair(page, web, clocks, used);
  const before = (await made(page)).length;
  await sockets.closes(4007);
  await expect(bar(page)).toBeVisible();
  await expect(page.locator("#lost-trying")).toBeHidden();
  await fits(page, FAULT, "Reload", (layout) => info.outputPath(`4007-${layout}.png`));
  await page.clock.runFor(120_000);
  await expect(page.locator("#lost-more")).toBeHidden();
  expect((await made(page)).length).toBe(before);
  // The page that loads is a new one, which connects.
  const loaded = page.waitForEvent("load");
  await button(page).click();
  await loaded;
  await connected(page);
  expect((await made(page)).length).toBe(1);
});

/** What is no message of the protocol, though it is close to one. */
const VIOLATIONS: [string, string][] = [
  ["an unknown type", '{"type":"other"}'],
  ["an unknown field", '{"type":"notice","text":"PLANTED","more":1}'],
  ["a missing field", '{"type":"notice"}'],
  ["a value out of its range", '{"type":"show","restoration":1,"session":"1","columns":501,"rows":10}'],
  ["no JSON", '{"type":"notice","text":"PLANTED"'],
  ["one byte too many", `{"type":"notice","text":"PLANTED${"a".repeat(65_503)}"}`],
];
for (const [name, message] of VIOLATIONS) test(`WMSG-02: the page closes with 4007 when it is told ${name}, takes nothing of it and connects no more`, async ({ page, web, clocks, used }) => {
  const sockets = await Sockets.of(page);
  await pair(page, web, clocks, used);
  await page.evaluate(() => {
    globalThis.closings = [];
    const { close } = WebSocket.prototype;
    WebSocket.prototype.close = function (code, reason) {
      closings.push(code);
      close.call(this, code, reason);
    };
  });
  const before = (await made(page)).length;
  if (name === "one byte too many") {
    // The same message with one byte less is taken.
    expect(message.length).toBe(65_537);
    sockets.says(message.replace("aa", "a"));
    await expect(page.locator("body")).toContainText("PLANTEDa");
  }
  sockets.says(message);
  await expect(says(page)).toHaveText(FAULT);
  await expect(button(page)).toHaveText("Reload");
  expect(await page.evaluate(() => closings)).toEqual([4007]);
  if (name !== "one byte too many") {
    await expect(page.locator("body")).not.toContainText("PLANTED");
  }
  await page.clock.runFor(120_000);
  expect((await made(page)).length).toBe(before);
});

declare global {
  /** The code of each close that the page asked for since the test began to keep them. */
  var closings: (number | undefined)[];
}

/** A web monitor whose transport reports its public address, and may withdraw it. */
const reported = carried().extend({
  addresses: async ({}, use) => {
    await use([]);
  },
  reported: async ({ transport }, use) => {
    await use([transport.address]);
  },
});

reported("WLOSS-13: a page whose address is withdrawn, and whose web monitor is stopped, says which happened, keeps trying and returns by itself", async ({ page, web, clocks, used, transport }, info) => {
  await watched(page);
  await pair(page, web, clocks, used, transport.address);
  await page.clock.runFor(1000);
  await expect(page.locator("#load-screen")).toBeHidden();
  const lost = await page.evaluate(() => Date.now());
  const { length } = await made(page);
  await web.reports([]);
  await waits(page);
  await expect(says(page)).toHaveText("This address is no longer served");
  await expect(button(page)).toHaveText("Retry now");
  for (const [layout, size] of Object.entries(SIZES)) {
    await page.setViewportSize(size);
    await page.screenshot({ path: info.outputPath(`withdrawn-${layout}.png`) });
  }
  expect((await made(page)).slice(length)).toEqual([lost]);
  await after(page, DELAYS[0]);
  await waits(page);
  // A stop closes nothing of it any more: the reason it was given stays.
  await web.reports([transport.address]);
  await web.pause();
  await after(page, DELAYS[1]);
  await waits(page);
  await expect(says(page)).toHaveText("This address is no longer served");
  // Started again its transport reports the address again.
  await web.resume();
  await after(page, DELAYS[2]);
  await connected(page);
  await signedIn(page);

  // The stop itself is told to a page that is connected.
  await web.pause();
  await waits(page);
  await expect(says(page)).toHaveText("The web monitor was stopped");
  await web.resume();
  await after(page, DELAYS[3]);
  await connected(page);
});

test("WLOSS-13: with the web monitor stopped a fresh load gets the browser's own error page", async ({ page, web, clocks, used, context }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await web.pause();
  await waits(page);
  const fresh = await context.newPage();
  await expect(fresh.goto(web.address)).rejects.toThrow(/ERR_CONNECTION_REFUSED|NS_ERROR_CONNECTION_REFUSED|Could not connect/);
  expect(await fresh.locator("#view, #pairing").count()).toBe(0);
  await fresh.close();
  await web.resume();
  await after(page, DELAYS[0]);
  await connected(page);
});
