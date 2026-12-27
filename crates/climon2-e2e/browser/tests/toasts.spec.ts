// WTOAST-01 and WTOAST-02 at the Page layer (#1399), and what an announcement
// looks like (WTOAST-03, #1400): what a page does with the toast that its
// web monitor has it show, and where it puts it. Every expectation is
// written from those rows, from resolutions #1137, #1139, #1141 and #241, and
// from the web view protocol's `toast`.
//
// In the first test the web monitor, its sessions and both web views are
// real. The others feed a page what a web monitor would tell it, so that a
// toast comes at a moment that the test knows. That there is one queue, and
// who is told of what, is held at the Web layer (`tests/web_toasts.rs`).
// What a toast covers is read from the browser: what lies under it.
import type { Page } from "@playwright/test";
import { choose, drawing, shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { Frames } from "../frames";
import { expect, test } from "../harness";
import { signedIn } from "../pairing";
import { Program } from "../program";
import { FRAMED, inFrame, resizeWindow } from "../room";
import { shown } from "../shown";
import { SHOWN, listens, toastGoes, toastHeard } from "../toast";
import type { WebMonitor } from "../web-monitor";
const WIDE = { width: 1280, height: 800 };
const PHONE = { width: 390, height: 844 };
const LAYOUTS = [
  { name: "wide", ...WIDE },
  { name: "phone", ...PHONE },
];
const OVERFLOW = "More events occurred. Check sessions list";

const box = (page: Page) => page.locator("#toast");
const words = (page: Page) => page.locator("#toast-line");

/** The message that has a web view show the toast `id`. */
function toast(id: number, rest: object = {}): object {
  const about = { state: null, session: "2", machine: null, text: "api • cargo build", detail: null };
  return { type: "toast", toast: { id, kind: "attention", ...about, remaining_ms: SHOWN, ...rest } };
}
const NONE = { type: "toast", toast: null };

const ROWS = [
  row("1", { title: "Fixture" }),
  row("2", { title: "cargo build", name: "api", colour: "red", state: "needs_attention", letter: "!", status: "Needs attention" }),
  ...Array.from({ length: 6 }, (_, at) => row(`${at + 3}`, { title: `other ${at}` })),
];
const SELECTION = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };

/** Has `page` show the session 1 among others, on a socket of the test's. */
async function stands(page: Page, web: WebMonitor, { width, height } = WIDE): Promise<void> {
  await page.setViewportSize({ width, height });
  await fed(page, web, [PREFERENCES, sessions(ROWS), SELECTION]);
  await expect(page.locator("#load-screen")).toBeHidden();
}

/** The numbers of the toasts that `page` answered with `type`, in order. */
const answers = async (page: Page, type: string) => (await asked(page, type)).map(({ toast }) => toast);

/** Where the toast is on the page. */
async function place(page: Page): Promise<{ x: number; y: number; width: number; height: number }> {
  await expect(box(page)).toBeVisible();
  return (await box(page).boundingBox()) as { x: number; y: number; width: number; height: number };
}

/** What the toast lies over that it must be clear of: each control and field, a confirmation and the bar, by its ID or its text. */
function covers(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const toast = document.getElementById("toast") as HTMLElement;
    const { left, top, right, bottom } = toast.getBoundingClientRect();
    const found = new Set<string>();
    for (let x = left + 1; x < right; x += 3) {
      for (let y = top + 1; y < bottom; y += 3) {
        const under = document.elementsFromPoint(x, y).filter((one) => !toast.contains(one));
        const kept = under[0]?.closest("#delete-panel, #pair-panel, #lost, button, input");
        if (kept) {
          found.add(kept.id || (kept.textContent as string));
        }
      }
    }
    return [...found];
  });
}

