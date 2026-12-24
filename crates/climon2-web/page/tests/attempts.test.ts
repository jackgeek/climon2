// WLOSS-06 to WLOSS-09 of the web monitor acceptance documents, as far as
// the page decides them without a browser: WLOSS-06 is proven here at
// Contract. Each expectation is written from those rows and from resolutions
// #1015 (items 14 to 20) and #1134 (item 26). The timers are Bun's fake
// ones and the clock is the test's, which moves both together, or the clock
// alone while the page sleeps. The random number is in its middle.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Attempts, type Progress } from "../src/attempts";
import { Schedule } from "../src/schedule";

beforeEach(() => jest.useFakeTimers());
afterEach(() => {
  jest.clearAllTimers();
  jest.useRealTimers();
});

/** An attempt, as the page made it. */
type Made = { at: number; progress: Progress; over: boolean; asked: boolean };

/** A page that is to be connected, and what became of it. */
function page() {
  const time = { at: 0 };
  const browser = { online: true, visible: true };
  const made: Made[] = [];
  const shown: string[] = [];
  const offered: string[] = [];
  const ended: unknown[] = [];
  const checked = { count: 0 };
  /** What the page did, in order: it heard that it woke, made an attempt, or asked its connection. */
  const did: string[] = [];
  const attempts = new Attempts(
    {
      woke: () => void did.push("woke"),
      shows: ({ now, stuck, offers }) => {
        // The bar says all three, so none may be left out.
        expect([typeof now, typeof stuck]).toEqual(["boolean", "boolean"]);
        offered.push(offers);
        shown.push(`${now ? "trying" : "waiting"}${stuck ? ", stuck" : ""}`);
      },
      reloads: () => void did.push("reloads"),
      ended: (code) => void ended.push(code),
      online: () => browser.online,
      visible: () => browser.visible,
      now: () => time.at,
    },
    new Schedule(
      () => time.at,
      () => 0.5,
    ),
  );
  const live = {
    checks() {
      checked.count += 1;
      did.push("checks");
    },
  };
  const last = () => made[made.length - 1];
  return {
    attempts,
    last,
    browser,
    made,
    ended,
    checked,
    did,
    /** What it showed last. */
    shows: () => shown[shown.length - 1],
    /** What it offered its user last. */
    offers: () => offered[offered.length - 1],
    /** What it showed since this was last read. */
    shown: () => shown.splice(0),
    /** When each attempt was made. */
    times: () => made.map(({ at }) => at),
    /** The attempts that are not over: abandoned, or ended. */
    under: () => made.filter(({ over }) => !over).length,
    starts() {
      attempts.starts((progress, asked) => {
        const one = { at: time.at, progress, over: false, asked };
        made.push(one);
        did.push("attempt");
        return () => {
          one.over = true;
        };
      });
    },
    /** `millis` pass, a millisecond at a time where it matters: every timer is run at its own time. */
    passes(millis: number) {
      for (let left = millis; left > 0; left -= 1) {
        time.at += 1;
        jest.advanceTimersByTime(1);
      }
    },
    /** The page sleeps for `millis`: its clock goes on and its timers do not. */
    sleeps(millis: number) {
      time.at += millis;
    },
    connects() {
      last().progress.opened();
      last().progress.connected(live);
    },
    fails(code?: number) {
      last().over = true;
      last().progress.ended(code);
    },
  };
}

/** A page that was connected and is lost, whose first attempt has failed too: it waits for 1 second. */
function failing() {
  const one = page();
  one.starts();
  one.connects();
  one.passes(15_000);
  one.fails();
  one.fails();
  one.made.splice(0);
  one.shown();
  return one;
}

