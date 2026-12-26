// The time of a toast, for a test with a real web monitor. A toast's three
// seconds begin once the web monitor has heard that a web view shows it (web
// view protocol, `toast_shown`). The test sees the toast on the page a moment
// earlier. A clock that it moved in that moment would run ahead of the
// message, and the three seconds would begin where the clock is by then.
import { type Page, expect } from "@playwright/test";
import type { Clocks } from "./harness";

/** How long a toast shows, in ms. */
export const SHOWN = 3000;

/** The clock's time for a web monitor that took the page's word a moment after its answer, in ms. */
const LATE = 500;

/** What went over the connection of a page about its toasts. */
class Told {
  /** The toast that the page was told of last, by its number, or null for none. */
  private toast: number | null = null;
  /** The toast that it said last what it did with. */
  private answered: number | null = null;
  private pongs = 0;

  constructor(page: Page) {
    page.on("websocket", (socket) => {
      // Another connection knows nothing of the toasts of the one before.
      this.toast = null;
      socket.on("framereceived", ({ payload }) => {
        const message = typeof payload === "string" ? JSON.parse(payload) : {};
        if (message.type === "toast") {
          this.toast = message.toast?.id ?? null;
        }
        this.pongs += Number(message.type === "pong");
      });
      socket.on("framesent", ({ payload }) => {
        const message = typeof payload === "string" ? JSON.parse(payload) : {};
        if (/^toast_/.test(message.type)) {
          this.answered = message.toast;
        }
      });
    });
  }

  /** Waits until the web monitor of `page` has read what the page says of the toast that it shows. */
  async heard(page: Page): Promise<void> {
    await expect.poll(() => this.toast === null || this.answered === this.toast).toBe(true);
    // The page asks for a `pong` as its tab is looked at, and what it said before is read before that.
    const { pongs } = this;
    await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
    await expect.poll(() => this.pongs).toBeGreaterThan(pongs);
  }
}

/** What each page was told, from before it connected. */
const pages = new WeakMap<Page, Told>();

/** Listens to `page`, which has not connected yet. */
export function listens(page: Page): void {
  pages.set(page, new Told(page));
}

/** Waits until the web monitor has heard that each of `views` shows its toast: its time counts from before any move of a clock after this. */
export async function toastHeard(...views: Page[]): Promise<void> {
  const hears = (view: Page) => {
    const told = pages.get(view);
    if (!told) {
      throw new Error("call `listens` with the page before it connects");
    }
    return told.heard(view);
  };
  await Promise.all(views.map(hears));
}

/**
 * The toast that `views` show goes from each of them once `left` ms have
 * passed on `clocks`, which is what is left of its three seconds. The thread
 * that times it takes the page's word a moment after the web monitor read
 * it, which a test cannot see. A clock that was moved in between adds at
 * most `LATE`, so a toast that stays any longer fails the test. That it is
 * three seconds to the millisecond is held in `tests/web_toasts.rs`.
 */
export async function toastGoes(clocks: Clocks, views: Page[], left = SHOWN): Promise<void> {
  await toastHeard(...views);
  const shown = async () => (await Promise.all(views.map((view) => view.locator("#toast").isVisible()))).some(Boolean);
  await clocks.advance(1);
  await clocks.advance(left - 1);
  for (let late = 0; late < LATE && (await shown()); late += 100) {
    await clocks.advance(100);
  }
  for (const view of views) {
    await expect(view.locator("#toast")).toBeHidden();
  }
}