test("WTOAST-01: one queue shows one toast at a time in both web views, a dismissal removes it in both, a tap goes to its session and viewing it clears it @all", async ({ page, context, web, clocks, used }) => {
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  const other = await context.newPage();
  listens(other);
  await other.goto(web.address);
  await signedIn(other);
  const views = [page, other];
  const names = ["Amber", "Beryl", "Coral", "Drift", "Ember"];
  const programs: Program[] = [];
  for (const name of names) {
    programs.push(await Program.start(web, name, used));
  }
  const both = async (text: string) => {
    for (const view of views) {
      await expect(words(view)).toHaveText(text);
    }
  };
  // Each is raised once the one before it is known, so that their order is.
  for (const raised of programs) {
    await raised.writes("\x1b]7501;state=idle\x1b\\");
    await expect.poll(() => frames.states[raised.session]).toBe("needs_attention");
  }
  await both(names[0]);

  // Dismissed in one, it is gone from both, and acknowledges nothing.
  await other.locator("#toast-dismiss").click();
  await both(names[1]);
  expect(frames.states[programs[0].session]).toBe("needs_attention");

  // A tap goes to its session, in that web view alone.
  await page.locator("#toast-go").click();
  await expect(page.locator('#sessions [aria-current="true"]')).toContainText(names[1]);
  await both(names[2]);
  await expect(other.locator('#sessions [aria-current="true"]')).not.toContainText(names[1]);
  await expect(page.locator("#terminal textarea")).toBeFocused();

  // The session of the third is chosen in the list.
  await choose(page, names[2]);
  await both(OVERFLOW);

  // It stands for the last two. The three seconds pass on the clocks that the test moves.
  await toastHeard(...views);
  await clocks.advance(SHOWN - 1);
  await both(OVERFLOW);
  await toastGoes(clocks, views, 1);
  for (const missed of programs.slice(3)) {
    expect(frames.states[missed.session]).toBe("needs_attention");
  }
  await choose(page, program.title);
  await program.writes("still here");
  await shows(page, clocks, "still here");
});

