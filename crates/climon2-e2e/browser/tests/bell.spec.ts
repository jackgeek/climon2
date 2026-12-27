// WTOAST-04 at the Page layer (#1401), and what WTERM-10 and TST-07 say of
// the bell in Snapshot mode. Every expectation is written from those rows,
// from resolution #1137 and from the web view protocol's `bell`.
//
// The page is fed what a web monitor would tell it. In which web views the
// web monitor has a bell ring, and that it does so once, is held at the Web
// layer (`tests/web_toasts.rs`).
//
// The computer of a test may have nothing to be heard with, and what a
// browser refuses depends on its settings. So the page has a stand-in for
// the browser's sound (`listens`). It takes each tone into the browser's own
// Web Audio, which draws it into memory and not to a speaker, and it lets a
// page be heard once its user has acted in it, as browsers do. That a person
// hears it on a device is not shown here.
import type { Page } from "@playwright/test";
import { keepsWrites } from "../clipboard";
import { shows } from "../drawn";
import { PREFERENCES, asked, fed, row, sessions, tell } from "../fed";
import { given } from "../given";
import { expect, test } from "../harness";
import { TOGGLE, freezes, picture } from "../snapshot-mode";
import type { WebMonitor } from "../web-monitor";

declare global {
  /** What the page asked of the browser's sound, in order. */
  var tones: string[];
  /** Draws every tone so far: how loud it is at most, and the second in which it ends. */
  var drawn: () => Promise<{ peak: number; ends: number }>;
}

const REFUSED = "The browser blocked the bell. Click, tap or press a key here, and the next one sounds.";
const ON = { ...PREFERENCES, bell: true };
const LIVE = { type: "selection", session: "1", view: "live", control: "controlling", message: null, older_omitted: false };
const ROWS = [row("1", { title: "Fixture" }), row("2", { title: "Other one" })];
const said = (page: Page) => page.locator("#said");
const field = (page: Page) => page.getByRole("combobox", { name: "Type a command" });

const toast = (id: number, kind = "attention") => ({
  type: "toast",
  toast: { id, kind, state: null, session: "2", machine: null, text: `toast ${id}`, detail: null, remaining_ms: 3000 },
});
const NONE = { type: "toast", toast: null };
const bell = (toast: number | null) => ({ type: "bell", toast });

/** Puts the stand-in for the browser's sound into `page`, from its next load on. */
async function listens(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const RATE = 8000;
    let acted = false;
    for (const way of ["mousedown", "keydown"]) {
      addEventListener(way, ({ isTrusted }) => (acted ||= isTrusted), { capture: true });
    }
    globalThis.tones = [];
    let last: OfflineAudioContext | undefined;
    class Sound extends OfflineAudioContext {
      private now: AudioContextState = "suspended";
      constructor() {
        super(1, RATE, RATE);
        last = this;
        tones.push("made");
      }
      override get state() {
        return this.now;
      }
      override resume() {
        this.now = acted ? "running" : this.now;
        return acted ? Promise.resolve() : new Promise<void>(() => {});
      }
      close() {
        this.now = "closed";
        tones.push("closed");
        return Promise.resolve();
      }
      override createOscillator() {
        tones.push("sound");
        return super.createOscillator();
      }
    }
    Object.defineProperty(globalThis, "AudioContext", { value: Sound, configurable: true });
    globalThis.drawn = async () => {
      const samples = (await (last as OfflineAudioContext).startRendering()).getChannelData(0);
      const loud = Array.from(samples, Math.abs);
      return { peak: Math.max(...loud), ends: loud.findLastIndex((one) => one > 0) / RATE };
    };
  });
}

/** Has `page` show the session 1 with `preferences`, and its user click in it if they `act`. */
async function stands(page: Page, web: WebMonitor, preferences: object, act = true): Promise<void> {
  await page.setViewportSize({ width: 1280, height: 800 });
  await listens(page);
  await fed(page, web, [preferences, sessions(ROWS), LIVE]);
  await expect(page.locator("#load-screen")).toBeHidden();
  if (act) {
    await page.locator("#header").click();
  }
}

/** How many bells were heard so far. */
const sounds = (page: Page) => page.evaluate(() => tones.filter((one) => one === "sound").length);

/** Shows the toast `id` of `kind` with its bell, if it has one, and takes it away. */
async function raises(page: Page, id: number, kind: string, rings = true): Promise<void> {
  await tell(page, [toast(id, kind), ...(rings ? [bell(id)] : []), NONE]);
}

