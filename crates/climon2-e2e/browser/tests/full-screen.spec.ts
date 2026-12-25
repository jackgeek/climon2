// The button that shows the web view in full screen and leaves it again
// (#1934). The expectations are written from that ticket.
import type { Page } from "@playwright/test";
import { shows } from "../drawn";
import { PREFERENCES, tell } from "../fed";
import { Frames } from "../frames";
import { browserLeaves, enters, full, leaves } from "../full-screen";
import { given, input } from "../given";
import { expect, test } from "../harness";
import { Touch, device, inRow } from "../phone";
import { long, resizesOnce } from "../resizing";
import { resizeWindow } from "../room";
import { shown } from "../shown";

const WIDE = { width: 1280, height: 720 };
const PHONE = { width: 390, height: 844 };

const button = (page: Page, row = "#toolbar") =>
  page.locator(row).getByRole("button", { name: "Full screen", exact: true });

/** The button says that the page is in full screen or not, and shows the other as what it does. */
async function says(page: Page, pressed: boolean, row = "#toolbar"): Promise<void> {
  await expect(button(page, row)).toHaveAttribute("aria-pressed", `${pressed}`);
  await expect(button(page, row).locator("svg").first()).toBeVisible({ visible: !pressed });
  await expect(button(page, row).locator("svg").last()).toBeVisible({ visible: pressed });
}

/** What of `ids` can really be seen now, and not only is laid out. */
function inSight(page: Page, ids: string[]): Promise<string[]> {
  return page.evaluate(
    (ids) =>
      ids.filter((id) => {
        const part = document.getElementById(id) as HTMLElement;
        const { x, y, width, height } = part.getBoundingClientRect();
        // What takes no click is not found by its place.
        const events = part.style.pointerEvents;
        part.style.pointerEvents = "auto";
        const at = document.elementFromPoint(x + width / 2, y + height / 2);
        part.style.pointerEvents = events;
        return width > 0 && part.contains(at);
      }),
    ids,
  );
}

test("#1934: the button fills the screen and leaves it, by mouse, by keyboard and by the browser's own way, and the session is resized once for each @all", async ({ page, web, clocks, used }) => {
  await page.setViewportSize(WIDE);
  const frames = new Frames(page);
  const program = await shown(page, web, clocks, used);
  await long(page, clocks);
  // Nothing but the user's press enters it.
  expect(await full(page)).toBe(false);
  await says(page, false);
  const once = (act: () => Promise<void>) => resizesOnce(page, clocks, frames, act);

  await once(() => enters(page, () => button(page).click()));
  await says(page, true);
  // The keyboard stayed in the session.
  await page.keyboard.type("a");
  await program.gets("a");
  await once(() => leaves(page, () => button(page).click(), WIDE));
  await says(page, false);

  await button(page).focus();
  await once(() => enters(page, () => page.keyboard.press("Enter")));
  await says(page, true);
  await expect(button(page)).toBeFocused();
  await once(() => leaves(page, () => page.keyboard.press("Space"), WIDE));
  await says(page, false);

  await once(() => enters(page, () => button(page).click()));
  await page.locator("#terminal").click();
  await once(() => leaves(page, () => browserLeaves(page), WIDE));
  await says(page, false);
  // The browser used the key up: the session got none of it.
  await page.keyboard.type("b");
  await program.gets("ab");
});

test("#1934: a panel, the bar for a lost connection and what the page says are seen in full screen @all", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await given(page, web, "text");
  await enters(page, () => button(page).click());
  await tell(page, [{ type: "input_discarded" }]);
  await expect(page.locator("#said")).toHaveText(/^Some input was not sent/);
  expect(await inSight(page, ["said", "header", "sidebar", "terminal"])).toEqual(["said", "header", "sidebar", "terminal"]);
  await page.locator("#settings").click();
  await expect(page.locator("#settings-panel")).toBeVisible();
  expect(await inSight(page, ["settings-panel"])).toEqual(["settings-panel"]);
  await page.evaluate(() => ends());
  await expect(page.locator("#lost")).toBeVisible();
  expect(await inSight(page, ["lost", "settings-panel"])).toEqual(["lost", "settings-panel"]);
  await page.locator("#close-settings").click();
  // It asks the web monitor for nothing, so it works while the connection is lost.
  await leaves(page, () => button(page).click(), WIDE);
  await says(page, false);
});