for (const { name, ...size } of LAYOUTS) {
  test(`WTOAST-02: a toast shows at its agreed place over the session, is said once and keeps the session from being viewed: ${name} @all`, async ({ page, web }) => {
    await stands(page, web, size);
    await tell(page, [toast(7, { machine: "desk" })]);
    const { x, y, width, height } = await place(page);
    if (name === "phone") {
      expect([x, y, width]).toEqual([8, 8, PHONE.width - 16]);
    } else {
      // 8 pixels from the inner side of the frame round the session.
      const session = await inFrame(page);
      expect(x + width).toBeCloseTo(WIDE.width - FRAMED - 8, 0);
      expect(y).toBeCloseTo(session.y + 8, 0);
      expect(x).toBeGreaterThan(session.x);
    }
    expect(height).toBeLessThan(60);
    await expect(page.locator("#toast-machine")).toHaveText("desk");
    await expect(page.locator("#toast-name")).toHaveText("api");
    await expect(page.locator("#toast-name")).toHaveCSS("color", "rgb(224, 108, 117)");
    await expect(page.locator("#toast-rest")).toHaveText("cargo build");
    expect(await answers(page, "toast_shown")).toEqual([7]);
    expect((await asked(page, "report")).at(-1)).toMatchObject({ presence: "glanced" });
    // Attention interrupts a screen reader, which hears it as it is drawn.
    await expect(page.locator("#toast-alert")).toHaveText("desk api • cargo build Needs attention");
    await expect(page.locator("#toast-status")).toBeEmpty();
    await tell(page, [toast(8, { kind: "succeeded" })]);
    await expect(page.locator("#toast-alert")).toBeEmpty();
    await expect(page.locator("#toast-status")).toHaveText("api • cargo build Succeeded");
    // The web monitor ends it, and not the page.
    await page.clock.runFor(10_000);
    await expect(box(page)).toBeVisible();
    await tell(page, [NONE]);
    await expect(box(page)).toBeHidden();
    await expect(page.locator("#toast-status")).toBeEmpty();
    expect((await asked(page, "report")).at(-1)).toMatchObject({ presence: "viewed" });
    expect(await answers(page, "toast_blocked")).toEqual([]);
  });

  test(`WTOAST-02: a toast covers no control of a panel, and a tap leaves the panel for its session: ${name} @all`, async ({ page, web }) => {
    await stands(page, web, size);
    const [list, settings] = name === "phone" ? ["#strip-sessions", undefined] : ["#open-list", "#settings"];
    for (const way of [list, settings]) {
      if (way) {
        await page.locator(way).click();
        const at = page.locator(":focus");
        const had = await at.getAttribute("id");
        await tell(page, [toast(1)]);
        await place(page);
        expect(await covers(page)).toEqual([]);
        // It takes no keyboard, and is no Tab stop.
        await expect(at).toHaveId(had as string);
        for (let press = 0; press < 12; press += 1) {
          await page.keyboard.press("Tab");
          expect(await page.evaluate(() => document.activeElement?.closest("#toast"))).toBeNull();
        }
        await page.locator("#toast-go").click();
        await expect(page.locator("#list, #settings-panel").filter({ visible: true })).toHaveCount(0);
        await expect(page.locator("#terminal textarea")).toBeFocused();
        await tell(page, [NONE]);
      }
    }
    const taps = name === "phone" ? 1 : 2;
    expect(await answers(page, "toast_dismissed")).toEqual(Array(taps).fill(1));
    expect((await asked(page, "session_select")).map(({ session }) => session)).toEqual(Array(taps).fill("2"));
  });

  test(`WTOAST-02: a toast lies beside a confirmation and never over it, and a tap cancels it: ${name} @all`, async ({ page, web }) => {
    await stands(page, web, size);
    if (name === "phone") {
      await page.locator("#strip-sessions").click();
      await page.locator("#search").focus();
    } else {
      await page.locator('#sessions button[data-session="3"]').focus();
    }
    await page.keyboard.press("Delete");
    await expect(page.locator("#delete-panel")).toBeVisible();
    await tell(page, [toast(1, { text: "x".repeat(200) })]);
    await place(page);
    expect(await covers(page)).toEqual([]);
    await page.locator("#toast-go").click();
    await expect(page.locator("#delete-panel")).toBeHidden();
    expect(await asked(page, "session_delete")).toEqual([]);
    expect(await asked(page, "session_select")).toHaveLength(1);
  });

  test(`WTOAST-03: an announcement shows in its own colour in place of the toast that showed, as text alone, and leads to no session: ${name} @all`, async ({ page, web }) => {
    await stands(page, web, size);
    await tell(page, [toast(7)]);
    await expect(words(page)).toHaveText("api • cargo build");
    await expect(box(page)).toHaveCSS("border-top-color", "rgb(229, 192, 123)");
    // A name is in quotes, whatever a browser put in it.
    const text = `Revoked "<b>Pho\\"ne</b>${"n".repeat(50)}" (9ce2277e) at https://web.example.com:8443, in "Laptop" (93f48a3c)`;
    const about = { kind: "announcement", state: null, session: null, text };
    await tell(page, [toast(8, about)]);
    await expect(words(page)).toHaveText(text);
    await expect(box(page)).toHaveAttribute("data-kind", "announcement");
    await expect(box(page)).toHaveCSS("border-top-color", "rgb(97, 175, 239)");
    await expect(box(page).locator("b")).toHaveCount(0);
    await expect(page.locator("#toast-name")).toBeEmpty();
    // All of it is on the page, however long it is.
    const { x, y, width, height } = await place(page);
    expect(x).toBeGreaterThanOrEqual(0);
    expect(x + width).toBeLessThanOrEqual(size.width);
    expect(y + height).toBeLessThan(size.height / 2);
    // None of its words is cut: they wrap.
    const cut = await page.locator("#toast-rest").evaluate((rest) => rest.scrollWidth > rest.clientWidth || rest.scrollHeight > rest.clientHeight);
    expect(cut).toBe(false);
    const rest = (await page.locator("#toast-rest").boundingBox()) as { x: number; y: number; width: number; height: number };
    expect(rest.x).toBeGreaterThanOrEqual(x);
    expect(rest.x + rest.width).toBeLessThanOrEqual(x + width);
    expect(rest.y + rest.height).toBeLessThanOrEqual(y + height);
    expect(await covers(page)).toEqual([]);
    // It interrupts a screen reader.
    await expect(page.locator("#toast-alert")).toHaveText(text);
    expect(await answers(page, "toast_shown")).toEqual([7, 8]);
    // A tap dismisses it in this web view, and goes nowhere.
    await page.locator("#toast-go").click();
    expect(await answers(page, "toast_dismissed")).toEqual([8]);
    expect(await asked(page, "session_select")).toEqual([]);
    // The toast it interrupted is back, as the web monitor has it.
    await tell(page, [toast(9)]);
    await expect(words(page)).toHaveText("api • cargo build");
    await expect(box(page)).toHaveCSS("border-top-color", "rgb(229, 192, 123)");
  });
}

