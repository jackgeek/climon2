// WLOSS-02 and WLOSS-03 at the Page layer (#1385): what a page shows from
// the moment its connection is lost, and what becomes of what its user does
// then. Every expectation is written from those two rows, from resolutions
// #1015 (items 1 to 5, 8 and 9) and #1139 (items 1 to 5), and from the close
// codes of the web view protocol. What a page shows is read from the
// browser.
//
// How a page connects again is reconnect.spec.ts's. The key row has no keys
// yet (#1393), so that part of WLOSS-03 comes with its ticket. The snapshot
// that can still be copied is copy.spec.ts's.
import type { Locator, Page } from "@playwright/test";
import { FRAME, choose, shows } from "../drawn";
import { PREFERENCES, asked, fed, feed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { pastes } from "../input-method";
import { Program } from "../program";
import { REST, resizeWindow } from "../room";
import { copies, seen, wheel } from "../scrolling";
import { shown } from "../shown";
import { waitFor } from "../web-monitor";

declare global {
  /** How many times something was written into the bar since the test began to count. */
  var written: number;
}

const UNCERTAIN = "Connection lost. Reconnecting...";

/** What the bar says for each way a connection ends. */
const REASONS: [code: number | undefined, says: string][] = [
  [undefined, UNCERTAIN],
  [1006, UNCERTAIN],
  [4001, "The web monitor is restarting"],
  [4002, "The web monitor was stopped"],
  [4004, "This address is no longer served"],
];

/** How long the page waits for its web monitor to say something, in ms of the page's clock. */
const SILENCE = 15_000;

/** How long the bar flashes, in ms of the page's clock. */
const FLASH = 600;

const WIDE = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };

const bar = (page: Page) => page.locator("#lost");
const live = { view: "live", control: "controlling", message: null, older_omitted: false };

/** Rows `from` to `to`, each with its number, after a line end. */
function numbered(from: number, to: number): string {
  return Array.from({ length: to - from + 1 }, (_, at) => `\r\nrow ${from + at}.`).join("");
}

/** Where `part` is on the page. */
async function box(part: Locator): Promise<{ x: number; y: number; width: number; height: number }> {
  const found = await part.boundingBox();
  if (!found) {
    throw new Error("a part of the page is not to be seen");
  }
  return found;
}

/** Lets frames of the page's clock alone pass until `find` gives something. Its web monitor may be stopped. */
async function frames<T>(page: Page, what: string, find: () => Promise<T | undefined>): Promise<T> {
  return waitFor(what, async () => {
    await page.clock.runFor(FRAME);
    return find();
  });
}

/** The bar of `page` flashes now, for 600 ms of the page's clock and no longer. */
async function flashes(page: Page): Promise<void> {
  await expect(bar(page)).toHaveClass("flash");
  await page.clock.runFor(FLASH - 1);
  await expect(bar(page)).toHaveClass("flash");
  await page.clock.runFor(1);
  await expect(bar(page)).toHaveClass("");
}

/**
 * Whether the bar of `page` lies over every other part of the web view, and
 * whether it is among what an open panel leaves unusable. The bar takes no
 * click, so the browser names what is under it when it is asked what is at
 * a point. What lies on top is read from the order of the web view's parts:
 * the bar and they are all the web view's children.
 */
function onTop(page: Page): Promise<{ above: boolean; inert: boolean }> {
  return page.evaluate(() => {
    const lost = document.getElementById("lost") as HTMLElement;
    const order = (part: Element) => Number(getComputedStyle(part).zIndex) || 0;
    const others = [...(lost.parentElement as HTMLElement).children].filter((part) => part !== lost);
    return { above: others.every((part) => order(part) < order(lost)), inert: lost.closest("[inert]") !== null };
  });
}

/** How each part of `page` that shows something stale is drawn. */
function stale(page: Page) {
  return page.evaluate(() => {
    const drawn = (id: string) => getComputedStyle(document.getElementById(id) as HTMLElement);
    return {
      view: (document.getElementById("view") as HTMLElement).className.split(" ").includes("stale"),
      grey: ["header", "strip", "said", "list-rows"].map((id) => drawn(id).filter),
      hatched: drawn("sidebar").backgroundImage.startsWith("repeating-linear-gradient"),
    };
  });
}

