// WPREF-04 at the Page layer (#1402): the first-run hint. Every expectation
// is written from that row and from resolutions #1137, #1141 (item 13) and
// #1142 (item 30).
//
// In the first test the web monitor, its home and both browsers are real. The
// others feed a page what a web monitor would tell it. The simulated finger
// is Chromium's alone: no real phone has a part in it.
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { BINDINGS, PREFERENCES, SETUP, asked, fed, row, sessions, tell } from "../fed";
import { expect, test } from "../harness";
import { another, pair, signedIn } from "../pairing";
import { PHONE, Touch } from "../phone";
import { resizeWindow } from "../room";
import { type WebMonitor, contents } from "../web-monitor";

/** When the load screen has gone, in ms from when the page was opened. */
const LOADED = 1600;
/** How long the hint shows, in ms. */
const SHOWN = 8000;
const WIDE = { width: 1280, height: 720 };

const KEYS = "Press Ctrl+P for commands, and Ctrl+5 then Tab to leave the session";
const hint = (page: Page) => page.locator('#toast[data-kind="hint"]');
const words = (page: Page) => page.locator("#toast-line");

const FRESH = { ...PREFERENCES, first_run_hint_shown: false };
const LIVE = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
const ROWS = sessions([row("1", { title: "vim" }), row("2", { title: "make" })]);
/** What a page asked its web monitor to save. */
const saved = async (page: Page) => (await asked(page, "preference_set")).map(({ name, value }) => [name, value]);
const SAVED = [["first_run_hint_shown", true]];

/** Has `page` show a session of a home that has not shown the hint, on a socket of the test's, told `before` first. */
async function begins(page: Page, web: WebMonitor, before: object[] = []): Promise<void> {
  await fed(page, web, [...before, FRESH, ROWS, LIVE]);
  await expect(page.locator("#load-screen")).toBeHidden();
}

test.describe("in a home that has not shown it", () => {
  test.use({ introduces: true });

  test("WPREF-04: the first browser that draws it shows it once, and no browser shows it again @all", async ({ page, browser, web, clocks, used }) => {
    const file = async () => (await contents(join(web.home, "web-preferences.toml"))) ?? "";
    await pair(page, web, clocks, used);
    // The pairing may have taken longer than the load screen lasts.
    await clocks.advance(LOADED);
    await expect(hint(page)).toBeVisible();
    await expect(words(page)).toHaveText(KEYS);
    await expect.poll(file).toContain("first_run_hint_shown = true");
    await clocks.advance(SHOWN);
    await expect(page.locator("#toast")).toBeHidden();

    await page.reload();
    await signedIn(page);
    const other = await another(browser, clocks);
    await pair(other, web, clocks, used);
    await expect(page.locator('#toast[data-kind="announcement"]')).toBeVisible();
    for (let passed = 0; passed < SHOWN; passed += LOADED) {
      await clocks.advance(LOADED);
      await expect(hint(page)).toBeHidden();
      await expect(hint(other)).toBeHidden();
    }
    await expect(page.locator("#toast")).toBeHidden();
    await other.context().close();
  });
});

for (const [layout, size] of Object.entries({ wide: WIDE, phone: PHONE })) {
  test(`WPREF-04: with a keyboard it names the keys as they are bound, whole and clear of every control: ${layout} @all`, async ({ page, web, clocks }, info) => {
    await resizeWindow(page, size.width, size.height);
    const palette = BINDINGS.commands.map((command) =>
      command.id === "palette" ? { ...command, keys: [{ key: "Ctrl+K", source: "saved", warnings: [] }] } : command,
    );
    await begins(page, web);
    await expect(page.locator("#toast")).toBeHidden();
    // Another key and mode before it is drawn.
    await tell(page, [{ ...BINDINGS, prefix: "Ctrl+6", commands: palette }, { ...FRESH, key_mode: "prefixed" }]);
    expect(await saved(page)).toEqual([]);
    await clocks.advance(LOADED);
    await expect(hint(page)).toBeVisible();
    await expect(words(page)).toHaveText("Press Ctrl+6 then Ctrl+K for commands, and Ctrl+6 then Tab to leave the session");
    await expect(page.locator("#toast-status")).toHaveText("Press Ctrl+6 then Ctrl+K for commands, and Ctrl+6 then Tab to leave the session");
    await whole(page);
    await page.screenshot({ path: info.outputPath("hint.png") });
    expect(await saved(page)).toEqual(SAVED);
    // The web monitor numbered no such toast, and is told nothing of one.
    expect(await asked(page, "toast_shown")).toEqual([]);
    // The keys do what it says.
    await page.locator("#terminal textarea").focus();
    await page.keyboard.press("Control+6");
    await page.keyboard.press("Control+k");
    await expect(page.locator("#palette-search")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.locator("#terminal textarea")).toBeFocused();
    await page.keyboard.press("Control+6");
    await page.keyboard.press("Tab");
    await expect(page.locator("#terminal textarea")).not.toBeFocused();
    // Dismissed, it does not come back.
    await page.locator("#toast-dismiss").click();
    await expect(page.locator("#toast")).toBeHidden();
    await clocks.advance(SHOWN);
    await expect(page.locator("#toast")).toBeHidden();
    expect(await saved(page)).toEqual(SAVED);
    expect(await asked(page, "toast_dismissed")).toEqual([]);
  });

  test(`WPREF-04: with a finger it says what to tap, and names no key: ${layout}`, async ({ page, web, clocks }, info) => {
    await begins(page, web);
    const touch = await Touch.on(page);
    await touch.primary(true);
    await resizeWindow(page, size.width, size.height);
    await clocks.advance(LOADED);
    await expect(hint(page)).toBeVisible();
    await expect(words(page)).toHaveText(
      layout === "wide"
        ? "Tap Commands, the first button of the toolbar, or ☰ (Sessions and commands) to leave the session"
        : "Tap ☰ (Sessions and commands) for commands and to leave the session",
    );
    await whole(page);
    await page.screenshot({ path: info.outputPath("hint.png") });
    // Both are where it says, under those names.
    await expect(page.locator("#key-row").getByRole("button", { name: "Sessions and commands" })).toBeInViewport();
    if (layout === "wide") {
      await expect(page.locator("#toolbar").getByRole("button").first()).toHaveAccessibleName("Commands");
    }
    expect(await saved(page)).toEqual(SAVED);
  });
}

