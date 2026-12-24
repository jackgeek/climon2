// WLOSS-06 of the web monitor acceptance documents at Contract: when the
// page's attempts are made. Every number is written here from that row and
// from resolutions #1015 (items 14 and 19) and #1134 (item 26). The clock
// and the random number are the test's.
import { expect, test } from "bun:test";
import { LOOK, STEADY, STUCK, Schedule, UNANSWERED, slept } from "../src/schedule";

/** The delays of the attempts, from the one that follows a loss on. */
const DELAYS = [0, 1000, 2000, 4000, 8000, 16_000, 30_000, 30_000, 30_000];

/** A schedule on a clock that the test moves, with `random` as its random number. */
function schedule(random = 0.5) {
  const time = { at: 1_000_000 };
  const made = new Schedule(
    () => time.at,
    () => random,
  );
  /** The next `count` delays. */
  const next = (count = 1) => Array.from({ length: count }, () => made.next());
  return { time, made, next };
}

test("wloss_06: the first attempt is immediate, and the delays double from 1 to 30 seconds without end", () => {
  const { next } = schedule();
  expect(next(DELAYS.length)).toEqual(DELAYS);
  expect(new Set(next(5000))).toEqual(new Set([30_000]));
});

test("wloss_06: each delay is within 20% of its number, and the first is spread by nothing", () => {
  const least = schedule(0).next(DELAYS.length);
  const most = schedule(1 - Number.EPSILON).next(DELAYS.length);
  for (const [at, delay] of DELAYS.entries()) {
    expect(least[at]).toBeCloseTo(delay * 0.8, 6);
    expect(most[at]).toBeCloseTo(delay * 1.2, 6);
  }
  expect([least[0], most[0]]).toEqual([0, 0]);
});

test("wloss_06: the delays start again after 15 seconds connected, and not after 14.999", () => {
  expect(STEADY).toBe(15_000);
  const { time, made, next } = schedule();
  next(4);
  made.connected();
  time.at += 14_999;
  expect(next(2)).toEqual([8000, 16_000]);
  made.connected();
  time.at += 15_000;
  expect(next(3)).toEqual([0, 1000, 2000]);
});

test("wloss_06: the time that an attempt takes is no time connected", () => {
  const { time, made, next } = schedule();
  next(2);
  made.connected();
  time.at += 1000;
  expect(next()).toEqual([2000]);
  // Not connected since, however long it takes.
  time.at += 60_000;
  expect(next(2)).toEqual([4000, 8000]);
});

test("wloss_07: started again, the next attempt is immediate and the delays begin anew", () => {
  const { made, next } = schedule();
  next(6);
  made.again();
  expect(next(3)).toEqual([0, 1000, 2000]);
  // Also while it is connected, for a moment only.
  made.connected();
  made.again();
  expect(next(2)).toEqual([0, 1000]);
});

test("the times that attempts.ts waits for are those agreed", () => {
  expect([UNANSWERED, STUCK]).toEqual([10_000, 30_000]);
});

test("wloss_08: a page slept when a look comes 5 seconds late, and not when it was only busy", () => {
  expect(LOOK).toBe(5000);
  expect([slept(5000), slept(9999), slept(10_000), slept(3_600_000)]).toEqual([false, false, true, true]);
});