test("WLOSS-02: the bar says at once what is lost and when the page was last told something, and says it once", async ({ page, web }) => {
  for (const [code, says] of REASONS) {
    await fed(page, web, [PREFERENCES, sessions([row("1", { title: "vim" })]), { type: "selection", session: "1", ...live }]);
    await expect(bar(page)).toBeHidden();
    expect(await stale(page)).toEqual({ view: false, grey: ["none", "none", "none", "none"], hatched: false });
    await page.clock.runFor(7000);
    await tell(page, [{ type: "ping" }]);
    const last = await page.evaluate(() => new Date(Date.now()).toTimeString().slice(0, 8));
    await page.clock.runFor(4000);
    await page.evaluate(() => {
      globalThis.written = 0;
      const count = (records: MutationRecord[]) => {
        written += records.filter(({ type }) => type !== "attributes").length;
      };
      const observed = { subtree: true, childList: true, characterData: true, attributes: true };
      new MutationObserver(count).observe(document.getElementById("lost") as HTMLElement, observed);
    });
    await page.evaluate((code) => ends(code), code);
    // No time passes on the page's clock: the bar is there at once.
    await expect(bar(page)).toBeVisible();
    await expect(bar(page)).toHaveRole("alert");
    await expect(page.locator("#lost-says")).toHaveText(says);
    await expect(page.locator("#lost-at")).toHaveText(`last update ${last}`);
    expect(await stale(page)).toEqual({ view: true, grey: Array(4).fill("grayscale(1)"), hatched: true });
    // Its words were written once, each part of them, and a flash writes none.
    expect(await page.evaluate(() => written)).toBe(2);
    await page.locator("#terminal").click();
    await page.keyboard.type("k");
    await flashes(page);
    expect(await page.evaluate(() => written)).toBe(2);
    await expect(page.locator("#lost-says")).toHaveText(says);
    expect(await asked(page, "session_select")).toEqual([]);
  }
});

test("WLOSS-02: a lost connection leaves the session as it was, to be read, under a bar that lies over a panel too", async ({ page, web, clocks, used }, info) => {
  await page.setViewportSize(WIDE);
  const sent = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await program.writes(numbered(1, 100));
  await shows(page, clocks, "row 100.");
  await page.locator("#open-list").click();
  const panel = page.getByRole("dialog", { name: "Sessions" });
  await expect(panel).toBeVisible();
  const room = () => Promise.all(["#terminal", "#terminal .xterm-screen"].map((part) => box(page.locator(part))));
  const before = { room: await room(), rows: await seen(page), sizes: sent.sizes.length, shows: sent.shows.length };

  // The web monitor is stopped, and says so as it closes the page's socket.
  await web.pause();
  await expect(bar(page)).toBeVisible();
  await expect(page.locator("#lost-says")).toHaveText("The web monitor was stopped");
  await expect(page.locator("#lost-at")).toHaveText(/^last update \d\d:\d\d:\d\d$/);
  await page.screenshot({ path: info.outputPath("wide-over-a-panel.png") });
  // It lies at the top of the page, over the panel, and is none of what
  // the panel leaves unusable.
  const [over, under] = await Promise.all([box(bar(page)), box(panel)]);
  expect(over.y).toBe(0);
  expect(over.x).toBeLessThan(under.x + under.width);
  expect(await onTop(page)).toEqual({ above: true, inert: false });
  expect((await stale(page)).view).toBe(true);
  // A panel is closed as before.
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  await page.screenshot({ path: info.outputPath("wide-with-a-reason.png") });
  // Settings, a dialog of its own, lies under the bar too, and its Close
  // button closes it.
  await page.locator("#settings").click();
  const settings = page.locator("#settings-panel");
  await expect(settings).toBeVisible();
  expect(await onTop(page)).toEqual({ above: true, inert: false });
  expect((await box(bar(page))).y).toBe(0);
  await page.screenshot({ path: info.outputPath("wide-over-settings.png") });
  await page.locator("#close-settings").click();
  await expect(settings).toBeHidden();

  // The session has the size and the rows it had, and takes nothing.
  expect(await room()).toEqual(before.room);
  expect(await seen(page)).toEqual(before.rows);
  await expect(page.locator("#terminal textarea")).toHaveJSProperty("readOnly", true);
  // It is scrolled, by the wheel and by the keys of a history, and copied.
  await wheel(page, -400);
  const back = await frames(page, "older rows", async () => {
    const rows = await seen(page);
    return rows.includes("row 100.") ? undefined : rows;
  });
  await page.locator("#terminal .xterm-screen").click();
  await page.keyboard.press("PageUp");
  const further = await frames(page, "rows older still", async () => {
    const rows = await seen(page);
    return rows[0] === back[0] ? undefined : rows;
  });
  // A key that moves the user threw nothing away: the bar did not flash.
  await expect(bar(page)).toHaveClass("");
  const text = further.find((one) => one.startsWith("row ")) as string;
  expect(await copies(page, () => page.clock.runFor(FRAME), text)).toBe(text);
  await expect(bar(page)).toHaveClass("");
  // Nothing of all that was said to the web monitor, whose socket is closed.
  expect([sent.sizes.length, sent.shows.length]).toEqual([before.sizes, before.shows]);
  expect(await program.got()).toBe("");
  await web.resume();
});

