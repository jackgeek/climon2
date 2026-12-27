// WLOSS-11 and WLIFE-03 at the Page layer (#1417): what a page does whose
// web monitor was upgraded. Every expectation is written from those rows,
// from resolution #1015 (items 6, 10 and 24 to 26) and from the web view
// protocol (Versions, Close codes, Hello).
//
// The second-release fixture is installed as a user installs a release, and
// the web monitor, its restart, its sessions and each of its refusals are
// real. That release has the same page as the one before, so the test has
// the page that is there state another build in its sockets from then on, as
// a page of the release before would. The page that it is loaded into is the
// new one, untouched. What the Web layer holds of the restart is in
// `tests/web_restart.rs`.
import type { BrowserContext, Page } from "@playwright/test";
import { field as annotation, drawer } from "../annotations";
import { cut, hellos, seen, waits, watched } from "../attempts";
import type { Used } from "../blanket";
import { composes } from "../composing";
import { FRAME, shows } from "../drawn";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { signedIn } from "../pairing";
import { PHONE } from "../phone";
import { shown } from "../shown";
import { type WebMonitor, waitFor } from "../web-monitor";

declare global {
  /** Whether the page states another build in its sockets from now on. */
  var behind: boolean;
  /** What the tab's session storage held before the page's script began. */
  var found: Record<string, string>;
  /** Tells the test that a socket of the page was closed with `code`. */
  var closedWith: (code: number) => void;
}

test.use({ installation: true });

/** The build of the page of the release before. */
const OLDER = "0123456789abcdef";
/** How often the web monitor looks for a new version, in ms of its clock. */
const LOOK = 500;
/** For how long a page keeps what it shows after it was last told something, in ms. */
const KEPT = 600_000;
const RESTARTING = 4001;
const UPGRADED = "climon2 was upgraded. Reload to continue.";
const ELSEWHERE = "This session is being viewed elsewhere.";

const reload = (page: Page) => page.locator("#upgraded").getByRole("button", { name: "Reload" });
/** What is left of a text that the user typed, by the name of its field. */
const left = (page: Page, name: string) => page.locator("#upgraded").getByRole("textbox", { name });
const stored = (page: Page) => page.evaluate(() => sessionStorage.length + localStorage.length);

/** What `page`, which has loaded nothing yet, does: how often it loads, and with which codes its sockets are closed. */
async function followed(page: Page) {
  const said = { loads: 0, codes: [] as number[], hellos: hellos(page) };
  page.on("domcontentloaded", () => {
    said.loads += 1;
  });
  await page.exposeFunction("closedWith", (code: number) => void said.codes.push(code));
  await page.addInitScript((older) => {
    if (location.protocol === "about:") {
      return;
    }
    globalThis.found = { ...sessionStorage };
    const { WebSocket } = globalThis;
    globalThis.WebSocket = class extends WebSocket {
      constructor(address: string | URL) {
        super(globalThis.behind ? `${address}`.replace(/[0-9a-f]{16}$/, older) : address);
        this.addEventListener("close", ({ code }) => closedWith(code));
      }
    };
  }, OLDER);
  return said;
}

/** Installs a new version, into which `web` restarts. The page that is there is of the version before. */
async function upgrades(page: Page, web: WebMonitor, clocks: Clocks): Promise<void> {
  await page.evaluate(() => {
    globalThis.behind = true;
  });
  await web.upgrade();
  await clocks.advance(LOOK);
  await waitFor("the web monitor to restart", async () => web.restarted() || undefined);
}

/** `page` says that climon2 was upgraded, and shows `texts` and nothing of a session. The keyboard is on the first. */
async function waiting(page: Page, texts: Record<string, string>): Promise<void> {
  await expect(page.getByRole("heading", { name: UPGRADED })).toBeVisible();
  await expect(page.locator("#upgraded textarea")).toHaveCount(Object.keys(texts).length);
  for (const [name, text] of Object.entries(texts)) {
    await expect(left(page, name)).toHaveValue(text);
    await expect(left(page, name)).toBeVisible();
  }
  await expect(page.locator("#upgraded textarea").first()).toBeFocused();
  await expect(page.locator("#view")).toBeHidden();
  await expect(page.locator("#terminal .xterm")).toHaveCount(0);
  await expect(page.locator("#sessions li")).toHaveCount(0);
  expect(await stored(page)).toBe(0);
}

/** Records `texts` as what the user typed: it may be in no storage. */
function types(used: Used, ...texts: string[]): void {
  for (const text of texts) {
    used.sessionText(text);
  }
}

test("WLOSS-11, WLIFE-03: after an upgrade a page reloads itself once and has its session back, by a marker that is gone once it is read", async ({ page, web, clocks, used }) => {
  const said = await followed(page);
  const sent = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await page.keyboard.type("a");
  await program.gets("a");
  const before = { loads: said.loads, requests: sent.requests.length, hellos: said.hellos.length };
  await upgrades(page, web, clocks);

  await expect.poll(() => said.loads).toBe(before.loads + 1);
  await signedIn(page);
  await shows(page, clocks, "ready");
  await expect(page.locator("#take-control")).toBeHidden();
  await expect(page.locator("#upgraded")).toBeHidden();
  expect(said.codes[0]).toBe(RESTARTING);
  // The marker says that it reloaded, and which session it had.
  expect(await page.evaluate(() => found)).toEqual({ reloaded: program.session });
  expect(await stored(page)).toBe(0);
  // It came back by itself and asked for nothing.
  expect(said.hellos.length).toBe(before.hellos + 1);
  expect(said.hellos.at(-1)).toMatchObject({ opened: "itself", session: program.session });
  expect(sent.requests.length).toBe(before.requests);
  await page.keyboard.type("b");
  await program.gets("ab");

  // Its user's own reload is no resumption, and nothing is left of the marker.
  await page.reload();
  await signedIn(page);
  await shows(page, clocks, "ready");
  expect(await page.evaluate(() => found)).toEqual({});
  expect(said.hellos.at(-1)).toMatchObject({ opened: "user", session: null });
});

