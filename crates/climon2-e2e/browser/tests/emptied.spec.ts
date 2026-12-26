// WLOSS-05 at the Page layer (#1389): what a page still shows and holds once
// it was told nothing for ten minutes. Every expectation is written from
// that row, from resolution #1015 (items 6, 10, 19 and 21) and from the web
// view protocol's `hello`. What a page shows is read from the browser, and
// what it holds from its document and, in Chromium, from the memory of its
// script (memory.ts): text that is hidden is still held.
//
// In the first test the web monitor, its session and the pairing are real,
// and the browser is offline for as long as the connection is lost. The
// others feed a page what a web monitor would tell it, so that each part of
// the page holds something at a moment the test knows. A sleeping page is
// one whose clock jumps, and a page that is seen again is told so by the
// test: no headless browser hides a page. Unsaved annotations have their
// test in annotations-drafts.spec.ts. A toast is no part of the list below:
// once the connection is lost it goes when its three seconds are over, and
// has a test of its own.
import type { BrowserContext, Page } from "@playwright/test";
import { STEADY, connected, cut, lastHeard, made, waits, watched } from "../attempts";
import type { Used } from "../blanket";
import { composer, composes, field, press } from "../composing";
import { box, opensCopy, snaps } from "../copying";
import { FRAME, shows } from "../drawn";
import { row, sessions, tell } from "../fed";
import { given } from "../given";
import { type Clocks, expect, test } from "../harness";
import { remembered, written } from "../memory";
import { settings } from "../paired";
import { SUGGESTED } from "../pairing";
import { Program } from "../program";
import { seen } from "../scrolling";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

/** For how long a page keeps what it shows after it was last told something, in ms. */
const KEPT = 600_000;
const WIDE = { width: 1280, height: 800 };
const UNCERTAIN = "Connection lost. Reconnecting...";

const bar = (page: Page) => page.locator("#lost");
const retry = (page: Page) => page.getByRole("button", { name: "Retry now" });