test("WLOSS-02: the banner of a session that is itself reconnecting is another thing than the bar, in both layouts", async ({ page, web }, info) => {
  const banner = page.locator("#banner");
  const words = "Disconnected · Reconnecting... · read-only history";
  for (const [layout, size] of Object.entries({ wide: WIDE, phone: PHONE })) {
    await page.setViewportSize(size);
    await given(page, web, "live");
    await tell(page, [
      sessions([row("1", { title: "Fixture", state: "disconnected", letter: "D", status: "Disconnected" })]),
      { type: "selection", session: "1", view: "history", control: "history", message: words, older_omitted: false },
      { type: "show", restoration: 2, session: "1", columns: 60, rows: 30 },
    ]);
    await page.evaluate((output) => gives(output), numbered(1, 40).slice(2));
    await frames(page, "the newest row", async () => ((await seen(page)).includes("row 40.") ? true : undefined));
    await expect(banner).toHaveText(words);
    const room = await box(page.locator("#terminal"));
    const reports = (await asked(page, "report")).length;

    await page.evaluate(() => ends());
    await expect(bar(page)).toBeVisible();
    await expect(page.locator("#lost-says")).toHaveText(UNCERTAIN);
    await page.screenshot({ path: info.outputPath(`${layout}-history-with-its-banner.png`) });
    // Both are in sight whole, the bar above the banner, and each says its own.
    await expect(banner).toHaveText(words);
    await expect(banner).toBeInViewport({ ratio: 1 });
    await expect(bar(page)).toBeInViewport({ ratio: 1 });
    const [over, under] = await Promise.all([box(bar(page)), box(banner)]);
    expect(over.y + over.height, layout).toBeLessThanOrEqual(under.y);
    // They differ in more than a colour: in their place, their shape and what they are to a screen reader.
    const looks = await page.evaluate(() =>
      ["lost", "banner"].map((id) => {
        const part = document.getElementById(id) as HTMLElement;
        const { backgroundColor, borderBottomWidth } = getComputedStyle(part);
        return { backgroundColor, borderBottomWidth, role: part.getAttribute("role"), inSession: part.closest("#terminal") !== null };
      }),
    );
    expect(looks[0]).toMatchObject({ role: "alert", inSession: false, borderBottomWidth: "2px" });
    expect(looks[1]).toMatchObject({ role: "status", inSession: true, borderBottomWidth: "0px" });
    expect(looks[0].backgroundColor).not.toBe(looks[1].backgroundColor);
    // The session's room is the one it had, and no other is reported.
    expect(await box(page.locator("#terminal")), layout).toEqual(room);
    await page.clock.runFor(REST);
    expect((await asked(page, "report")).length).toBe(reports);
  }
});