test("WLOSS-11: a page that its user sees as it reloads itself after an upgrade takes its session back", async ({ page, context, web, clocks, used }) => {
  let refused = false;
  await page.routeWebSocket(/\/socket/, (socket) => {
    if (refused) {
      void socket.close({ code: 1001 });
    } else {
      socket.connectToServer();
    }
  });
  const said = await followed(page);
  await watched(page);
  const program = await shown(page, web, clocks, used);
  const { loads } = said;
  // Another tab has the session before this one is connected again.
  refused = true;
  await upgrades(page, web, clocks);
  await waits(page);
  const second = await context.newPage();
  await second.goto(web.address);
  await signedIn(second);
  await shows(second, clocks, "ready");
  refused = false;
  await page.bringToFront();
  await seen(page);

  await expect.poll(() => said.loads).toBe(loads + 1);
  await signedIn(page);
  // The page says that nobody opened it, and takes the session by itself (WSEL-03).
  expect(said.hellos.at(-1)).toMatchObject({ opened: "itself", session: program.session });
  await shows(page, clocks, "ready");
  await expect(page.locator("#take-control")).toBeHidden();
  await expect(second.locator("#take-control-says")).toHaveText(ELSEWHERE);
  await page.locator("#terminal textarea").focus();
  await page.keyboard.type("a");
  await program.gets("a");
});

test("WLOSS-11: a page that holds a draft of the composer waits after an upgrade and keeps the text, until its user reloads it", async ({ page, web, clocks, used }, info) => {
  const said = await followed(page);
  const program = await shown(page, web, clocks, used);
  types(used, "kept draft", "second line");
  await composes(page);
  await page.keyboard.type("kept draft\nsecond line");
  const { loads } = said;
  await upgrades(page, web, clocks);

  const texts = { "Text to insert": "kept draft\nsecond line" };
  await waiting(page, texts);
  await page.screenshot({ path: info.outputPath("draft.png") });
  // What the user goes on typing does not press Reload, nor change the text.
  await page.keyboard.type("more \n");
  // It waits for as long as it takes, and makes no attempt to connect.
  const connections = said.hellos.length;
  await clocks.advance(KEPT + 60_000);
  await waiting(page, texts);
  expect([said.loads, said.hellos.length]).toEqual([loads, connections]);
  // The text can be copied whole.
  await page.keyboard.press("ControlOrMeta+a");
  const selected = await left(page, "Text to insert").evaluate((area) => {
    const { value, selectionStart, selectionEnd } = area as HTMLTextAreaElement;
    return value.slice(selectionStart, selectionEnd);
  });
  expect(selected).toBe(texts["Text to insert"]);

  await page.keyboard.press("Tab");
  await expect(reload(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect.poll(() => said.loads).toBe(loads + 1);
  await signedIn(page);
  await shows(page, clocks, "ready");
  expect(await page.evaluate(() => found)).toEqual({});
  expect(said.hellos.at(-1)).toMatchObject({ opened: "user", session: null });
  expect(await program.got()).toBe("");
});

test("WLOSS-11: a page whose annotations are not saved waits after an upgrade and keeps them, on a phone too", async ({ page, web, clocks, used }, info) => {
  const said = await followed(page);
  await shown(page, web, clocks, used);
  types(used, "new name", "new note");
  await page.keyboard.press("Control+e");
  await expect(annotation(page, "Name")).toBeFocused();
  await expect(drawer(page)).toBeVisible();
  await annotation(page, "Note").fill("new note");
  const { loads } = said;
  await upgrades(page, web, clocks);
  await waiting(page, { Note: "new note" });
  await page.setViewportSize(PHONE);
  await expect(left(page, "Note")).toBeInViewport();
  await expect(reload(page)).toBeInViewport();
  await page.screenshot({ path: info.outputPath("note.png") });
  expect(said.loads).toBe(loads);
});

/** The connection of `page` is lost, and none can be made. */
async function loses(page: Page, context: BrowserContext): Promise<void> {
  await context.setOffline(true);
  await cut(page);
  await waits(page);
}

test("WLOSS-11: a page that was emptied before it learns of the upgrade shows every text that it kept", async ({ page, context, web, clocks, used }) => {
  const said = await followed(page);
  await watched(page);
  await shown(page, web, clocks, used);
  types(used, "kept draft", "new name", "new note");
  await composes(page);
  await page.keyboard.type("kept draft");
  await page.keyboard.press("Escape");
  await loses(page, context);
  await page.keyboard.press("Control+e");
  await annotation(page, "Name").fill("new name");
  await annotation(page, "Note").fill("new note");
  const { loads } = said;
  await upgrades(page, web, clocks);
  await clocks.advance(KEPT);
  await page.clock.runFor(FRAME);
  await expect(page.locator("#view")).toHaveClass(/(^| )empty( |$)/);
  await context.setOffline(false);
  await waiting(page, { "Text to insert": "kept draft", Name: "new name", Note: "new note" });
  expect(said.loads).toBe(loads);
});
