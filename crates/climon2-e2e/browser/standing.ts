// How each page of a test that failed stood, for the record (kept.ts): what
// the browser thinks of the page, what its stopped clock has yet to do,
// whether the terminal waits for a frame, and whether frames still come: the
// browser's own, which a click waits for, and those of the page's clock, in
// which xterm.js draws (#2314, #2452).
//
// Asking a page for a frame may be what makes the browser draw it again. So
// what can be read without a frame is read first, and what a frame changed is
// told beside it.
//
// It names no text of a session, only how many rows show something.
import type { Browser, Page } from "@playwright/test";
import { FRAME } from "./drawn";

/** How often a new page is drawn before a page that has not answered counts as one that does not. */
const DRAWS = 100;

/** A timer of the page's stopped clock, as Playwright keeps it. */
interface Timer {
  type: string;
  callAt: number;
  func: unknown;
}

/** What Playwright's clock leaves in a page. It is Playwright's own, so any of it may be missing. */
interface PageClock {
  controller?: { _now?: { time: number; ticks: number }; _realTime?: unknown; _timers?: Map<number, Timer> };
  builtins?: { requestAnimationFrame?: (callback: () => void) => number };
}

/**
 * Has the browser draw `page` `times` times. An observer is first told of
 * what it observes as the browser draws, and the stopped clock of a test does
 * not stop it as it does the page's own animation frames.
 */
function draws(page: Page, times: number): Promise<void> {
  return page.evaluate(async (times) => {
    for (let time = 0; time < times; time++) {
      await new Promise<void>((resolve) => {
        const observer = new IntersectionObserver(() => {
          observer.disconnect();
          resolve();
        });
        observer.observe(document.documentElement);
      });
    }
  }, times);
}

/** Waits for an animation frame of the browser's own in `page`, which Playwright waits for before a click. */
function animates(page: Page): Promise<void> {
  return page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        const { builtins } = (globalThis as { __pwClock?: PageClock }).__pwClock ?? {};
        (builtins?.requestAnimationFrame ?? requestAnimationFrame)(() => resolve());
      }),
  );
}

/** What can be read of `page` without a frame, on a line each. */
function reads(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const lines = [
      `the document is ${document.visibilityState}, ${document.hasFocus() ? "has" : "has not"} the focus, and is ${document.readyState}`,
    ];
    const { controller } = (globalThis as { __pwClock?: PageClock }).__pwClock ?? {};
    const { _now: now, _realTime: runs, _timers: timers } = controller ?? {};
    if (now && timers) {
      const waits = [...timers.values()].map(({ type, callAt }) => `${type} in ${callAt - now.ticks} ms`);
      lines.push(
        `its clock ${runs ? "runs" : "stands"} at ${new Date(now.time).toISOString()}, and waits for ${waits.join(", ") || "nothing"}`,
      );
    } else {
      lines.push("it has no stopped clock that can be read");
    }
    const cover = document.getElementById("load-screen");
    if (cover) {
      const { visibility, opacity } = getComputedStyle(cover);
      lines.push(`the load screen is ${visibility}, with opacity ${opacity}`);
    }
    const rows = document.querySelector("#terminal .xterm-rows");
    if (rows) {
      const { width, height } = rows.getBoundingClientRect();
      const filled = [...rows.children].filter((row) => row.textContent?.trim()).length;
      // The function that xterm.js gives a frame, by the name that its own build leaves in it.
      const waits = [...(timers?.values() ?? [])].some(({ func }) => String(func).includes("_innerRefresh"));
      lines.push(
        `the terminal is ${width} by ${height} pixels, ${filled} of its ${rows.children.length} rows show something, and its renderer ${waits ? "waits" : "does not wait"} for a frame of the clock`,
      );
    }
    return lines;
  });
}

/** Whether the browser says that the terminal of `page` is in sight: xterm.js draws nothing while it is not. */
function sees(page: Page): Promise<string> {
  return page.evaluate(
    () =>
      new Promise<string>((resolve) => {
        const screen = document.querySelector("#terminal .xterm-screen");
        if (!screen) {
          resolve("there is no terminal");
          return;
        }
        const observer = new IntersectionObserver((entries) => {
          observer.disconnect();
          resolve(`the browser says that the terminal is ${entries.at(-1)?.isIntersecting ? "" : "not "}in sight`);
        });
        observer.observe(screen);
      }),
  );
}

/** What a look at a page says when the page did not answer. */
const SILENT = `no answer, while a new page was drawn ${DRAWS} times`;

/** What was found of one page. */
export interface Standing {
  /** Whether the browser still draws it. */
  drawn: string;
  /** How it stood, a line for each thing. */
  lines: string[];
}

/**
 * How each of `pages` stands now, measured by a new page of `browser`, so
 * that a page which never answers holds nothing up. It is for the record
 * alone: no test passes or fails by it. Undefined when the browser cannot be
 * asked: the test may have closed it, or it crashed.
 */
export async function standing(browser: Browser, pages: Page[]): Promise<Standing[] | undefined> {
  // Asked before anything else is, and before there is another page: what a
  // page says without a frame comes before what a frame may change.
  const first = pages.map((page) => ({ said: reads(page), drawn: draws(page, 1), frame: animates(page) }));
  for (const asked of first.flatMap((one) => Object.values<Promise<unknown>>(one))) {
    // Each is waited for below, one after the other.
    asked.catch(() => {});
  }
  const other = await browser.newPage().catch(() => undefined);
  if (!other) {
    return undefined;
  }
  const answer = <T>(asked: Promise<T>, tells: (said: T) => string) =>
    Promise.race([asked.then(tells, () => "cannot be asked"), draws(other, DRAWS).then(() => SILENT)]);
  const came = () => "came";
  const all = (lines: string[]) => lines.join("; ");
  const found: Standing[] = [];
  for (const [at, page] of pages.entries()) {
    const { said, drawn, frame } = first[at];
    const before = await answer(said, all);
    const once = await answer(drawn, () => "drawn");
    const framed = await answer(frame, came);
    const lines = [`before it was asked for a frame: ${before}`, `a frame of the browser: ${framed}`];
    if (framed === SILENT) {
      lines.push(`the same, brought to the front: ${await answer(page.bringToFront().then(() => animates(page)), came)}`);
    }
    lines.push(`in sight: ${await answer(sees(page), (seen) => seen)}`);
    // This moves the clock of the pages alone. The web monitor's stands.
    lines.push(`a frame of its clock: ${await answer(page.clock.runFor(FRAME), came)}`);
    lines.push(`after those: ${await answer(reads(page), all)}`);
    found.push({ drawn: once === SILENT ? `not drawn, while a new page was drawn ${DRAWS} times` : once, lines });
  }
  await other.close();
  return found;
}
