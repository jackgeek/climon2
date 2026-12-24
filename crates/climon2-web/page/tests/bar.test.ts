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
  const view = { classList: names() };
  return { bar, view, says: text("says"), at: text("at"), written };
}

const LOST = { says: "The web monitor was stopped", heard: new Date(2030, 0, 1, 9, 5, 7).getTime() };

test("wloss_02: the bar shows what is lost and the last update's time, and marks the view stale", () => {
  const { bar, view, says, at, written } = parts();
  const drawn = new Bar(bar, says, at, view);
  expect(bar.hidden).toBe(true);
  expect([...view.classList.held]).toEqual([]);
  drawn.show(LOST);
  expect(bar.hidden).toBe(false);
  expect(says.textContent).toBe("The web monitor was stopped");
  expect(at.textContent).toBe("last update 09:05:07");
  expect([...view.classList.held]).toEqual(["stale"]);
  expect(written).toEqual(["says: The web monitor was stopped", "at: last update 09:05:07"]);
});

test("wloss_03: the bar flashes for a moment each time something is thrown away, and says nothing anew", () => {
  expect(FLASH).toBe(600);
  const { bar, view, says, at, written } = parts();
  const drawn = new Bar(bar, says, at, view);
  drawn.show(LOST);
  written.length = 0;
  drawn.flash();
  expect([...bar.classList.held]).toEqual(["flash"]);
  jest.advanceTimersByTime(599);
  expect([...bar.classList.held]).toEqual(["flash"]);
  // Another one within the moment begins it anew.
  drawn.flash();
  jest.advanceTimersByTime(599);
  expect([...bar.classList.held]).toEqual(["flash"]);
  jest.advanceTimersByTime(1);
  expect([...bar.classList.held]).toEqual([]);
  // Its words are written once: a screen reader is told once.
  expect(written).toEqual([]);
});

test("a bar that is cleared shows nothing, marks nothing and flashes no more", () => {
  const { bar, view, says, at } = parts();
  const drawn = new Bar(bar, says, at, view);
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