test("wloss_06: refused every time, the page tries at once, then after 1, 2, 4, 8, 16 and 30 seconds, without end", () => {
  const one = page();
  one.starts();
  expect(one.times()).toEqual([0]);
  one.connects();
  one.passes(20_000);
  one.fails(1006);
  // The first is at the moment of the loss, and one at a time.
  expect(one.times()).toEqual([0, 20_000]);
  let at = 20_000;
  const expected = [0, at];
  for (const delay of [1000, 2000, 4000, 8000, 16_000, 30_000, 30_000, 30_000]) {
    one.fails(1006);
    expect(one.shows()).toContain("waiting");
    one.passes(delay - 1);
    expect(one.times()).toEqual(expected);
    one.passes(1);
    at += delay;
    expected.push(at);
    expect(one.times()).toEqual(expected);
    expect(one.shows()).toContain("trying");
    expect(one.under()).toBe(1);
  }
  expect(one.ended).toEqual(Array(9).fill(1006));
});

test("wloss_06: the delays go on after 14.999 seconds connected and start again after 15", () => {
  for (const [connected, next] of [
    [14_999, 2000],
    [15_000, 0],
  ]) {
    const one = failing();
    one.passes(1000);
    one.connects();
    one.passes(connected);
    const lost = one.made[0].at + connected;
    one.fails();
    one.passes(2000);
    expect(one.times()[1] - lost).toBe(next);
  }
});

test("wloss_06: an attempt that is not accepted is given up at 10 seconds and counts as a failure", () => {
  const one = failing();
  one.passes(1000);
  one.passes(9999);
  expect(one.under()).toBe(1);
  expect(one.shows()).toBe("trying");
  one.passes(1);
  expect(one.under()).toBe(0);
  expect(one.shows()).toBe("waiting");
  // The next delay is the next one.
  one.passes(1999);
  expect(one.made.length).toBe(1);
  one.passes(1);
  expect(one.made.length).toBe(2);
});

test("wloss_06: a socket that opened has 10 seconds more until the web monitor tells something", () => {
  const one = failing();
  one.passes(1000);
  one.passes(9999);
  one.made[0].progress.opened();
  one.passes(9999);
  expect(one.under()).toBe(1);
  one.passes(1);
  expect(one.under()).toBe(0);
  // One that is connected has no such end.
  one.passes(2000);
  one.connects();
  one.shown();
  one.passes(60_000);
  expect(one.under()).toBe(1);
  expect(one.made.length).toBe(2);
  expect(one.shown()).toEqual([]);
});

test("wloss_07: seen again, back on the network and by Retry now, a page that waits tries at once and its delays start again", () => {
  for (const way of ["wakes", "up", "retries"] as const) {
    const one = failing();
    one.passes(1000);
    one.fails();
    one.passes(500);
    one.attempts[way]();
    expect([way, one.times()]).toEqual([way, [16_000, 16_500]]);
    expect(one.under()).toBe(1);
    // The wait that it came before brings no other, and the delays are the first.
    one.fails();
    one.passes(999);
    expect(one.made.length).toBe(2);
    one.passes(1);
    expect(one.made.length).toBe(3);
    one.fails();
    one.passes(2000);
    expect(one.made.length).toBe(4);
  }
});

test("wloss_07: there is one attempt at a time, whatever asks for another", () => {
  const one = failing();
  one.passes(1000);
  one.shown();
  // The user asks while one is under way: it goes on.
  one.attempts.retries();
  expect(one.made.length).toBe(1);
  // What the browser says may mean that it is dead: it is abandoned first.
  one.attempts.wakes();
  expect(one.made.map(({ over }) => over)).toEqual([true, false]);
  one.attempts.up();
  expect(one.made.map(({ over }) => over)).toEqual([true, true, false]);
  expect(one.shows()).toBe("trying");
  // The new one has its whole time.
  one.passes(9999);
  expect(one.under()).toBe(1);
  one.passes(1);
  expect(one.under()).toBe(0);
});

