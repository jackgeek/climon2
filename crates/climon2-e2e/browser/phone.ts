// A phone, as far as Chromium can be one with no screen to touch: a narrow
// window, a finger that the DevTools protocol puts in where a screen's would
// come in, a device whose first pointer is a finger, and the room that an
// on-screen keyboard leaves. No real phone and no real keyboard has a part
// in it: a test with it holds what the page makes of what a browser says of
// them.
import { type CDPSession, type Locator, type Page, expect } from "@playwright/test";
import { noticed } from "./room";

/** The window of a phone, in CSS pixels. */
export const PHONE = { width: 390, height: 760 };
/** What an on-screen keyboard takes of it. */
export const KEYBOARD = 300;

/** What the page asks of a browser to know a touch device by. */
const TOUCH = "(pointer: coarse) and (hover: none)";

/** Where a finger is, in CSS pixels. */
export type Point = { x: number; y: number };

/** The middle of what `selector` names. */
export async function middle(page: Page, selector: string): Promise<Point> {
  const box = await page.locator(selector).boundingBox();
  if (!box) {
    throw new Error(`${selector} is not to be seen`);
  }
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

/** The middle of `button` of the key row, which goes sideways until all of it is in sight. */
export async function inRow(button: Locator): Promise<Point> {
  await button.evaluate((one) => one.scrollIntoView({ inline: "nearest" }));
  const box = (await button.boundingBox()) as { x: number; y: number; width: number; height: number };
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

/** One finger on the screen of `page`, and whether the device is a touch device at all. */
export class Touch {
  private constructor(
    private readonly page: Page,
    private readonly session: CDPSession,
  ) {}

  static async on(page: Page): Promise<Touch> {
    return new Touch(page, await page.context().newCDPSession(page));
  }

  /**
   * Has the browser say that a finger is what the device is used by first, or
   * a mouse again, and waits until the page was told. About once in ten
   * thousand times Chromium answers a question with the new device and never
   * tells the page of the change. The device is then changed back and set
   * again, of which the page hears once.
   */
  async primary(touch: boolean): Promise<void> {
    const told = await this.page.evaluateHandle((query) => {
      const device = matchMedia(query);
      const told = { touch: device.matches };
      device.addEventListener("change", ({ matches }) => {
        told.touch = matches;
      });
      return told;
    }, TOUCH);
    await this.simulates(touch);
    while ((await told.evaluate(({ touch }) => touch)) !== touch) {
      await this.simulates(!touch);
      await this.simulates(touch);
    }
  }

  /** Sets what the browser says, and waits until it answers so and has drawn a frame since. */
  private async simulates(touch: boolean): Promise<void> {
    const { width, height } = windowOf(this.page);
    const screen = { width, height, deviceScaleFactor: 1, mobile: touch };
    if (touch) {
      await this.session.send("Emulation.setDeviceMetricsOverride", screen);
    }
    await this.session.send("Emulation.setTouchEmulationEnabled", { enabled: touch });
    if (!touch) {
      await this.session.send("Emulation.setDeviceMetricsOverride", screen);
    }
    await expect.poll(() => this.page.evaluate((query) => matchMedia(query).matches, TOUCH)).toBe(touch);
    await noticed(this.page);
  }

  /** Draws a finger from `from` to `to`, a few steps on the way, and lifts it there. */
  async draws(from: Point, to: Point): Promise<void> {
    await this.down(from);
    await this.goes(from, to);
    await this.lifts();
  }

  /** Taps at `point`. */
  async taps(point: Point): Promise<void> {
    await this.down(point);
    await this.lifts();
  }

  /** Puts the finger down at `point`, where it stays. */
  async down(point: Point): Promise<void> {
    await this.at("touchStart", point);
  }

  /** Moves the finger, which is down, from `from` to `to`, a few steps on the way. */
  async goes(from: Point, to: Point): Promise<void> {
    for (let step = 1; step <= 5; step += 1) {
      const part = (one: number, other: number) => one + ((other - one) * step) / 5;
      await this.at("touchMove", { x: part(from.x, to.x), y: part(from.y, to.y) });
    }
  }

  /** Spreads two fingers from `point`, as a user does to zoom in, and lifts them. */
  async spreads({ x, y }: Point): Promise<void> {
    const two = (type: "touchStart" | "touchMove", apart: number) =>
      this.session.send("Input.dispatchTouchEvent", {
        type,
        touchPoints: [
          { x: x - apart, y, id: 1 },
          { x: x + apart, y, id: 2 },
        ],
      });
    await two("touchStart", 20);
    for (let apart = 30; apart <= 100; apart += 10) {
      await two("touchMove", apart);
    }
    await this.lifts();
    await noticed(this.page);
  }

  /** Lifts the finger. */
  async lifts(): Promise<void> {
    await this.session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  }

  private async at(type: "touchStart" | "touchMove", { x, y }: Point): Promise<void> {
    await this.session.send("Input.dispatchTouchEvent", { type, touchPoints: [{ x, y, id: 1 }] });
  }
}

function windowOf(page: Page): { width: number; height: number } {
  return page.viewportSize() as { width: number; height: number };
}

/**
 * Has the browser say that an on-screen keyboard takes `taken` pixels of the
 * page at its bottom, and that the page was moved up by `moved` of them to
 * show the field. The layout of the page is told nothing, as in a browser
 * whose keyboard lies over the page.
 */
export async function onScreenKeyboard(page: Page, taken: number, moved = 0): Promise<void> {
  await page.evaluate(
    ([taken, moved]) => {
      const seen = window.visualViewport as VisualViewport;
      const says = (name: string, value: number) =>
        Object.defineProperty(seen, name, { configurable: true, get: () => value });
      says("height", innerHeight - taken);
      says("offsetTop", moved);
      seen.dispatchEvent(new Event("resize"));
    },
    [taken, moved],
  );
  await noticed(page);
}

/**
 * Has `page`, which has loaded nothing yet, take its device for a touch
 * device, which is a Mac or not: a stand-in for the browsers that can
 * simulate none. It has a mouse.
 */
export async function device(page: Page, mac = false): Promise<void> {
  await page.addInitScript((mac) => {
    const asks = matchMedia.bind(globalThis);
    globalThis.matchMedia = (query) => asks(query === "(pointer: coarse) and (hover: none)" ? "all" : query);
    Object.defineProperty(navigator, "platform", { get: () => (mac ? "MacIntel" : "Linux x86_64") });
  }, mac);
}

/** Whether what has the keyboard focus in `page` takes text, and so brings up an on-screen keyboard. */
export function takesText(page: Page): Promise<boolean> {
  return page.evaluate(() => document.activeElement?.matches("input, textarea") === true);
}