test("#2114: a toast about keys that may not have arrived is in the colour of an error, whole, and leads to its session @all", async ({ page, web }) => {
  await stands(page, web, { width: PHONE.width, height: PHONE.height });
  const text = "Some keys may not have reached api. Check before typing them again.";
  await tell(page, [toast(1, { kind: "unconfirmed", state: null, machine: "desk", text })]);
  await place(page);
  await expect(box(page)).toHaveCSS("border-top-color", "rgb(224, 108, 117)");
  await expect(page.locator("#toast-machine")).toHaveText("desk");
  await expect(page.locator("#toast-rest")).toHaveText(text);
  const cut = await page.locator("#toast-rest").evaluate((rest) => rest.scrollWidth > rest.clientWidth || rest.scrollHeight > rest.clientHeight);
  expect(cut).toBe(false);
  await expect(page.locator("#toast-status")).toHaveText(`desk ${text}`);
  await page.locator("#toast-go").click();
  expect((await asked(page, "session_select")).map(({ session }) => session)).toEqual(["2"]);
});

test("WTOAST-02: with a confirmation where it would go a toast waits, and shows as soon as that is closed @all", async ({ page, web }) => {
  await stands(page, web, { width: 720, height: 260 });
  await page.locator('#sessions button[data-session="3"]').focus();
  await page.keyboard.press("Delete");
  await expect(page.locator("#delete-panel")).toBeVisible();
  await tell(page, [toast(1, { text: "x".repeat(200) })]);
  await expect(box(page)).toBeHidden();
  expect(await answers(page, "toast_blocked")).toEqual([1]);
  expect(await answers(page, "toast_shown")).toEqual([]);
  await expect(page.locator("#toast-alert")).toBeEmpty();
  await page.keyboard.press("Escape");
  await place(page);
  expect(await answers(page, "toast_shown")).toEqual([1]);
  // One that shows gives way to a confirmation too.
  await page.locator('#sessions button[data-session="3"]').focus();
  await page.keyboard.press("Delete");
  await expect(box(page)).toBeHidden();
  expect(await answers(page, "toast_blocked")).toEqual([1, 1]);
  // Withdrawn meanwhile, it is asked for again once there is room.
  await tell(page, [NONE]);
  const before = (await asked(page, "report")).length;
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await asked(page, "report")).length).toBeGreaterThan(before);
  await expect(box(page)).toBeHidden();
});

