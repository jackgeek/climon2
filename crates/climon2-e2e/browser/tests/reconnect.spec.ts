// WLOSS-01 and WLOSS-06 to WLOSS-09 at the Page layer (#1386): a page whose
// connection is lost connects again by itself, and says how it stands with
// that. Every expectation is written from those rows, from resolution #1015
// (items 11 to 20) and #1134 (item 26), and from the web view protocol.
//
// The web monitor is real. It is stopped, or held so that it reads and
// answers nothing. The delays pass on the page's clock, and their spread is
// that of a random number that the test sets. A sleeping page is one whose
// clock jumps, and a page that is seen again is told so by the test: no
// headless browser hides a page.
import type { Page } from "@playwright/test";
import { DELAYS, ANSWER, after, connected, cut, heard, made, seen, settled, waits, watched } from "../attempts";
import { FRAME, choose, shows } from "../drawn";
import { Frames } from "../frames";
import { type Clocks, expect, test } from "../harness";
import { pair, signedIn } from "../pairing";
import { shown } from "../shown";
import type { WebMonitor } from "../web-monitor";

/** How long either side waits for the other to say something, in ms. */
const SILENCE = 15_000;
/** How long an attempt may go unanswered, in ms. */
const UNANSWERED = 10_000;
/** How long the page fails with the network up before it says more, in ms. */
const STUCK = 30_000;
/** A wide page and a phone's. */
const SIZES = { wide: { width: 1280, height: 800 }, phone: { width: 390, height: 844 } };

const UNCERTAIN = "Connection lost. Reconnecting...";
const STILL_TRYING =
  "Still trying. If you reach the web monitor through a tunnel, reloading may ask you to sign in again.";

const bar = (page: Page) => page.locator("#lost");
const retry = (page: Page) => page.getByRole("button", { name: "Retry now" });
const reload = (page: Page) => page.getByRole("button", { name: "Reload" });

/** Holds `web` while `act` runs: it reads and answers nothing. */
async function held(web: WebMonitor, act: () => Promise<void>): Promise<void> {
  process.kill(web.pid, "SIGSTOP");
  try {
    await act();
  } finally {
    process.kill(web.pid, "SIGCONT");
  }
}

/** Lets `millis` pass on both clocks, a few seconds at a time, so that both sides go on hearing of each other. */
async function together(page: Page, clocks: Clocks, millis: number): Promise<void> {
  for (let left = millis; left > 0; left -= 4000) {
    await clocks.advance(Math.min(left, 4000));
    // Whatever was said on the way has come.
    const { pongs } = await heard(page);
    await seen(page);
    await expect.poll(async () => (await heard(page)).pongs).toBe(pongs + 1);
  }
}

test("WLOSS-01: a page whose own timers do not run answers every ping and stays connected", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  const stood = await page.evaluate(() => Date.now());
  const moved = stood - Date.UTC(2030, 0, 1, 12);
  for (let pings = 1; pings <= 12; pings += 1) {
    await web.moveClock(moved + pings * 5000);
    await expect.poll(async () => (await heard(page)).answers).toBeGreaterThanOrEqual(pings);
    // The web monitor has read the answer once it answers what came after it.
    await seen(page);
    await expect.poll(async () => (await heard(page)).pongs).toBe(pings);
  }
  expect(await page.evaluate(() => Date.now())).toBe(stood);
  expect((await made(page)).length).toBe(1);
  await expect(bar(page)).toBeHidden();
});

test("WLOSS-01: a page gives its web monitor up at 15 seconds of silence and not before", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await held(web, async () => {
    await page.clock.runFor(SILENCE - 1);
    await expect(bar(page)).toBeHidden();
    expect((await made(page)).length).toBe(1);
    await page.clock.runFor(1);
    await expect(bar(page)).toBeVisible();
    await expect(page.locator("#lost-says")).toHaveText(UNCERTAIN);
    expect((await made(page)).length).toBe(2);
  });
  await connected(page);
});

test("WLOSS-06: refused, the page tries at once and then at delays that double from 1 to 30 seconds, without end", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  const lost = await page.evaluate(() => Date.now());
  await web.pause();
  await waits(page);
  // The first attempt was made at the moment of the loss.
  expect((await made(page)).slice(1)).toEqual([lost]);
  for (const delay of DELAYS) {
    await after(page, delay);
    await waits(page);
    // The reason that the web monitor gave stays.
    await expect(page.locator("#lost-says")).toHaveText("The web monitor was stopped");
  }
  await web.resume();
  await after(page, 30_000);
  await connected(page);
});