test("WLOSS-02: in the phone layout the bar covers the top of the page and the session keeps its size", async ({ page, web }, info) => {
  await page.setViewportSize(PHONE);
  await given(page, web, `live session${numbered(2, 9)}`);
  await tell(page, [sessions([row("1", { title: "Fixture" })])]);
  await frames(page, "the session", async () => ((await seen(page)).includes("row 9.") ? true : undefined));
  const room = await box(page.locator("#terminal"));
  const screen = await box(page.locator("#terminal .xterm-screen"));
  await page.evaluate(() => ends(4004));
  await expect(bar(page)).toBeVisible();
  await page.screenshot({ path: info.outputPath("phone-with-a-reason.png") });
  expect(await box(bar(page))).toEqual({ x: 0, y: 0, width: PHONE.width, height: 56 });
  await expect(page.locator("#lost-says")).toHaveText("This address is no longer served");
  expect(await box(page.locator("#terminal"))).toEqual(room);
  expect(await box(page.locator("#terminal .xterm-screen"))).toEqual(screen);
  // The sheet is opened and closed under it.
  await page.locator("#strip-sessions").click();
  await expect(page.locator("#list")).toBeVisible();
  await page.screenshot({ path: info.outputPath("phone-over-a-sheet.png") });
  expect(await box(bar(page))).toEqual({ x: 0, y: 0, width: PHONE.width, height: 56 });
  await page.locator("#close-list").click();
  await expect(page.locator("#list")).toBeHidden();
});

test("WLOSS-03: nothing typed, pasted or chosen while the connection is lost reaches a session, and nothing in flight is sent again @all", async ({ page, web, clocks, used }, info) => {
  await page.setViewportSize(WIDE);
  const sent = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const other = await Program.start(web, "Other", used);
  await program.writes(numbered(1, 100));
  await shows(page, clocks, "row 100.");
  await expect(page.locator("#sessions button").filter({ hasText: "Other" })).toBeVisible();
  await page.keyboard.type("a");
  await program.gets("a");

  // The web monitor reads nothing for a while: what is typed now is in
  // flight when the page gives the connection up.
  process.kill(web.pid, "SIGSTOP");
  try {
    await page.keyboard.type("x");
    await expect.poll(() => sent.typed.map(([, input]) => input).join("")).toBe("ax");
    await expect(bar(page)).toBeHidden();
    // The moment itself is WLOSS-01's: here it is enough that it has come.
    await page.clock.runFor(SILENCE);
    await expect(bar(page)).toBeVisible();
    await expect(page.locator("#lost-says")).toHaveText(UNCERTAIN);
    await page.screenshot({ path: info.outputPath("wide-without-a-reason.png") });

    // Typed, pasted and chosen: each is thrown away, and the bar flashes.
    await page.keyboard.type("y");
    await flashes(page);
    await pastes(page, "PASTED");
    await flashes(page);
    await choose(page, "Other");
    await flashes(page);
    await expect(page.locator('#sessions [aria-current="true"]')).toContainText("Fixture");
    // The buttons that ask the web monitor for something are disabled.
    // The palette, the composer, the key bindings, Settings, the size of the text, full screen and the button of a touch device's keyboard ask it for nothing, and work.
    // The copy panel opens too, and says that it needs the connection (copy.spec.ts).
    const works = "#commands, #compose, #copy, #keys, #settings, #smaller-font, #larger-font, #full-screen, #touch-keyboard";
    for (const button of await page.locator(`#toolbar button:not(${works})`).all()) {
      await expect(button).toBeDisabled();
    }
    // Scrolling and a panel go on as before.
    await wheel(page, -400);
    await frames(page, "older rows", async () => ((await seen(page)).includes("row 100.") ? undefined : true));
    await page.locator("#open-list").click();
    await expect(page.locator("#list")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator("#list")).toBeHidden();
    await expect(bar(page)).toHaveClass("");
  } finally {
    process.kill(web.pid, "SIGCONT");
  }

  // The page connects again by itself, has its session back, and its user
  // types. What was in flight came to the session once or not at all.
  // Nothing that was done during the loss came, and nothing comes twice.
  await expect(bar(page)).toBeHidden();
  await shows(page, clocks, "row 100.");
  await page.keyboard.type("z");
  const got = await waitFor("the session to get z", async () => {
    const got = await program.got();
    return got.endsWith("z") ? got : undefined;
  });
  expect(["az", "axz"]).toContain(got);
  // Nor later: the web monitor's time for a lost web view passes, a few
  // seconds at a time, so that this page and the web monitor go on
  // hearing of each other.
  for (let passed = 0; passed < SILENCE; passed += 4000) {
    await clocks.advance(4000);
  }
  await page.keyboard.type("!");
  await program.gets(`${got}!`);
  expect(await other.got()).toBe("");
});