test("WTOAST-02: a toast never comes under a pressed pointer, and takes no drag that began beside it @all", async ({ page, web, clocks }) => {
  await stands(page, web);
  await tell(page, [toast(1)]);
  const usual = await place(page);
  await tell(page, [NONE]);
  const at = { x: usual.x + usual.width / 2, y: usual.y + usual.height / 2 };
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await tell(page, [toast(2)]);
  const now = await place(page);
  const under = at.x >= now.x && at.x <= now.x + now.width && at.y >= now.y && at.y <= now.y + now.height;
  expect(under).toBe(false);
  // The drag goes over it to the session behind, and its end is no tap on it.
  const over = { x: now.x + 30, y: now.y + now.height / 2 };
  await page.mouse.move(over.x, over.y);
  const hit = await page.evaluate(({ x, y }) => document.elementFromPoint(x, y)?.closest("#toast, #terminal")?.id, over);
  expect(hit).toBe("terminal");
  await page.mouse.up();
  expect(await answers(page, "toast_dismissed")).toEqual([]);
  // Then it goes to its usual place.
  await clocks.advance(20);
  expect(await place(page)).toEqual(usual);
});

test("WTOAST-01: a toast about no session is only dismissed, one about a session that is gone opens the sessions list, and none interrupts a pairing @all", async ({ page, web }) => {
  await stands(page, web);
  await tell(page, [toast(1, { kind: "overflow", session: null, text: OVERFLOW })]);
  await page.locator("#toast-go").click();
  await expect(box(page)).toBeHidden();
  await tell(page, [toast(2)]);
  await page.locator("#toast-dismiss").click();
  await expect(box(page)).toBeHidden();
  expect(await asked(page, "session_select")).toEqual([]);

  await tell(page, [toast(3, { session: "gone", text: "gone one" })]);
  await page.locator("#toast-go").click();
  await expect(page.locator("#list")).toBeVisible();
  expect(await asked(page, "session_select")).toEqual([]);
  await page.keyboard.press("Escape");

  await tell(page, [{ type: "pairing", pairing: { state: "code", address: "http://localhost:7280", code: "7KQ2MZ4T", expires_ms: 120_000 } }]);
  await expect(page.locator("#pair-panel")).toBeVisible();
  await tell(page, [toast(4)]);
  await place(page);
  expect(await covers(page)).toEqual([]);
  await page.locator("#toast-go").click();
  await expect(page.locator("#pair-panel")).toBeVisible();
  expect(await asked(page, "pairing_cancel")).toEqual([]);
  expect(await asked(page, "session_select")).toHaveLength(1);
  expect(await answers(page, "toast_dismissed")).toEqual([1, 2, 3, 4]);
});

for (const { name, ...size } of LAYOUTS) {
  test(`WTOAST-02: once the connection is lost the toast is clear of the bar, does nothing and goes by the page's clock, and no other shows: ${name} @all`, async ({ page, web }) => {
    await stands(page, web, size);
    await tell(page, [toast(1)]);
    await place(page);
    await page.clock.runFor(1000);
    await page.evaluate(() => ends(4002));
    await expect(page.locator("#lost")).toBeVisible();
    await place(page);
    expect(await covers(page)).toEqual([]);
    await expect(box(page)).toHaveCSS("filter", "grayscale(1)");
    await page.locator("#toast-go").click();
    await expect(page.locator("#lost")).toHaveClass("flash");
    await tell(page, [toast(2, { text: "later" })]);
    await expect(words(page)).toHaveText("api • cargo build");
    await page.clock.runFor(SHOWN - 1001);
    await expect(box(page)).toBeVisible();
    await page.clock.runFor(1);
    await expect(box(page)).toBeHidden();
    expect(await answers(page, "toast_dismissed")).toEqual([]);
    expect(await asked(page, "session_select")).toEqual([]);
  });
}

test("WTOAST-02: a toast follows the page into another layout, and is said once @all", async ({ page, web, clocks }) => {
  await stands(page, web);
  await tell(page, [toast(1)]);
  await place(page);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const { x, y, width } = await drawing(clocks, "the toast at the top of the phone", async () => {
    const at = await place(page);
    return at.y === 8 ? at : undefined;
  });
  expect([x, y, width]).toEqual([8, 8, PHONE.width - 16]);
  expect(await answers(page, "toast_shown")).toEqual([1]);
});