/** Rows `from` to `to`, each with `words` and its number, after a line end. */
function numbered(words: string, from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\n${words} ${from + at}.`).join("");
}

/** The parts of the web view of `page` that take up room on it, by their names. */
function inSight(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const view = document.getElementById("view") as HTMLElement;
    return [...view.children].filter((part) => part.getClientRects().length > 0).map((part) => part.id);
  });
}

/** `page` shows the state of its connection, which says `says`, and nothing else: no session, no list, no time of anything. */
async function emptied(page: Page, says: string): Promise<void> {
  expect(await inSight(page)).toEqual(["lost"]);
  await expect(page.locator("#view")).toHaveClass(/(^| )empty( |$)/);
  await expect(page.locator("#lost-says")).toHaveText(says);
  await expect(page.locator("#lost-at")).toHaveText("");
  // The terminal is gone, with all its rows, and so is each list.
  await expect(page.locator("#terminal .xterm")).toHaveCount(0);
  await expect(page.locator("#sessions li, #list-rows li, #browsers li")).toHaveCount(0);
  expect(await page.title()).toBe("🔗 climon2");
  // The keyboard is on the one thing that is left to press.
  await expect(retry(page)).toBeFocused();
}

/** The `hello` of each connection of `page`, which has not connected yet: why it connected, as which page, and to which session. */
function hellos(page: Page): { opened: string; page: string; session: string | null }[] {
  const said: { opened: string; page: string; session: string | null }[] = [];
  page.on("websocket", (socket) => {
    socket.on("framesent", ({ payload }) => {
      const message = typeof payload === "string" ? JSON.parse(payload) : {};
      if (message.type === "hello") {
        said.push({ opened: message.opened, page: message.page, session: message.session });
      }
    });
  });
  return said;
}

/** The connection of `page` is lost, and none can be made. Returns when something last came on it, in ms of the page's clock. */
async function loses(page: Page, context: BrowserContext): Promise<number> {
  await context.setOffline(true);
  await cut(page);
  await waits(page);
  return lastHeard(page);
}

/**
 * The browser of `page` is online again, and the page connects by itself.
 * Frames of both clocks pass meanwhile: the web monitor answers a page that
 * comes back once it knows how the page's session stands, which takes it a
 * turn of its clock.
 */
async function returns(page: Page, context: BrowserContext, clocks: Clocks): Promise<void> {
  await context.setOffline(false);
  const back = async () => {
    await clocks.advance(FRAME);
    return bar(page).isHidden();
  };
  await expect.poll(back, { intervals: [10, 50] }).toBe(true);
  await connected(page);
}

/** Lets both clocks pass until `page` reads `until`, a minute at a time. */
async function passesUntil(page: Page, clocks: Clocks, until: number): Promise<void> {
  for (let left = until - (await page.evaluate(() => Date.now())); left > 0; left -= 60_000) {
    await clocks.advance(Math.min(left, 60_000));
  }
}

test("WLOSS-05: ten minutes after it was last told something a page holds nothing of its user's sessions, and comes back to its session by itself", async ({ page, context, web, clocks, used, browserName }, info) => {
  const [newest, oldest, other] = ["stale row 300.", "stale row 2.", "Quartz"];
  const browser = SUGGESTED[browserName];
  used.sessionText("stale row");
  await watched(page);
  await page.setViewportSize(WIDE);
  const said = hellos(page);
  const program = await shown(page, web, clocks, used);
  await Program.start(web, other, used);
  await program.writes(numbered("stale row", 1, 300));
  await shows(page, clocks, newest);
  await expect.poll(() => written(page, [other])).toEqual([other]);
  await settings(page, "Paired browsers");
  await expect(page.locator("#browsers > li")).toHaveCount(1);
  /** What the page holds of each, in its document and in its memory. */
  const holds = async () => ({
    document: await written(page, [newest, oldest, other, "Fixture", browser]),
    memory: await remembered(page, [newest, oldest, other]),
  });

  // After a connection that lasted, the first new attempt is made at once. It
  // fails, and the ten minutes count from what came before it.
  for (let lasted = 0; lasted < STEADY; lasted += 1000) {
    await clocks.advance(1000);
  }
  await page.clock.runFor(500);
  expect(await made(page)).toHaveLength(1);
  const heard = await loses(page, context);
  await passesUntil(page, clocks, heard + KEPT - 1000);
  // A second before the bound everything is there, stale under the bar. A
  // row that was scrolled away is in the terminal's memory alone.
  await expect(page.locator("#lost-says")).toHaveText(UNCERTAIN);
  await expect(page.locator("#lost-at")).toHaveText(/^last update \d\d:\d\d:\d\d$/);
  expect(await seen(page)).toContain(newest);
  expect(await holds()).toEqual({ document: [newest, other, "Fixture", browser], memory: [newest, oldest, other] });
  await clocks.advance(999);
  expect(await written(page, [newest, other])).toEqual([newest, other]);
  expect(await inSight(page)).toContain("terminal");

  await clocks.advance(1);
  await emptied(page, UNCERTAIN);
  expect(await holds()).toEqual({ document: [], memory: [] });
  await page.screenshot({ path: info.outputPath("emptied.png") });

  // The page went on trying, and is back by itself: it says so, as the
  // same page, and has the session it showed, which nobody took.
  await returns(page, context, clocks);
  await shows(page, clocks, newest);
  expect(said.map(({ opened }) => opened)).toEqual(["user", "itself"]);
  expect(said[1].page).toBe(said[0].page);
  expect(said[1].session).not.toBeNull();
  await expect(page.locator("#take-control")).toBeHidden();
  await expect.poll(() => written(page, [other])).toEqual([other]);
  await expect(page.locator("#terminal textarea")).toBeFocused();
  await page.keyboard.type("z");
  await program.gets("z");

  // A page that slept over the bound finds so by its clock.
  await loses(page, context);
  await page.clock.fastForward(KEPT);
  await emptied(page, UNCERTAIN);
  expect(await holds()).toEqual({ document: [], memory: [] });
  await returns(page, context, clocks);
  await shows(page, clocks, newest);
  expect(said[2]).toEqual(said[1]);
});

test("WLOSS-05, WLOSS-04: the user's draft and earlier inserts outlive the ten minutes, unseen, and are there once the page is connected @all", async ({ page, context, web, clocks, used, browserName }) => {
  const [draft, insert] = ["a draft of the user's", "an insert of the user's"];
  used.sessionText(draft);
  used.sessionText(insert);
  await watched(page);
  await page.setViewportSize(WIDE);
  const program = await shown(page, web, clocks, used);
  await composes(page);
  await field(page).fill(insert);
  await press(page, "Insert").click();
  await program.gets(insert);
  await composes(page);
  await field(page).fill(draft);

  const heard = await loses(page, context);
  await passesUntil(page, clocks, heard + KEPT);
  await emptied(page, UNCERTAIN);
  // The page shows nothing but the bar, and its document does not hold the text either.
  expect(await written(page, [draft, insert])).toEqual([]);
  if (browserName === "chromium") {
    expect(await remembered(page, [draft, insert])).toEqual([draft, insert]);
  }

  await returns(page, context, clocks);
  await shows(page, clocks, "ready");
  // No panel is open, and nothing was inserted by itself.
  await expect(composer(page)).toBeHidden();
  expect(await program.got()).toBe(insert);
  await composes(page);
  await expect(field(page)).toHaveValue(draft);
  await press(page, "Back").click();
  await expect(field(page)).toHaveValue(insert);
  await press(page, "Forward").click();
  await press(page, "Insert").click();
  await program.gets(`${insert}${draft}`);
});

/** A browser that the web monitor lists as paired. */
const TABLET = { id: "77aa01bc", name: "Kitchen tablet", address: "http://localhost:7280", paired: 1_893_456_000, last_used: 1_893_456_000, views: 0, since: null, notifications: false, notifications_working: false, notifications_ended: false, hide_names: false };

/** What a part of the page holds, and how the test brings it there. */
const PARTS: { name: string; texts: string[]; plant: (page: Page) => Promise<void> }[] = [
  {
    name: "a session's history under its banner, its row with a relay's name, and a search of the sessions list",
    texts: ["banner of Garnet", "Garnet title", "Garnet name", "relay-of-garnet", "searched garnet"],
    async plant(page) {
      const garnet = { title: "Garnet title", name: "Garnet name", machine: "relay-of-garnet" };
      await tell(page, [
        sessions([row("1", garnet), row("2", { title: "Other" })]),
        { type: "selection", session: "1", view: "history", control: "history", message: "banner of Garnet", older_omitted: false },
        { type: "monitor", starting: null, discovery_error: null, attention: 2 },
      ]);
      await expect(page).toHaveTitle("🔗 climon2 (2)");
      await page.locator("#open-list").click();
      await page.locator("#search").fill("searched garnet");
    },
  },
  {
    name: "a snapshot in the copy panel, as lines and as cells",
    texts: ["snapshot of Opal"],
    async plant(page) {
      await opensCopy(page);
      await snaps(page, ["snapshot of Opal", "and more"]);
      await box(page, "Rectangle selection").check();
      await expect(page.locator("#copy-rows")).toContainText("snapshot of Opal");
    },
  },
  {
    name: "the confirmation of a Delete",
    texts: ["Jasper title"],
    async plant(page) {
      await tell(page, [sessions([row("1", { title: "Fixture" }), row("2", { title: "Jasper title" })])]);
      await page.locator('#sessions button[data-session="2"]').focus();
      await page.keyboard.press("Delete");
      await expect(page.locator("#delete-panel")).toBeVisible();
    },
  },
  {
    name: "a pairing code",
    texts: ["7KQ2 MZ4T"],
    async plant(page) {
      await tell(page, [{ type: "pairing", pairing: { state: "code", address: "http://localhost:7280", code: "7KQ2MZ4T", expires_ms: 120_000 } }]);
      await expect(page.locator("#pair-panel")).toBeVisible();
    },
  },
  {
    name: "a check number, and a name typed for the browser that has it",
    texts: ["249 807", "Typed for it"],
    async plant(page) {
      const pairing = { state: "check", address: "http://localhost:7280", check_number: "249807", suggested_name: "Suggested by it" };
      await tell(page, [{ type: "pairing", pairing }]);
      await expect(page.locator("#pair-name")).toHaveValue("Suggested by it");
      await page.locator("#pair-name").fill("Typed for it");
    },
  },
  {
    name: "the paired browsers, and a new name typed for one",
    texts: ["Kitchen tablet", "77aa01bc", "Tablet renamed"],
    async plant(page) {
      await tell(page, [{ type: "browsers", browsers: [TABLET], passkeys: [] }]);
      await settings(page, "Paired browsers");
      await page.locator("#browsers .card").click();
      await page.locator("#browsers").getByRole("button", { name: "Rename" }).click();
      await page.locator("#browsers").getByLabel("New name").fill("Tablet renamed");
    },
  },
  {
    name: "the passkeys, and a name typed for a new one",
    texts: ["Garden key", "5a0f34de", "Typed for the next"],
    async plant(page) {
      const passkey = { id: "5a0f34de", name: "Garden key", added: 1_890_000_000, last_used: null };
      await tell(page, [{ type: "browsers", browsers: [TABLET], passkeys: [passkey] }]);
      await settings(page, "Passkeys");
      await expect(page.locator("#passkeys > li")).toHaveCount(1);
      await page.getByRole("textbox", { name: "Name" }).fill("Typed for the next");
    },
  },
];

/** Opens `page` with a session on a socket of the test's, has it hold what `part` says, and ends the socket. Returns when the page was last told something. */
async function stale(page: Page, web: WebMonitor, used: Used, part: (typeof PARTS)[number]): Promise<number> {
  part.texts.forEach((text) => used.sessionText(text));
  await page.setViewportSize(WIDE);
  await given(page, web, `drawn for ${part.name}`);
  await part.plant(page);
  const heard = await page.evaluate(() => Date.now());
  await page.evaluate(() => ends());
  await expect(bar(page)).toBeVisible();
  expect(await written(page, part.texts)).toEqual(part.texts);
  return heard;
}

for (const part of PARTS) {
  test(`WLOSS-05: at ten minutes and not a millisecond before, nothing is left of ${part.name}`, async ({ page, web, used, browserName }) => {
    const drawn = "drawn for";
    used.sessionText(drawn);
    await stale(page, web, used, part);
    const held = [...part.texts, drawn];
    // The memory holds what the document does, and what a field was given before the user typed in it.
    const kept = browserName === "chromium" ? await remembered(page, [drawn]) : [drawn];
    expect(kept).toEqual([drawn]);
    await page.clock.runFor(KEPT - 1000);
    expect(await written(page, held)).toEqual(held);
    await page.clock.runFor(999);
    expect(await written(page, held)).toEqual(held);
    await expect(page.locator("#lost-at")).toHaveText(/^last update \d\d:\d\d:\d\d$/);
    await page.clock.runFor(1);
    await emptied(page, UNCERTAIN);
    expect(await written(page, held)).toEqual([]);
    expect(browserName === "chromium" ? await remembered(page, held) : []).toEqual([]);
  });
}

test("WLOSS-05: nothing is left of the toast that showed as the connection was lost, nor of one that waited for room", async ({ page, web, used, browserName }) => {
  const texts = ["Peridot shows", "Zircon waits"];
  texts.forEach((text) => used.sessionText(text));
  const about = { kind: "attention", state: null, session: "9", machine: null, detail: null, remaining_ms: 3000 };
  const held = () => (browserName === "chromium" ? remembered(page, texts) : written(page, texts));
  for (const [at, text] of texts.entries()) {
    // The second is told to a page as low as its own confirmation, where it has no room.
    await page.setViewportSize(at === 0 ? WIDE : { width: 720, height: 260 });
    await given(page, web, "drawn");
    if (at === 1) {
      await tell(page, [sessions([row("1", { title: "Fixture" })])]);
      await page.locator('#sessions button[data-session="1"]').focus();
      await page.keyboard.press("Delete");
      await expect(page.locator("#delete-panel")).toBeVisible();
    }
    await tell(page, [{ type: "toast", toast: { id: 1, text: `${text} ${"wide ".repeat(40)}`, ...about } }]);
    await expect(page.locator("#toast")).toBeVisible({ visible: at === 0 });
    await page.evaluate(() => ends());
    await expect(bar(page)).toBeVisible();
    expect(await written(page, texts)).toEqual(at === 0 ? [text] : []);
    await page.clock.runFor(3000);
    expect(await written(page, texts)).toEqual([]);
    expect(await held()).toEqual([]);
  }
});

/** How a page learns that it is before its user again. */
const WAYS: [name: string, wake: () => void][] = [
  [
    "is seen again",
    () => {
      for (const state of ["hidden", "visible"]) {
        Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
        document.dispatchEvent(new Event("visibilitychange"));
      }
    },
  ],
  ["is shown again", () => window.dispatchEvent(new PageTransitionEvent("pageshow"))],
  ["has the keyboard again", () => window.dispatchEvent(new Event("focus"))],
];

for (const [name, wake] of WAYS) {
  test(`WLOSS-05: a page that slept over the ten minutes is emptied as it ${name}, before any of its timers runs`, async ({ page, web, used }) => {
    const part = PARTS[0];
    const heard = await stale(page, web, used, part);
    // Its clock jumps, and none of its timers runs: it slept.
    await page.clock.setSystemTime(heard + KEPT - 1);
    await page.evaluate(wake);
    expect(await written(page, part.texts)).toEqual(part.texts);
    expect(await inSight(page)).toContain("terminal");
    await page.clock.setSystemTime(heard + KEPT);
    await page.evaluate(wake);
    // No time has passed on the page since: it was emptied in that one turn.
    await emptied(page, UNCERTAIN);
    expect(await written(page, part.texts)).toEqual([]);
  });
}
