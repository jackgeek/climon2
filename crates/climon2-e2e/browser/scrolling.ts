// What a user does to read back in a session's history, by the browser's own
// input: the wheel, and one finger. Each returns once the page has heard it.
// And what the browser's own copy takes of a row that the user dragged over.
import { type CDPSession, type Page, expect } from "@playwright/test";
import { drawn, texts } from "./drawn";

declare global {
  /** How many wheel events the page has heard. */
  var wheels: number;
  /** How far down the page a finger last was, as the page heard it. */
  var fingerAt: number;
}

/** The middle of the terminal, in CSS pixels, and the height of a row. */
async function middle(page: Page) {
  const box = await page.locator("#terminal .xterm-rows").boundingBox();
  const row = await page.locator("#terminal .xterm-rows > div").first().boundingBox();
  if (!box || !row) {
    throw new Error("the terminal is not drawn");
  }
  return { x: Math.round(box.x + box.width / 2), y: Math.round(box.y + box.height / 2), row: row.height };
}

/** Turns the wheel by `delta` pixels over the terminal, back in its history if negative. */
export async function wheel(page: Page, delta: number): Promise<void> {
  const { x, y } = await middle(page);
  await page.mouse.move(x, y);
  await wheelHere(page, delta);
}

/** Turns the wheel by `delta` pixels where the pointer is. */
export async function wheelHere(page: Page, delta: number): Promise<void> {
  const before = await page.evaluate(() => {
    if (globalThis.wheels === undefined) {
      globalThis.wheels = 0;
      // What the page did with it is over by the end of the event.
      window.addEventListener("wheel", ({ isTrusted }) => isTrusted && queueMicrotask(() => wheels++), {
        capture: true,
      });
    }
    return wheels;
  });
  await page.mouse.wheel(0, delta);
  await expect.poll(() => page.evaluate(() => wheels), { intervals: [1, 5, 20] }).toBeGreaterThan(before);
}

/** Drags the terminal's scroll bar to the oldest row there is. */
export async function toOldest(page: Page): Promise<void> {
  // The bar comes into sight when the pointer does.
  const { x, y } = await middle(page);
  await page.mouse.move(x, y);
  const box = await page.locator("#terminal .scrollbar.vertical .slider").boundingBox();
  if (!box) {
    throw new Error("the terminal has no scroll bar");
  }
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, 0);
  await page.mouse.up();
}

/**
 * Fingers on the terminal: touches that Chromium's DevTools protocol puts in
 * where the screen's would come in, so that the browser makes its own events
 * of them. No real screen has a part in it.
 */
export class Fingers {
  private constructor(
    private readonly page: Page,
    private readonly session: CDPSession,
    private readonly x: number,
    private readonly y: number,
    private readonly row: number,
    private count = 0,
  ) {}

  static async on(page: Page): Promise<Fingers> {
    const { x, y, row } = await middle(page);
    await page.evaluate(() => {
      window.addEventListener("pointermove", ({ clientY }) => {
        globalThis.fingerAt = clientY;
      });
    });
    return new Fingers(page, await page.context().newCDPSession(page), x, y, row);
  }

  /** Puts `count` fingers on the middle of the terminal. */
  async touch(count: number): Promise<void> {
    this.count = count;
    await this.page.evaluate(() => {
      globalThis.fingerAt = Number.NaN;
    });
    await this.send("touchStart", 0);
  }

  /** Draws them from `from` rows below where they were put to `to` rows, a quarter of a row at a time. */
  async draw(from: number, to: number): Promise<void> {
    const steps = Math.abs(to - from) * 4;
    for (let step = 1; step <= steps; step += 1) {
      // A little past each place, so that no rounding leaves it short of a row.
      await this.send("touchMove", from + ((to - from) * step) / steps, Math.sign(to - from));
    }
    if (this.count === 1) {
      // The browser tells the page of a move with its next frame. Two fingers it keeps to itself.
      const end = this.y + to * this.row + Math.sign(to - from);
      const left = () => this.page.evaluate((end) => Math.abs(fingerAt - end), end);
      await expect.poll(left, { intervals: [1, 5, 20] }).toBeLessThan(1);
    }
  }

  async lift(): Promise<void> {
    this.count = 0;
    await this.send("touchEnd", 0);
  }

  private async send(type: "touchStart" | "touchMove" | "touchEnd", rows: number, past = 0): Promise<void> {
    const touchPoints = Array.from({ length: this.count }, (_, id) => ({
      x: this.x + id * 60,
      y: this.y + rows * this.row + past,
      id,
    }));
    await this.session.send("Input.dispatchTouchEvent", { type, touchPoints });
  }
}

/** The text of the rows that `page` shows now. */
export async function seen(page: Page): Promise<string[]> {
  return texts(await drawn(page));
}

/** The user drags over the row of `page` that reads `text`. */
export async function drags(page: Page, text: string): Promise<void> {
  await page.bringToFront();
  const row = page.locator("#terminal .xterm-rows > div").filter({ hasText: text }).first();
  const { x, y, width, height } = (await row.boundingBox()) as { x: number; y: number; width: number; height: number };
  // Past the sidebar's edge, which can be dragged, and still in the first half of the first letter.
  await page.mouse.move(x + 3.5, y + height / 2);
  await page.mouse.down();
  // Never past the page: Firefox does not tell it of a pointer there.
  await page.mouse.move(x + Math.min(400, width - 8), y + height / 2, { steps: 4 });
  await page.mouse.up();
}

/**
 * What the browser's own copy takes of the row of `page` that reads `text`,
 * once the user dragged over it. `frame` lets a frame of the page pass.
 */
export async function copies(page: Page, frame: () => Promise<void>, text: string): Promise<string> {
  await drags(page, text);
  await frame();
  await page.evaluate(() => {
    document.addEventListener(
      "copy",
      ({ clipboardData }) => {
        document.body.dataset.copied = clipboardData?.getData("text/plain");
      },
      { once: true },
    );
  });
  await page.keyboard.press("ControlOrMeta+c");
  await expect.poll(() => page.evaluate(() => document.body.dataset.copied)).toBeDefined();
  return page.evaluate(() => {
    const { copied } = document.body.dataset;
    delete document.body.dataset.copied;
    return (copied ?? "").trim();
  });
}