test("wloss_07, wloss_08: a page that is connected asks its connection, and its delays start again", () => {
  for (const way of ["wakes", "up"] as const) {
    const one = failing();
    one.passes(1000);
    one.fails();
    one.passes(2000);
    one.connects();
    one.passes(100);
    one.attempts[way]();
    expect(one.checked.count).toBe(1);
    expect(one.made.length).toBe(2);
    expect(one.under()).toBe(1);
    // It is dead: the next attempt is at once, though it was connected for a moment only.
    one.fails();
    expect(one.made.length).toBe(3);
    one.fails();
    one.passes(1000);
    expect(one.made.length).toBe(4);
  }
  // Retry now is not there to be pressed.
  const one = failing();
  one.passes(1000);
  one.connects();
  one.attempts.retries();
  expect([one.made.length, one.checked.count]).toEqual([1, 0]);
});

test("wloss_08: a page that is seen and finds its clock jumped is woken", () => {
  const one = failing();
  one.passes(1000);
  one.connects();
  one.passes(12_000);
  expect(one.checked.count).toBe(0);
  one.sleeps(4999);
  one.passes(5000);
  expect(one.checked.count).toBe(0);
  one.sleeps(60_000);
  one.passes(5000);
  expect(one.checked.count).toBe(1);
  // Once for one sleep.
  one.passes(21_000);
  expect(one.checked.count).toBe(1);
  // While it waits it tries at once.
  one.fails();
  one.fails();
  const { length } = one.made;
  one.passes(1000);
  one.fails();
  one.passes(2000);
  one.fails();
  one.sleeps(60_000);
  one.passes(3999);
  expect(one.made.length).toBe(length + 3);
});

test("wloss_08: a page that nobody sees is not woken by its slow timers, but when it is seen", () => {
  const one = failing();
  one.passes(1000);
  one.connects();
  one.browser.visible = false;
  for (let looks = 0; looks < 5; looks += 1) {
    one.sleeps(55_000);
    one.passes(5000);
  }
  expect(one.checked.count).toBe(0);
  one.sleeps(55_000);
  one.browser.visible = true;
  one.attempts.wakes();
  expect(one.checked.count).toBe(1);
  // The look that was under way does not wake it again.
  one.passes(5000);
  expect(one.checked.count).toBe(1);
});

test("wloss_09: after 30 seconds of failing with the network up the page is stuck, until it is connected", () => {
  const one = page();
  one.starts();
  one.connects();
  one.passes(15_000);
  one.fails();
  // It never gets an answer.
  one.passes(29_999);
  expect(one.shown().some((said) => said.includes("stuck"))).toBe(false);
  one.passes(1);
  expect(one.shows()).toContain("stuck");
  one.passes(20_000);
  expect(one.shows()).toContain("stuck");
  one.attempts.wakes();
  expect(one.shows()).toBe("trying, stuck");
  one.connects();
  one.passes(15_000);
  one.shown();
  one.fails();
  expect(one.shown()).toEqual(["trying"]);
  one.passes(29_999);
  expect(one.shows()).not.toContain("stuck");
});

test("wloss_09: a connection ends the 30 seconds, and they do not go on after it", () => {
  const one = failing();
  one.passes(1000);
  one.connects();
  one.shown();
  one.passes(60_000);
  expect(one.shown()).toEqual([]);
  // A later loss has 30 seconds of its own.
  one.fails();
  expect(one.shown()).toEqual(["trying"]);
});

test("wloss_09: with the network down the page is not stuck, however long it fails", () => {
  const one = failing();
  one.passes(1000);
  one.browser.online = false;
  one.attempts.down();
  one.passes(120_000);
  expect(one.shown().some((said) => said.includes("stuck"))).toBe(false);
  // It goes on trying all the same.
  expect(one.made.length).toBeGreaterThan(3);
  one.browser.online = true;
  one.attempts.up();
  one.passes(29_999);
  expect(one.shows()).not.toContain("stuck");
  one.passes(1);
  expect(one.shows()).toContain("stuck");
  // And what it says goes when the network does.
  one.attempts.down();
  expect(one.shows()).not.toContain("stuck");
});