/** Checks that all of the toast's words are on the page and that it lies over no control. */
async function whole(page: Page): Promise<void> {
  const found = await page.evaluate(() => {
    const [toast, rest] = ["toast", "toast-rest"].map((id) => document.getElementById(id) as HTMLElement);
    const { left, top, right, bottom } = toast.getBoundingClientRect();
    const under = [...document.querySelectorAll("#view button, #view input")].filter((one) => {
      const at = one.getBoundingClientRect();
      return !toast.contains(one) && at.width > 0 && at.left < right && at.right > left && at.top < bottom && at.bottom > top;
    });
    return {
      cut: rest.scrollWidth > rest.clientWidth || rest.scrollHeight > rest.clientHeight,
      inside: left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight,
      under: under.map(({ id }) => id),
    };
  });
  expect(found).toEqual({ cut: false, inside: true, under: [] });
}

test("WPREF-04: with key hints off there is none, and with one shown elsewhere it goes unshown @all", async ({ page, web, clocks }) => {
  await begins(page, web, [{ ...SETUP, show_key_hints: false }]);
  await clocks.advance(LOADED + SHOWN);
  await expect(page.locator("#toast")).toBeHidden();
  expect(await saved(page)).toEqual([]);

  // Another browser drew it while the load screen lay over this one.
  await begins(page, web);
  await tell(page, [PREFERENCES]);
  await clocks.advance(LOADED + SHOWN);
  await expect(page.locator("#toast")).toBeHidden();
  expect(await saved(page)).toEqual([]);
});

test("WPREF-04: with no clear spot it waits and does not count, and a toast of the web monitor's goes first @all", async ({ page, web, clocks }) => {
  await resizeWindow(page, 720, 260);
  await begins(page, web);
  await page.locator('#sessions button[data-session="2"]').focus();
  await page.keyboard.press("Delete");
  await expect(page.locator("#delete-panel")).toBeVisible();
  // It is higher than what the confirmation leaves.
  await page.locator("#delete-panel").evaluate((panel) => {
    panel.style.height = "240px";
  });
  await clocks.advance(LOADED + SHOWN);
  await expect(page.locator("#toast")).toBeHidden();
  expect(await saved(page)).toEqual([]);

  const about = { state: null, session: "2", machine: null, text: "make", detail: null, remaining_ms: 3000 };
  await tell(page, [{ type: "toast", toast: { id: 7, kind: "attention", ...about } }]);
  await page.keyboard.press("Escape");
  await expect(words(page)).toHaveText("make");
  expect(await saved(page)).toEqual([]);
  await tell(page, [{ type: "toast", toast: null }]);
  await expect(hint(page)).toBeVisible();
  expect(await saved(page)).toEqual(SAVED);

  // One that comes while it shows takes its place, and it has its whole time after that.
  await clocks.advance(SHOWN - 1000);
  await tell(page, [{ type: "toast", toast: { id: 8, kind: "attention", ...about } }]);
  await expect(words(page)).toHaveText("make");
  await clocks.advance(3000);
  await tell(page, [{ type: "toast", toast: null }]);
  await expect(hint(page)).toBeVisible();
  await clocks.advance(SHOWN - 1);
  await expect(hint(page)).toBeVisible();
  await clocks.advance(1);
  await expect(page.locator("#toast")).toBeHidden();
  expect(await saved(page)).toEqual(SAVED);
});