/** Has the browser say that the page has the focus and can be seen, or not. */
async function is(page: Page, focused: boolean, visible: boolean): Promise<void> {
  await page.evaluate(
    ([focused, visible]) => {
      Object.defineProperty(document, "hasFocus", { value: () => focused, configurable: true });
      Object.defineProperty(document, "visibilityState", { value: visible ? "visible" : "hidden", configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    },
    [focused, visible] as const,
  );
}

test("WTOAST-04: attention and an outcome each make one short sound in the focused web view, and a notice makes none @all", async ({ page, web }) => {
  await stands(page, web, ON);
  await raises(page, 1, "attention");
  expect(await sounds(page)).toBe(1);
  await raises(page, 2, "failed");
  await raises(page, 3, "succeeded");
  expect(await sounds(page)).toBe(3);
  await raises(page, 4, "notice", false);
  expect(await sounds(page)).toBe(3);
  // It can be heard, and is over in less than half a second.
  const { peak, ends } = await page.evaluate(() => drawn());
  expect(peak).toBeGreaterThan(0.05);
  expect(peak).toBeLessThanOrEqual(1);
  expect(ends).toBeGreaterThan(0.05);
  expect(ends).toBeLessThan(0.5);
  await expect(said(page)).toBeEmpty();
});

test("WTOAST-04: an unfocused and a hidden web view make no sound, and none is made up when the user is back @all", async ({ page, web }) => {
  await stands(page, web, ON);
  for (const [at, [focused, visible]] of [[false, true] as const, [false, false] as const, [true, false] as const].entries()) {
    await is(page, focused, visible);
    await tell(page, [toast(at + 1), bell(at + 1)]);
    await is(page, true, true);
    await page.locator("#header").click();
    await tell(page, [NONE]);
    expect(await sounds(page)).toBe(0);
  }
  await expect(said(page)).toBeEmpty();
  await raises(page, 9, "attention");
  expect(await sounds(page)).toBe(1);
});

test("WTOAST-04: the browser's refusal is explained, and the refused bell is not made up once the user has acted @all", async ({ page, web }) => {
  await stands(page, web, ON, false);
  await tell(page, [toast(1), bell(1)]);
  await expect(said(page)).toHaveText(REFUSED);
  await expect(page.locator("#toast-line")).toHaveText("toast 1");
  await page.locator("#header").click();
  expect(await sounds(page)).toBe(0);
  await tell(page, [NONE, toast(2), bell(2)]);
  expect(await sounds(page)).toBe(1);
});

test("WTOAST-04: a browser that has no Web Audio says so, and shows its toasts as ever", async ({ page, web }) => {
  await page.addInitScript(() => Object.defineProperty(globalThis, "AudioContext", { value: undefined }));
  await fed(page, web, [ON, sessions(ROWS), LIVE]);
  await tell(page, [toast(1), bell(1)]);
  await expect(said(page)).toHaveText("This browser cannot sound the bell");
  await expect(page.locator("#toast-line")).toHaveText("toast 1");
});

test("WTOAST-04, TST-07: Toggle bell turns it on and off, the palette says which, and off there is no sound and nothing else differs @all", async ({ page, web }) => {
  await stands(page, web, PREFERENCES);
  const kept: unknown[] = [];
  /** What the page tells the web monitor of a toast that rings. */
  const answers = async (id: number) => {
    const before = await page.evaluate(() => sent.length);
    await raises(page, id, "attention");
    const after = await page.evaluate((before) => sent.slice(before).map((one) => JSON.parse(one)), before);
    kept.push(after.map((message) => ({ ...message, toast: "it" })));
  };
  await raises(page, 1, "attention");
  expect(await page.evaluate(() => tones)).toEqual([]);

  const toggles = async (state: string, on: boolean) => {
    await page.keyboard.press("Control+p");
    await field(page).fill("Toggle bell");
    await expect(page.locator('#palette-rows [aria-selected="true"] .name')).toHaveText(`Toggle bell (${state})`);
    await page.keyboard.press("Enter");
    await expect(said(page)).toHaveText(on ? "Bell on" : "Bell off");
    expect((await asked(page, "preference_set")).at(-1)).toMatchObject({ name: "bell", value: on });
    await tell(page, [{ ...PREFERENCES, bell: on }]);
  };
  await toggles("off", true);
  await answers(2);
  expect(await sounds(page)).toBe(1);
  await toggles("on", false);
  await answers(3);
  expect(await page.evaluate(() => tones)).toEqual(["made", "sound", "closed"]);
  // Both came right after the palette closed: the bell alone differs.
  const [on, off] = kept;
  expect(on).toContainEqual({ type: "toast_shown", toast: "it" });
  expect(on).toEqual(off);
});

test("WTERM-10, TST-07: in Snapshot mode the bell rings while its toast waits, and not again when it shows @all", async ({ page, web, clocks }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await keepsWrites(page);
  await listens(page);
  await given(page, web, "ready");
  await tell(page, [ON, sessions(ROWS), LIVE]);
  await shows(page, clocks, "ready");
  await page.getByRole("textbox", { name: "Terminal input" }).focus();
  await freezes(page);
  await tell(page, [toast(1)]);
  const last = () => page.evaluate(() => sent.filter((one) => one.startsWith('{"type":"toast_')).map((one) => JSON.parse(one)).at(-1));
  expect(await last()).toEqual({ type: "toast_blocked", toast: 1, held: true });
  await tell(page, [bell(1)]);
  await expect(page.locator("#toast")).toBeHidden();
  expect(await sounds(page)).toBe(1);
  // The web monitor took the toast back, and another waits behind it.
  await tell(page, [NONE, bell(null)]);
  expect(await sounds(page)).toBe(2);
  await expect(picture(page)).toBeVisible();
  await page.keyboard.press(TOGGLE);
  await expect(picture(page)).toBeHidden();
  await tell(page, [toast(2)]);
  await expect(page.locator("#toast")).toBeVisible();
  expect(await last()).toEqual({ type: "toast_shown", toast: 2 });
  expect(await sounds(page)).toBe(2);
});