test("WLOSS-06: the delays start again only after 15 seconds connected", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await web.pause();
  await waits(page);
  await after(page, 1000);
  await waits(page);
  await web.resume();
  await after(page, 2000);
  await connected(page);
  // 14.999 seconds do not count: the next delay is the one after 2 seconds.
  for (const passes of [4000, 4000, 4000, 2999]) {
    await clocks.advance(passes);
  }
  await cut(page);
  await waits(page);
  await after(page, 4000);
  await connected(page);
  for (const passes of [4000, 4000, 4000, 3000]) {
    await clocks.advance(passes);
  }
  const before = await made(page);
  const now = await page.evaluate(() => Date.now());
  await cut(page);
  await expect.poll(() => made(page)).toEqual([...before, now]);
  await connected(page);
});

test("WLOSS-06: an attempt with no answer is given up at 10 seconds and counts as a failure", async ({ page, web, clocks, used }, info) => {
  await watched(page);
  await page.setViewportSize(SIZES.wide);
  const program = await shown(page, web, clocks, used);
  await program.writes("\r\n$ make test".repeat(20));
  await shows(page, clocks, "make test");
  // All that the web monitor sent has come, so its silence begins now.
  await seen(page);
  await expect.poll(async () => (await heard(page)).pongs).toBe(1);
  const looks = async (stage: string) => {
    for (const [layout, size] of Object.entries(SIZES)) {
      await page.setViewportSize(size);
      await expect(page.locator(layout === "wide" ? "#header" : "#strip")).toBeVisible();
      await page.clock.runFor(FRAME);
      await page.screenshot({ path: info.outputPath(`${layout}-${stage}.png`) });
    }
  };
  await held(web, async () => {
    await page.clock.runFor(SILENCE);
    await expect(page.locator("#lost-trying")).toBeVisible();
    await looks("trying");
    await page.clock.runFor(UNANSWERED - 1 - 2 * FRAME);
    await expect(page.locator("#lost-trying")).toBeVisible();
    await expect(retry(page)).toHaveAttribute("aria-disabled", "true");
    await page.clock.runFor(1);
    await expect(page.locator("#lost-trying")).toBeHidden();
    await waits(page);
    expect((await made(page)).length).toBe(2);
    await after(page, 1000);
    await page.clock.runFor(UNANSWERED);
    await waits(page);
    await looks("waiting");
    await page.clock.runFor(STUCK);
    await looks("after-30-seconds");
  });
  await seen(page);
  await connected(page);
});

test("WLOSS-07: seen again, back on the network and by Retry now, the page tries at once and its delays start again", async ({ page, context, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await web.pause();
  await waits(page);
  const ways: (() => Promise<void>)[] = [
    () => seen(page),
    async () => {
      await context.setOffline(true);
      await context.setOffline(false);
    },
    () => retry(page).click(),
  ];
  for (const way of ways) {
    // The delays have grown.
    await after(page, 1000);
    await waits(page);
    await after(page, 2000);
    await waits(page);
    const before = await made(page);
    const now = await page.evaluate(() => Date.now());
    await way();
    await expect.poll(() => made(page)).toEqual([...before, now]);
    await waits(page);
  }
  await web.resume();
  await after(page, 1000);
  await connected(page);
});

test("WLOSS-07: seen again while a dead socket still reads as open, the page starts its delays again", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await web.pause();
  await waits(page);
  await after(page, 1000);
  await waits(page);
  await web.resume();
  await after(page, 2000);
  await connected(page);
  await held(web, async () => {
    // It was connected for a moment only, and would now wait for 4 seconds.
    await seen(page);
    const before = await made(page);
    await page.clock.runFor(ANSWER);
    const now = await page.evaluate(() => Date.now());
    expect(await made(page)).toEqual([...before, now]);
  });
  await connected(page);
});

