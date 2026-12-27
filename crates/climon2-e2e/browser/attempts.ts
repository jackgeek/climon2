// The attempts of a page to be connected, as its browser sees them: when
// each was made on the page's clock, and what came and went on its socket.
// A test makes the browser say that the page was hidden and is seen, and
// that a connection ended, as a page test cannot have a real one do.
import { type BrowserContext, type Page, expect, test } from "@playwright/test";

declare global {
  /** Each socket that the page opened, from the first of this document. */
  var attempts: { at: number; socket: WebSocket; pings: number; pongs: number; answers: number; heard: number | undefined }[];
  /** Whether each attempt fails, as one made offline does. */
  var unreachable: boolean;
}

/** How long the browser waits before an attempt, in ms, when the page's random number is in its middle. */
export const DELAYS = [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000];

/** How long a connection lasts, in ms, for the first attempt after it to be made at once. */
export const STEADY = 15_000;

/** How long the web monitor may leave the page's `ping` with no `pong`, in ms. */
export const ANSWER = 3_000;

/** The attempts of `page`, which has loaded nothing yet. Its random numbers are all in the middle, so that each delay is its number. One made while its browser is offline fails. */
export async function watched(page: Page): Promise<void> {
  await page.addInitScript(() => {
    Math.random = () => 0.5;
    globalThis.attempts = [];
    const { WebSocket } = globalThis;
    globalThis.WebSocket = class extends WebSocket {
      private readonly kept: (typeof attempts)[number];

      constructor(address: string | URL) {
        super(address);
        this.kept = { at: Date.now(), socket: this, pings: 0, pongs: 0, answers: 0, heard: undefined };
        attempts.push(this.kept);
        if (!navigator.onLine || globalThis.unreachable) {
          // Playwright's WebKit opens sockets while its context is offline.
          this.close();
        }
        this.addEventListener("message", ({ data }) => {
          this.kept.heard = Date.now();
          this.kept.pongs += Number(data === '{"type":"pong"}');
        });
      }

      override send(data: Parameters<WebSocket["send"]>[0]) {
        super.send(data);
        this.kept.pings += Number(data === '{"type":"ping"}');
        this.kept.answers += Number(data === '{"type":"pong"}');
      }
    };
  });
}

/** When each attempt of `page` was made, in ms of its clock. */
export function made(page: Page): Promise<number[]> {
  return page.evaluate(() => attempts.map(({ at }) => at));
}

/** What `page` sent and got on its latest socket: its own pings, the pongs for them, and its answers to the web monitor's. */
export function heard(page: Page): Promise<{ pings: number; pongs: number; answers: number }> {
  return page.evaluate(() => {
    const { pings, pongs, answers } = attempts[attempts.length - 1];
    return { pings, pongs, answers };
  });
}

/** Waits until the latest attempt of `page` has failed, and the page waits for the next one. */
export async function waits(page: Page): Promise<void> {
  await expect(page.locator("#lost")).toBeVisible();
  await expect(page.locator("#lost-retry")).toHaveAttribute("aria-disabled", "false");
}

/** Waits until `page` is connected and no bar is shown. */
export async function connected(page: Page): Promise<void> {
  await expect(page.locator("#lost")).toBeHidden();
  await expect(page.locator("#terminal .xterm-screen")).toBeVisible();
}

/** The next attempt of `page`, which waits for it, is made when `delay` ms of its clock have passed and not before. */
export async function after(page: Page, delay: number): Promise<void> {
  const before = await made(page);
  const now = await page.evaluate(() => Date.now());
  await page.clock.runFor(delay - 1);
  expect(await made(page)).toEqual(before);
  await page.clock.runFor(1);
  expect(await made(page)).toEqual([...before, now + delay]);
}

/** When something last came to `page`, in ms of its clock. Nothing came on a socket of an attempt that failed. */
export function lastHeard(page: Page): Promise<number> {
  return page.evaluate(() => Math.max(...attempts.flatMap(({ heard }) => heard ?? [])));
}

/** The connection of `page` ends, while its web monitor goes on. */
export function cut(page: Page): Promise<void> {
  return page.evaluate(() => attempts[attempts.length - 1].socket.close());
}

/**
 * The connection of `page` ends, and its browser is offline from then on. The
 * connection ends first, and every attempt fails until the browser is offline.
 * The other way round, Chromium holds back the end of a connection on which
 * the web monitor says something meanwhile, for a minute, and may never tell
 * of the end of one on which the page does.
 */
export async function goesOffline(page: Page, context: BrowserContext): Promise<void> {
  await page.evaluate(async () => {
    globalThis.unreachable = true;
    const { socket } = attempts[attempts.length - 1];
    await new Promise((ended) => {
      socket.addEventListener("close", ended);
      socket.close();
    });
  });
  await context.setOffline(true);
  await page.evaluate(() => {
    globalThis.unreachable = false;
  });
}

/**
 * The browser of `context` is offline from now on, and its connections stay as
 * they are. Only for a test that `goesOffline` does not fit: `why` says so,
 * and is shown in the test's trace.
 */
export function onlyOffline(context: BrowserContext, why: string): Promise<void> {
  return test.step(`offline without goesOffline: ${why}`, () => context.setOffline(true));
}

/** `page` was hidden, and is seen again. */
export function seen(page: Page): Promise<void> {
  return page.evaluate(() => {
    for (const state of ["hidden", "visible"]) {
      Object.defineProperty(document, "visibilityState", { value: state, configurable: true });
      document.dispatchEvent(new Event("visibilitychange"));
    }
  });
}

/** `page` was hidden and is seen again, and its web monitor has read all that it said until then. */
export async function settled(page: Page): Promise<void> {
  const { pongs } = await heard(page);
  await seen(page);
  await expect.poll(async () => (await heard(page)).pongs).toBeGreaterThan(pongs);
}

/** The `hello` of each connection of `page`, which has not connected yet: why it connected, as which page, and to which session. */
export function hellos(page: Page): { opened: string; page: string; session: string | null }[] {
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