test("WLOSS-03: a page whose connection is lost sends nothing more, whatever its user does", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await given(page, web, "live");
  await tell(page, [sessions([row("1", { title: "Fixture" }), row("2", { title: "Other" })])]);
  await frames(page, "the session", async () => ((await seen(page)).includes("live") ? true : undefined));
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await page.keyboard.type("a");
  await expect.poll(() => input(page)).toEqual(["input a"]);
  // A paste whose parts are not all acknowledged: the rest of it waits.
  await pastes(page, "p".repeat(1_000_000));
  const all = () => page.evaluate(() => sent.length);
  await page.evaluate(() => ends());
  await expect(bar(page)).toBeVisible();
  const before = await all();
  // The socket is still there to be written to: the page writes nothing.
  await page.keyboard.type("y");
  await pastes(page, "PASTED");
  await choose(page, "Other");
  await page.locator("#terminal .xterm-screen").click();
  await page.keyboard.type("y");
  // A preference chosen now holds on this page, and is not sent.
  await page.locator("#collapse").click();
  await expect(page.locator("#sidebar")).toHaveClass(/collapsed/);
  // Nor is another size of the text, which changes here and in no session.
  const rows = page.locator("#terminal .xterm-rows");
  await expect(rows).toHaveCSS("font-size", "13px");
  await page.locator("#larger-font").click();
  await page.locator("#larger-font").click();
  await expect(rows).toHaveCSS("font-size", "15px");
  expect(await seen(page)).toContain("live");
  await page.locator("#smaller-font").click();
  await expect(rows).toHaveCSS("font-size", "14px");
  await resizeWindow(page, 900, 500);
  await page.clock.runFor(REST);
  await page.clock.runFor(SILENCE);
  expect(await all()).toBe(before);
  expect(await input(page)).toEqual(["input a"]);
});

test("WLOSS-03: Take control is disabled while the connection is lost", async ({ page, web }) => {
  const elsewhere = { view: "placeholder", control: "not_controlling", message: "This session is being viewed elsewhere." };
  const has = { view: "live", control: "controlling", message: null };
  // The page had the session, and another took it: it does not take it back by itself (WSEL-03).
  const told = [has, elsewhere].map((state) => ({ type: "selection", session: "1", ...state, older_omitted: false }));
  await fed(page, web, [PREFERENCES, sessions([row("1", { title: "vim" })]), ...told]);
  const button = page.getByRole("button", { name: "Take control" });
  await expect(button).toBeEnabled();
  await page.evaluate(() => ends());
  await expect(bar(page)).toBeVisible();
  await expect(button).toBeDisabled();
  // A change of the window draws the page again, and leaves it so.
  await resizeWindow(page, 900, 500);
  await expect(button).toBeDisabled();
  expect(await asked(page, "session_take_control")).toEqual([]);
});

for (const early of [true, false]) {
  test(`#2366: a session's new picture that comes ${early ? "before" : "after"} the preferences is what the page shows once it is connected again @all`, async ({ page, web, clocks }) => {
    await given(page, web, "the lost picture");
    await shows(page, clocks, "the lost picture");
    await page.evaluate(() => ends());
    const picture = async () => {
      await tell(page, [{ type: "show", restoration: 7, session: "1", columns: 60, rows: 10 }]);
      await page.evaluate(() => gives("the new picture"));
    };
    const live = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
    await feed(page, [sessions([row("1", { title: "Fixture" })]), live]);
    if (early) {
      await picture();
    }
    await tell(page, [PREFERENCES]);
    await expect(page.locator("#lost")).toBeHidden();
    if (!early) {
      // Of the picture that was lost, nothing is left meanwhile.
      await clocks.advance(FRAME);
      expect((await seen(page)).join("")).toBe("");
      await picture();
    }
    await clocks.advance(FRAME);
    expect((await seen(page)).join("")).toBe("the new picture");
  });
}