test("wloss_09: a page that is lost with the network down is not stuck either", () => {
  const one = page();
  one.browser.online = false;
  one.starts();
  one.fails();
  one.passes(120_000);
  expect(one.shown().some((said) => said.includes("stuck"))).toBe(false);
});

test("a page that is connected shows nothing of attempts when the network comes and goes", () => {
  const one = page();
  one.starts();
  one.connects();
  one.shown();
  one.attempts.down();
  one.attempts.up();
  one.passes(60_000);
  expect(one.shown()).toEqual([]);
  // Nor did the 30 seconds begin while it was.
  one.fails();
  expect(one.shown()).toEqual(["trying"]);
});

test("a page that was signed out makes no attempt, whatever happens", () => {
  const signedOut = [
    (one: ReturnType<typeof page>) => one.made[0].progress.stopped(),
    (one: ReturnType<typeof page>) => one.attempts.stops(),
  ];
  for (const out of signedOut) {
    const one = failing();
    one.passes(1000);
    out(one);
    // Nothing is left that would happen later.
    expect(jest.getTimerCount()).toBe(0);
    expect(one.under()).toBe(0);
    one.shown();
    one.attempts.wakes();
    one.attempts.up();
    one.attempts.down();
    one.attempts.retries();
    one.sleeps(60_000);
    one.passes(120_000);
    expect(one.made.length).toBe(1);
    expect(one.checked.count).toBe(0);
    expect(one.shown()).toEqual([]);
    // Paired again it starts as any page.
    one.starts();
    expect(one.made.length).toBe(2);
    one.fails();
    expect(one.made.length).toBe(3);
    one.fails();
    expect(one.shows()).toBe("waiting");
    one.passes(1000);
    expect(one.made.length).toBe(4);
    one.attempts.stops();
  }
});

/** A page that failed once with 1006, and then, after `before`, is closed with `code`. */
function closed(code: number, before: (one: ReturnType<typeof page>) => void): ReturnType<typeof page> {
  const one = page();
  one.browser.online = false;
  one.starts();
  one.fails(1006);
  one.browser.online = true;
  before(one);
  one.shown();
  one.fails(code);
  return one;
}

const BEFORE = [
  (one: ReturnType<typeof page>) => one.connects(),
  (one: ReturnType<typeof page>) => one.passes(100),
];

test.each([
  [4005, "reconnect"],
  [4006, "reconnect"],
  [4007, "reload"],
])("wmsg_07: a page closed with %d makes no attempt by itself, whatever happens, and offers to %s", (code, offers) => {
  for (const before of BEFORE) {
    const one = closed(code, before);
    expect(one.ended).toEqual([1006, code]);
    expect(one.shown()).toEqual(["waiting"]);
    expect(one.offers()).toBe(offers);
    expect(jest.getTimerCount()).toBe(0);
    one.attempts.wakes();
    one.attempts.up();
    one.attempts.down();
    one.sleeps(60_000);
    one.passes(120_000);
    expect(one.made.length).toBe(2);
    expect(one.shown()).toEqual([]);
    one.attempts.stops();
  }
});

test.each([4005, 4006])("wmsg_07: Reconnect after %d is the user's act, for that one attempt", (code) => {
  for (const before of BEFORE) {
    const one = closed(code, before);
    one.attempts.retries();
    expect(one.made.map(({ asked }) => asked)).toEqual([false, false, true]);
    expect([one.shows(), one.offers()]).toEqual(["trying", "retry"]);
    // It is connected as any page from then on: what it does by itself is
    // no act of its user, and its delays began again.
    one.connects();
    one.fails(1006);
    expect(one.made.length).toBe(4);
    expect(one.last().asked).toBe(false);
    one.attempts.stops();
  }
  // One that was not accepted is not asked for again in the user's name.
  const one = closed(code, BEFORE[0]);
  one.attempts.retries();
  one.fails(1006);
  one.passes(1000);
  expect(one.made.map(({ asked }) => asked)).toEqual([false, false, true, false]);
  // Nor is Retry now more than it was: the page connects by itself.
  one.fails(1006);
  one.attempts.retries();
  expect(one.last().asked).toBe(false);
});