test("WLOSS-08: seen again, a live connection answers one ping and stays, a dead one is given up after 3 seconds and a silent one at once @all", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  // A live one.
  await seen(page);
  await expect.poll(() => heard(page)).toMatchObject({ pings: 1, pongs: 1 });
  await page.clock.runFor(ANSWER);
  await expect(bar(page)).toBeHidden();
  expect((await made(page)).length).toBe(1);

  // A dead one, which reads as open and says that it closed only later.
  const state = (at: number) => page.evaluate((at) => attempts[at].socket.readyState, at);
  await held(web, async () => {
    await seen(page);
    await page.clock.runFor(ANSWER - 1);
    await expect(bar(page)).toBeHidden();
    expect(await state(0)).toBe(1);
    expect((await made(page)).length).toBe(1);
    await page.clock.runFor(1);
    await expect(bar(page)).toBeVisible();
    expect((await made(page)).length).toBe(2);
    expect(await state(0)).not.toBe(3);
  });
  await connected(page);
  await expect.poll(() => state(0)).toBe(3);
  await expect(bar(page)).toBeHidden();
  expect((await made(page)).length).toBe(2);

  // One that was silent for 15 seconds of a clock whose timers stood still.
  await held(web, async () => {
    const now = await page.evaluate(() => Date.now());
    await page.clock.setSystemTime(now + SILENCE);
    await expect(bar(page)).toBeHidden();
    await seen(page);
    await expect(bar(page)).toBeVisible();
    expect(await made(page)).toHaveLength(3);
  });
  await connected(page);
  await expect.poll(() => state(1)).toBe(3);
  await expect(bar(page)).toBeHidden();
  expect((await made(page)).length).toBe(3);
});

test("WLOSS-08: a page that slept while it was seen finds that its clock jumped, and asks its connection @all", async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await page.clock.fastForward(10_000);
  await expect.poll(() => heard(page)).toMatchObject({ pings: 1, pongs: 1 });
  await expect(bar(page)).toBeHidden();
  expect((await made(page)).length).toBe(1);
});

test("WLOSS-09: after 30 seconds of failing with the network up the page says more and offers Reload, and never reloads itself", async ({ page, context, web, clocks, used }) => {
  let loads = 0;
  page.on("domcontentloaded", () => {
    loads += 1;
  });
  await watched(page);
  await pair(page, web, clocks, used);
  await web.pause();
  await waits(page);
  for (const delay of [1000, 2000, 4000, 8000]) {
    await after(page, delay);
    await waits(page);
  }
  await page.clock.runFor(STUCK - 15_001);
  await expect(page.getByText(STILL_TRYING)).toBeHidden();
  await expect(reload(page)).toBeHidden();
  await page.clock.runFor(1);
  await expect(page.getByText(STILL_TRYING)).toBeVisible();
  await expect(reload(page)).toBeVisible();

  // With the network down that is why the attempts fail, for however long.
  await context.setOffline(true);
  await expect(page.getByText(STILL_TRYING)).toBeHidden();
  for (let passed = 0; passed < 4 * STUCK; passed += STUCK / 2) {
    await page.clock.runFor(STUCK / 2);
  }
  await expect(page.getByText(STILL_TRYING)).toBeHidden();
  await expect(reload(page)).toBeHidden();
  await expect(bar(page)).toBeVisible();
  // Up again, the 30 seconds begin anew.
  await context.setOffline(false);
  await page.clock.runFor(STUCK - 1);
  await expect(reload(page)).toBeHidden();
  await page.clock.runFor(1);
  await expect(reload(page)).toBeVisible();
  // For ten minutes more it does no more than that.
  for (let passed = 0; passed < 600_000; passed += STUCK) {
    await page.clock.runFor(STUCK);
  }
  expect(loads).toBe(1);

  // The user may reload it. The load screen would hold their click back until
  // the page is connected again, and Reload is gone then.
  await expect(page.locator("#load-screen")).toBeHidden();
  await web.resume();
  await reload(page).click();
  await signedIn(page);
  expect(loads).toBe(2);
  await expect(bar(page)).toBeHidden();
});