test("#1934: on a phone the key row has the button, for a finger", async ({ page, web, clocks, used }) => {
  const frames = new Frames(page);
  await shown(page, web, clocks, used);
  await resizeWindow(page, PHONE.width, PHONE.height);
  const touch = await Touch.on(page);
  await touch.primary(true);
  await long(page, clocks);
  // As large as every other button of the row, and wholly on the page once the row has gone there.
  await inRow(page.locator("#key-settings"));
  expect(await button(page, "#key-row").boundingBox()).toMatchObject({ width: 44, height: 40 });
  await expect(button(page, "#key-row")).toBeInViewport({ ratio: 1 });
  const taps = async () => touch.taps(await inRow(page.locator("#key-full-screen")));
  await taps();
  await expect.poll(() => full(page)).toBe(true);
  await says(page, true, "#key-row");
  // Such a device may have no Escape.
  await expect(page.locator("#said")).toHaveText(AGAIN);
  await taps();
  await expect.poll(() => full(page)).toBe(false);
  await says(page, false, "#key-row");
  expect(frames.shows.length).toBeGreaterThan(0);
});

/** The preferences of a user whose key row has the button, or has it no more. */
const kept = (...names: string[]) => ({ ...PREFERENCES, key_row: ["sessions.large", ...names, "web.settings"] });

test("#1394: the key row has the button where the user put it, and only while it is in the row @all", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await device(page);
  await given(page, web, "text");
  const row = page.locator("#key-row button:visible");
  const names = () => row.evaluateAll((all) => all.map((one) => one.id));
  await tell(page, [kept("web.full_screen", "web.copy")]);
  await expect.poll(names).toEqual(["key-sessions", "key-full-screen", "key-copy", "key-settings"]);
  await tell(page, [kept("web.copy")]);
  await expect.poll(names).toEqual(["key-sessions", "key-copy", "key-settings"]);
  // The toolbar's own button is there all the same, and does not bring this one back.
  await enters(page, () => button(page).click());
  await says(page, true);
  expect(await names()).toEqual(["key-sessions", "key-copy", "key-settings"]);
  await leaves(page, () => button(page).click(), WIDE);
  await says(page, false);
  expect(await names()).toEqual(["key-sessions", "key-copy", "key-settings"]);
  await tell(page, [kept("web.full_screen")]);
  await expect.poll(names).toEqual(["key-sessions", "key-full-screen", "key-settings"]);
});

/** What the page says of the way out: where the browser has a keyboard lock, and where it has none. */
const HOLD = "Hold Escape to leave full screen";
const PRESS = "Press Escape to leave full screen";
const AGAIN = "Press the Full screen button again to leave full screen";

/** Keeps what the page asks of the browser's keyboard lock, if the browser of `page` has one. With `refuses` it gets none. */
async function watchesLock(page: Page, refuses = false): Promise<void> {
  await page.addInitScript((refuses) => {
    globalThis.keyLocks = [];
    const { keyboard } = navigator as Navigator & { keyboard?: Lock };
    if (keyboard) {
      const [lock, unlock] = [keyboard.lock, keyboard.unlock];
      keyboard.lock = async (keys) => {
        keyLocks.push(`lock ${keys}`);
        if (refuses) {
          throw new DOMException("no", "InvalidStateError");
        }
        await lock.call(keyboard, keys);
      };
      keyboard.unlock = () => {
        keyLocks.push("unlock");
        unlock.call(keyboard);
      };
    }
  }, refuses);
}