test("wmsg_07: after 4007 the user's press loads the page again, and connects nothing", () => {
  const one = closed(4007, BEFORE[0]);
  one.did.splice(0);
  one.attempts.retries();
  expect(one.did).toEqual(["reloads"]);
  expect(one.made.length).toBe(2);
});

test("wmsg_07: a connection that the web monitor closed with 4001 is tried at once, and then on the usual schedule", () => {
  // Its delays had grown, and it was connected for less than 15 seconds.
  for (const [code, delays] of [
    [4001, [0, 1000, 2000]],
    [4002, [4000, 8000]],
    [4004, [4000, 8000]],
    [4999, [4000, 8000]],
    [undefined, [4000, 8000]],
  ] as const) {
    const one = failing();
    one.passes(1000);
    one.fails();
    one.passes(2000);
    one.connects();
    one.passes(1);
    let { length } = one.made;
    one.fails(code);
    for (const delay of delays) {
      if (delay > 0) {
        one.passes(delay - 1);
        expect(one.made.length, `${code} before ${delay}`).toBe(length);
        one.passes(1);
      }
      length += 1;
      expect(one.made.length, `${code} after ${delay}`).toBe(length);
      // An attempt that is closed with 4001 has the usual delays.
      one.fails(code);
    }
    one.attempts.stops();
  }
});

test("wloss_06: a page that is lost soon after it was opened tries at once too, and then goes on with its delays", () => {
  const one = page();
  one.starts();
  one.passes(400);
  one.connects();
  one.passes(100);
  one.fails();
  expect(one.times()).toEqual([0, 500]);
  one.connects();
  one.passes(100);
  one.fails();
  one.passes(999);
  expect(one.made.length).toBe(2);
  one.passes(1);
  expect(one.times()).toEqual([0, 500, 1600]);
});

test("a page that was stuck as it was signed out is not stuck when it is paired again", () => {
  const one = failing();
  one.passes(45_000);
  expect(one.shows()).toContain("stuck");
  one.attempts.stops();
  one.shown();
  one.starts();
  expect(one.shown()).toEqual(["trying"]);
  one.attempts.stops();
});

test("a page that never was connected does nothing until it starts", () => {
  const one = page();
  one.attempts.wakes();
  one.attempts.up();
  one.attempts.down();
  one.attempts.retries();
  one.passes(60_000);
  expect([one.made, one.shown()]).toEqual([[], []]);
});

test("started again while it is connected, a page abandons that connection first", () => {
  const one = page();
  one.starts();
  one.connects();
  one.starts();
  expect(one.made.map(({ over }) => over)).toEqual([true, false]);
});

test("wloss_05: a page that is seen again, or slept, says so before it asks its connection or makes an attempt", () => {
  const one = page();
  one.starts();
  one.connects();
  one.did.splice(0);
  one.attempts.wakes();
  expect(one.did).toEqual(["woke", "checks"]);
  one.fails();
  one.fails();
  one.did.splice(0);
  one.attempts.wakes();
  expect(one.did).toEqual(["woke", "attempt"]);
  // A timer that finds that the clock jumped.
  one.did.splice(0);
  one.sleeps(60_000);
  one.passes(5000);
  expect(one.did).toEqual(["woke", "attempt"]);
  // The network is back.
  one.did.splice(0);
  one.attempts.up();
  expect(one.did).toEqual(["woke", "attempt"]);
});

test("wloss_05: a page that is not to be connected says so too, and does nothing else", () => {
  const one = page();
  one.attempts.wakes();
  expect(one.did).toEqual(["woke"]);
  one.starts();
  one.attempts.stops();
  one.did.splice(0);
  one.attempts.wakes();
  expect(one.did).toEqual(["woke"]);
});