test("WLOSS-09: a page that loses the network at once does not speak of tunnels", async ({ page, context, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  await context.setOffline(true);
  await web.pause();
  await waits(page);
  for (let passed = 0; passed < 2 * STUCK; passed += 1000) {
    await page.clock.runFor(1000);
  }
  await expect(bar(page)).toBeVisible();
  await expect(page.getByText(STILL_TRYING)).toBeHidden();
  await expect(reload(page)).toBeHidden();
  await web.resume();
  await context.setOffline(false);
  await connected(page);
});

test("WSEL-07: a page that connects again acknowledges no attention, also when its user came back from the sessions meanwhile", async ({ page, context, web, clocks, used }) => {
  const frames = new Frames(page);
  await watched(page);
  const program = await shown(page, web, clocks, used);
  const state = () => frames.states[program.session];
  // The session asks for attention while the list covers it.
  await page.locator("#open-list").click();
  await expect(page.locator("#list")).toBeVisible();
  await program.writes("\x1b]7501;state=idle\x1b\\");
  await expect.poll(state).toBe("needs_attention");
  const { length } = frames.requests;

  await context.setOffline(true);
  await cut(page);
  await waits(page);
  // Each of these is a way back to the session.
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  await page.keyboard.press("Control+s");
  await page.keyboard.press("Escape");
  delete frames.states[program.session];
  await context.setOffline(false);
  await connected(page);
  // It has the session back, and its user looks at it.
  await expect.poll(state).toBe("needs_attention");
  await shows(page, clocks, "ready");
  await settled(page);
  expect(state()).toBe("needs_attention");
  expect(frames.requests.slice(length)).toEqual([]);

  // Nor does it with the list open as the page connects. The user's own
  // way back from the list does it, as ever.
  await context.setOffline(true);
  await cut(page);
  await waits(page);
  await page.locator("#open-list").click();
  await context.setOffline(false);
  await connected(page);
  await shows(page, clocks, "ready");
  await expect(page.locator("#list")).toBeVisible();
  await settled(page);
  expect(state()).toBe("needs_attention");
  expect(frames.requests.slice(length)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect.poll(state).toBe("acknowledged");
  expect(frames.requests.slice(length)).toEqual(["session_acknowledge"]);
});

test("WLOSS-07: the bar's buttons are pressed with the pointer and the keyboard, also over a panel, and hide nothing that closes one", async ({ page, web, clocks, used }, info) => {
  await watched(page);
  await page.setViewportSize(SIZES.wide);
  const program = await shown(page, web, clocks, used);
  await web.pause();
  await waits(page);
  // The stale session stays while attempts fail.
  const screen = await page.locator("#terminal .xterm-screen").boundingBox();
  await page.screenshot({ path: info.outputPath("wide-waiting.png") });
  // From the session, which takes no key now, Tab goes to the bar.
  await page.locator("#terminal .xterm-screen").click();
  await page.keyboard.press("Tab");
  await expect(retry(page)).toBeFocused();
  let before = (await made(page)).length;
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await made(page)).length).toBe(before + 1);
  // It keeps the keyboard.
  await waits(page);
  await expect(retry(page)).toBeFocused();
  await page.clock.runFor(STUCK);
  await waits(page);
  await expect(reload(page)).toBeVisible();
  await page.screenshot({ path: info.outputPath("wide-after-30-seconds.png") });

  for (const [layout, size] of Object.entries(SIZES)) {
    await page.setViewportSize(size);
    for (const [opens, dialog, closes] of [
      [layout === "wide" ? "#open-list" : "#strip-sessions", "#list", "#close-list"],
      ...(layout === "wide" ? [["#settings", "#settings-panel", "#close-settings"]] : []),
    ]) {
      await page.locator(opens).click();
      await expect(page.locator(dialog)).toBeVisible();
      // Tab goes round the panel and the bar, and nowhere else.
      const reached = new Set<string>();
      for (let presses = 0; presses < 40; presses += 1) {
        await page.keyboard.press("Tab");
        reached.add(
          await page.evaluate((dialog) => {
            const at = document.activeElement as HTMLElement;
            return at.closest("#lost") ? at.id : at.closest(dialog) ? "panel" : `outside: ${at.id}`;
          }, dialog),
        );
      }
      expect([...reached].sort(), dialog).toEqual(["lost-reload", "lost-retry", "panel"]);
      before = (await made(page)).length;
      await retry(page).click();
      await expect.poll(async () => (await made(page)).length).toBe(before + 1);
      await waits(page);
      await page.screenshot({ path: info.outputPath(`${layout}-over-${dialog.slice(1)}.png`) });
      await page.locator(closes).click();
      await expect(page.locator(dialog)).toBeHidden();
    }
    await page.screenshot({ path: info.outputPath(`${layout}-after-30-seconds.png`) });
  }
  await page.setViewportSize(SIZES.wide);
  await expect.poll(() => page.locator("#terminal .xterm-screen").boundingBox()).toEqual(screen);

  // Connected again, the panel that was open is open, and the keyboard that
  // was in the bar is in the panel.
  await page.locator("#open-list").click();
  await page.locator("#search").fill("Fix");
  await retry(page).focus();
  await web.resume();
  await page.keyboard.press("Enter");
  await connected(page);
  await expect(page.locator("#list")).toBeVisible();
  await expect(page.locator("#search")).toHaveValue("Fix");
  await expect.poll(() => page.evaluate(() => document.activeElement?.closest("#list") !== null)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(page.locator("#list")).toBeHidden();
  // The web monitor was started again, so it gives the page nothing back:
  // the old picture is gone once the browser draws, and the session is one choice away.
  await page.clock.runFor(FRAME);
  await expect(page.locator("#terminal .xterm-rows")).not.toContainText("ready");
  await choose(page, "Fixture");
  await program.writes("\r\nagain");
  await shows(page, clocks, "again");
  await page.keyboard.type("z");
  await program.gets("z");
});

test("the bar's buttons lie over nothing that opens or closes a panel, however wide the page is", async ({ page, web, clocks, used }, info) => {
  await watched(page);
  await shown(page, web, clocks, used);
  await web.pause();
  await waits(page);
  await page.clock.runFor(STUCK);
  await waits(page);
  await expect(reload(page)).toBeVisible();
  /** How many of `parts` are shown, and the bar's buttons that take a press on the middle of one. */
  const covers = (parts: string[]) =>
    page.evaluate((parts) => {
      const shown = parts.map((part) => document.querySelector(part) as HTMLElement).filter((part) => part.offsetParent);
      const over = shown.map((part) => {
        const { x, y, width, height } = part.getBoundingClientRect();
        return document.elementFromPoint(x + width / 2, y + height / 2)?.closest("#lost button")?.id;
      });
      return { shown: shown.length, over: over.filter((id) => id) };
    }, parts);
  for (const width of [320, 390, 600, 700, 760, 820, 900, 1000, 1060, 1120, 1200, 1280, 1600]) {
    await page.setViewportSize({ width, height: 800 });
    const wide = width >= 700;
    await expect(page.locator(wide ? "#header" : "#strip")).toBeVisible();
    const openers = wide ? ["#open-list", "#collapse", "#settings", "#smaller-font", "#larger-font"] : ["#strip-sessions"];
    expect(await covers(openers), `${width}`).toEqual({ shown: openers.length, over: [] });
    await page.screenshot({ path: info.outputPath(`${width}.png`) });
    for (const [opens, closes] of wide ? [["#open-list", "#close-list"], ["#settings", "#close-settings"]] : [["#strip-sessions", "#close-list"]]) {
      await page.locator(opens).click();
      expect(await covers([closes]), `${width} ${closes}`).toEqual({ shown: 1, over: [] });
      await page.locator(closes).click();
      await expect(page.locator(closes)).toBeHidden();
    }
    for (const button of [retry(page), reload(page)]) {
      await expect(button).toBeInViewport({ ratio: 1 });
      await button.click({ trial: true });
    }
  }
});

for (const [code, says] of [
  [4005, "Closed because too many web views were open"],
  [4006, "The web monitor has no room for another web view"],
] as const) test(`a page that is closed with ${code} says why and connects again only when its user asks`, async ({ page, web, clocks, used }) => {
  await watched(page);
  await pair(page, web, clocks, used);
  let sockets = 0;
  await page.routeWebSocket(/\/socket/, (socket) => {
    sockets += 1;
    void socket.close({ code });
  });
  await page.reload();
  await expect(page.locator("#lost-says")).toHaveText(says);
  await expect(page.locator("#lost-trying")).toBeHidden();
  await page.clock.runFor(120_000);
  expect(sockets).toBe(1);
  await retry(page).click();
  await expect.poll(() => sockets).toBe(2);
});

test("a page that loses its connection before it showed anything shows the bar alone, and the web view once it is connected", async ({ page, web, clocks, used }, info) => {
  await watched(page);
  await pair(page, web, clocks, used);
  let refused = true;
  await page.routeWebSocket(/\/socket/, (socket) => {
    if (refused) {
      void socket.close({ code: 4002 });
    } else {
      socket.connectToServer();
    }
  });
  await page.reload();
  await waits(page);
  await expect(page.locator("#lost-says")).toHaveText("The web monitor was stopped");
  // It was never told anything.
  await expect(page.locator("#lost-at")).toBeEmpty();
  await expect(page.locator("#load-screen")).toBeHidden();
  for (const [layout, size] of Object.entries(SIZES)) {
    await page.setViewportSize(size);
    for (const part of ["#sidebar", "#header", "#terminal", "#strip", "#pairing", "#list"]) {
      await expect(page.locator(part)).toBeHidden();
    }
    await expect(retry(page)).toBeInViewport({ ratio: 1 });
    await page.screenshot({ path: info.outputPath(`${layout}-nothing-shown.png`) });
  }
  await page.setViewportSize(SIZES.wide);
  refused = false;
  await waits(page);
  await retry(page).click();
  await connected(page);
  await signedIn(page);
  await expect(page.locator("#sidebar")).toBeVisible();
});
