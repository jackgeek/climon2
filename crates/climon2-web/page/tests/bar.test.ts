// The lost-connection bar (WLOSS-02 and WLOSS-03 of the web monitor
// acceptance documents; resolution #1139, items 1 to 5): what it says, that
// it says it once, and for how long it flashes. The timer is Bun's fake
// one, which the test moves.
import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { Bar, FLASH } from "../src/bar";

beforeEach(() => jest.useFakeTimers());
afterEach(() => jest.useRealTimers());

/** A class list that keeps its names. */
function names() {
  const held = new Set<string>();
  return {
    held,
    add: (name: string) => void held.add(name),
    contains: (name: string) => held.has(name),
    remove: (name: string) => void held.delete(name),
  };
}

/** The parts of the document that the bar draws in, and how often its words were written. */
function parts() {
  const written: string[] = [];
  const text = (name: string) => ({
    said: "",
    get textContent() {
      return this.said;
    },
    set textContent(text: string) {
      written.push(`${name}: ${text}`);
      this.said = text;
    },
  });
  const bar = { hidden: true, classList: names() };
  const view = { hidden: true, classList: names() };
  const [trying, more] = [{ hidden: true }, { hidden: true }];
  const set: string[] = [];
  const retry = Object.assign(text("retry"), {
    setAttribute: (name: string, value: string) => void set.push(`${name}=${value}`),
  });
  return { bar, view, says: text("says"), at: text("at"), trying, more, retry, set, written };
}

const LOST = { says: "The web monitor was stopped", heard: new Date(2030, 0, 1, 9, 5, 7).getTime() };

test("wloss_02: the bar shows what is lost and the last update's time, and marks the view stale", () => {
  const all = parts();
  const { bar, view, says, at, written } = all;
  const drawn = new Bar(all);
  expect(bar.hidden).toBe(true);
  expect([...view.classList.held]).toEqual([]);
  drawn.show(LOST);
  expect(bar.hidden).toBe(false);
  expect(view.hidden).toBe(false);
  expect(says.textContent).toBe("The web monitor was stopped");
  expect(at.textContent).toBe("last update 09:05:07");
  expect([...view.classList.held]).toEqual(["stale"]);
  expect(written).toEqual(["says: The web monitor was stopped", "at: last update 09:05:07"]);
});

test("wloss_03: the bar flashes for a moment each time something is thrown away, and says nothing anew", () => {
  expect(FLASH).toBe(600);
  const all = parts();
  const { bar, view, says, at, written } = all;
  const drawn = new Bar(all);
  drawn.show(LOST);
  written.length = 0;
  // It says that it flashes anew, and not still, for a screen reader to be told once.
  expect(drawn.flash()).toBe(true);
  expect([...bar.classList.held]).toEqual(["flash"]);
  jest.advanceTimersByTime(599);
  expect([...bar.classList.held]).toEqual(["flash"]);
  // Another one within the moment begins it anew.
  expect(drawn.flash()).toBe(false);
  jest.advanceTimersByTime(599);
  expect([...bar.classList.held]).toEqual(["flash"]);
  jest.advanceTimersByTime(1);
  expect([...bar.classList.held]).toEqual([]);
  expect(drawn.flash()).toBe(true);
  // Its words are written once: a screen reader is told once.
  expect(written).toEqual([]);
});

test("a bar that is cleared shows nothing, marks nothing and flashes no more", () => {
  const all = parts();
  const { bar, view, says, at } = all;
  const drawn = new Bar(all);
  drawn.show(LOST);
  drawn.flash();
  drawn.clear();
  expect(bar.hidden).toBe(true);
  expect(says.textContent).toBe("");
  expect(at.textContent).toBe("");
  expect([...bar.classList.held]).toEqual([]);
  expect([...view.classList.held]).toEqual([]);
  // The class of another flash is not this one's to take away later.
  bar.classList.add("flash");
  jest.advanceTimersByTime(600);
  expect([...bar.classList.held]).toEqual(["flash"]);
});

test("wloss_06: words that stay as they are are not written again, and another reason is", () => {
  const all = parts();
  const drawn = new Bar(all);
  drawn.show(LOST);
  all.written.length = 0;
  drawn.show({ ...LOST });
  expect(all.written).toEqual([]);
  drawn.show({ ...LOST, says: "The web monitor is restarting" });
  expect(all.written).toEqual(["says: The web monitor is restarting"]);
});

test("a page that was never told anything names no time", () => {
  const all = parts();
  new Bar(all).show({ says: "Connection lost. Reconnecting...", heard: undefined });
  expect(all.at.textContent).toBe("");
  expect(all.says.textContent).toBe("Connection lost. Reconnecting...");
});

test("wloss_06, wloss_09: the bar says when an attempt is under way, and more once the page is stuck, and writes no words for it", () => {
  const all = parts();
  const { trying, more, set, written } = all;
  const drawn = new Bar(all);
  drawn.show(LOST);
  drawn.tries({ now: false, stuck: false, offers: "retry" });
  written.length = 0;
  set.length = 0;
  drawn.tries({ now: true, stuck: false, offers: "retry" });
  expect([trying.hidden, more.hidden]).toEqual([false, true]);
  drawn.tries({ now: false, stuck: true, offers: "retry" });
  expect([trying.hidden, more.hidden]).toEqual([true, false]);
  // Retry now can be pressed while the page waits for its next attempt.
  expect(set).toEqual(["aria-disabled=true", "aria-disabled=false"]);
  expect(written).toEqual([]);
  drawn.tries({ now: true, stuck: true, offers: "retry" });
  drawn.clear();
  expect([trying.hidden, more.hidden]).toEqual([true, true]);
  expect(set.at(-1)).toBe("aria-disabled=false");
});

test("wmsg_07: the bar's button says what the user may do, and is written when that changes", () => {
  const all = parts();
  const drawn = new Bar(all);
  drawn.show(LOST);
  all.written.length = 0;
  const waits = { now: false, stuck: false };
  for (const offers of ["retry", "retry", "reconnect", "reload"] as const) {
    drawn.tries({ ...waits, offers });
  }
  expect(all.written).toEqual(["retry: Retry now", "retry: Reconnect", "retry: Reload"]);
  expect(all.set.at(-1)).toBe("aria-disabled=false");
  // The next bar begins with the first again.
  drawn.clear();
  expect(all.retry.textContent).toBe("Retry now");
});