test("#2211: where the browser has a keyboard lock Escape is the session's in full screen, and elsewhere it leaves, and the page says which @all", async ({ page, web, clocks, browserName }) => {
  await page.setViewportSize(WIDE);
  await watchesLock(page);
  await given(page, web, "text");
  // The session takes keys once it is drawn.
  await shows(page, clocks, "text");
  const locks = () => page.evaluate(() => globalThis.keyLocks);
  const said = page.locator("#said");
  expect(await locks()).toEqual([]);
  await enters(page, () => button(page).click());
  await page.locator("#terminal .xterm-screen").click();
  if (browserName === "chromium") {
    await expect(said).toHaveText(HOLD);
    expect(await locks()).toEqual(["lock Escape"]);
    await page.keyboard.press("Escape");
    await expect.poll(() => input(page)).toEqual(["input \x1b"]);
    // An open panel gets it too, as with no full screen.
    await page.locator("#settings").click();
    await page.keyboard.press("Escape");
    await expect(page.locator("#settings-panel")).toBeHidden();
    expect(await full(page)).toBe(true);
    // The browser's way out, which holding the key is, ends the lock too.
    await leaves(page, () => browserLeaves(page), WIDE);
    expect(await locks()).toEqual(["lock Escape", "unlock"]);
  } else {
    // Neither browser has the lock.
    expect(await page.evaluate(() => "keyboard" in navigator)).toBe(false);
    await expect(said).toHaveText(PRESS);
    await leaves(page, () => page.keyboard.press("Escape"), WIDE);
    expect(await input(page)).toEqual([]);
  }
  await expect(said).toBeEmpty();
  // It is the session's again, as before.
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await input(page)).at(-1)).toBe("input \x1b");
});

test("#2211: a browser that refuses the keyboard lock leaves full screen by Escape, and the page says so", async ({ page, web }) => {
  await page.setViewportSize(WIDE);
  await watchesLock(page, true);
  await given(page, web, "text");
  await enters(page, () => button(page).click());
  await expect(page.locator("#said")).toHaveText(PRESS);
  expect(await page.evaluate(() => globalThis.keyLocks)).toEqual(["lock Escape"]);
});

for (const enabled of [false, undefined]) {
  test(`#1934: a browser whose full screen is ${enabled} for a page, as on an iPhone, has no button @all`, async ({ page, web }) => {
    await page.addInitScript((enabled) => {
      Object.defineProperty(document, "fullscreenEnabled", { value: enabled });
      Object.defineProperty(document, "fullscreenElement", { value: undefined });
      Object.defineProperty(Element.prototype, "requestFullscreen", { value: undefined });
    }, enabled);
    await device(page);
    await given(page, web, "text");
    await tell(page, [kept("web.copy", "web.full_screen")]);
    await expect(page.locator("#key-copy")).toBeVisible();
    await expect(page.locator("#larger-font")).toBeVisible();
    await expect(page.locator("#full-screen")).toBeHidden();
    await expect(page.locator("#key-full-screen")).toBeHidden();
  });
}

test("#1934: a browser that refuses full screen changes nothing, and nothing is said @all", async ({ page, web }) => {
  const errors: Error[] = [];
  page.on("pageerror", (error) => errors.push(error));
  await page.addInitScript(() => {
    Element.prototype.requestFullscreen = async () => {
      globalThis.refused = true;
      throw new TypeError("Permissions check failed");
    };
  });
  await given(page, web, "text");
  await button(page).click();
  expect(await page.evaluate(() => refused)).toBe(true);
  await says(page, false);
  await expect(page.locator("#said")).toBeEmpty();
  await expect(page.getByRole("alert").filter({ hasText: /\S/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

declare global {
  /** Whether the stand-in was asked for full screen, which it refused. */
  var refused: boolean | undefined;
  /** What the page asked of the browser's keyboard lock, in order. */
  var keyLocks: string[];
}

/** The browser's keyboard lock, which TypeScript's own types do not have. */
type Lock = { lock(keys: string[]): Promise<void>; unlock(): void };
