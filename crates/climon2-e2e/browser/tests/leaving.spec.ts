// WLOSS-12 at the Page layer (#1389), in the three browsers: what is left
// of a page that its user leaves, and what comes back with the browser's
// Back button. Every expectation is written from that row, from resolutions
// #1015 (item 23) and #1136 (items 2 and 11), and from the web view
// protocol's `hello`. This is evidence for THR-10 of the threat model.
//
// The web monitor, its session and the pairing are real. In the first test
// the browser really leaves the page and comes back. Whether a browser
// keeps a copy of a page that was left is the browser's to decide, and
// Playwright's browsers keep none of this one. So the second test tells the
// page that it is left, and that it is brought back as a copy, with the
// browser's own events, and reads what the page did: a page that stays can
// be read. What a page holds is read from its document and, in Chromium,
// from the memory of its script (memory.ts).
import type { Page } from "@playwright/test";
import { made, watched } from "../attempts";
import { composes, field, press } from "../composing";
import { shows } from "../drawn";
import { expect, test } from "../harness";
import { remembered, written } from "../memory";
import { keptRecords, signedIn } from "../pairing";
import { Program } from "../program";
import { shown } from "../shown";

// Playwright's recorder of a failed test keeps, in the page itself, what
// each part of the document held when it last looked. A part that the
// page has taken out of its document is not looked at again, so the
// recorder would go on holding what the page has let go of.
test.use({ trace: "off" });

declare global {
  /** Set in a document by the test: a document that is loaded afresh has none. */
  var before: boolean | undefined;
}

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nleft row ${from + at}.`).join("");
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

/** Whether `page` shows the document that the test marked. */
const marked = (page: Page) => page.evaluate(() => globalThis.before === true);

/** `page`, which the test marked, is loaded afresh and has signed in, as a page that its user opened: `said` are its hellos. */
async function afresh(page: Page, said: ReturnType<typeof hellos>): Promise<void> {
  // While the browser changes the document it cannot be asked: the marked one is not gone yet.
  await expect.poll(() => marked(page).catch(() => true)).toBe(false);
  await signedIn(page);
  expect((await made(page)).length).toBe(1);
  // It is another page to the web monitor, opened by its user, and names no session of its own.
  expect(said.length).toBe(2);
  expect(said[1]).toEqual({ opened: "user", page: expect.stringMatching(/^[0-9a-f]{32}$/), session: null });
  expect(said[1].page).not.toBe(said[0].page);
}

/** What the browser of `page` has stored for the web monitor's address. */
async function kept(page: Page) {
  return {
    cookies: (await page.context().cookies()).length,
    records: await keptRecords(page),
    ...(await page.evaluate(async () => ({
      local: localStorage.length,
      session: sessionStorage.length,
      caches: (await caches.keys()).length,
    }))),
  };
}

test("WLOSS-12: the Back button brings back a page that is loaded afresh, as its user opening it, and the browser kept only the key @all", async ({ page, web, clocks, used }) => {
  const newest = "left row 100.";
  used.sessionText("left row");
  await watched(page);
  const said = hellos(page);
  const program = await shown(page, web, clocks, used);
  await program.writes(numbered(1, 100));
  await shows(page, clocks, newest);
  await page.evaluate(() => {
    globalThis.before = true;
  });

  await page.goto("about:blank");
  await page.goBack();
  await afresh(page, said);
  // Opening it goes to the session that this browser showed last, which the web monitor remembers and the browser does not.
  await shows(page, clocks, newest);
  expect(await kept(page)).toEqual({ cookies: 0, records: 1, local: 0, session: 0, caches: 0 });
});

test("WLOSS-12: a page that is left closes its socket and keeps nothing, and a copy of it that the browser brings back loads itself afresh @all", async ({ page, web, clocks, used, browserName }) => {
  const [newest, oldest] = ["left row 300.", "left row 2."];
  used.sessionText("left row");
  await watched(page);
  const said = hellos(page);
  const program = await shown(page, web, clocks, used);
  await program.writes(numbered(1, 300));
  await shows(page, clocks, newest);
  // The user's own text goes with the page too: what they inserted, and what they are writing.
  const [draft, insert] = ["a draft left behind", "an insert left behind"];
  used.sessionText(draft);
  used.sessionText(insert);
  await composes(page);
  await field(page).fill(insert);
  await press(page, "Insert").click();
  await program.gets(insert);
  // Another session asks for attention, and its toast shows.
  const raises = await Program.start(web, "Quartz", used);
  await raises.writes("\x1b]7501;state=idle\x1b\\");
  await expect(page.locator("#toast-rest")).toHaveText("Quartz");
  await composes(page);
  await field(page).fill(draft);
  const texts = [newest, oldest, "Quartz", draft, insert];
  const memory = async () => (browserName === "chromium" ? remembered(page, texts) : "not asked");
  expect(await written(page, [newest, "Fixture", draft])).toEqual([newest, "Fixture", draft]);
  expect(await memory()).toEqual(browserName === "chromium" ? texts : "not asked");

  await page.evaluate(() => {
    globalThis.before = true;
    window.dispatchEvent(new PageTransitionEvent("pagehide", { persisted: true }));
  });
  // The page closed its socket itself: it is closing or closed, not open.
  expect(await page.evaluate(() => attempts[0].socket.readyState)).toBeGreaterThanOrEqual(2);
  // Nothing is left of the document, and nothing of the session in the script.
  expect(await page.evaluate(() => document.body.childNodes.length)).toBe(0);
  expect(await written(page, [newest, "Fixture", "Quartz", draft, insert])).toEqual([]);
  expect(await memory()).toEqual(browserName === "chromium" ? [] : "not asked");
  // It connects no more.
  await page.clock.runFor(120_000);
  expect((await made(page)).length).toBe(1);
  expect(await marked(page)).toBe(true);

  await page.evaluate(() => void window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
  await afresh(page, said);
  await shows(page, clocks, newest);
  await composes(page);
  await expect(field(page)).toHaveValue("");
  await expect(press(page, "Back")).toHaveAttribute("aria-disabled", "true");
  expect(await kept(page)).toEqual({ cookies: 0, records: 1, local: 0, session: 0, caches: 0 });
});
