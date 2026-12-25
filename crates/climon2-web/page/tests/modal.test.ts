// What is true of every panel while it is open (WUI-08 of the web monitor
// acceptance documents, and the logic of WACC-04): which part of the view can
// be used, which keys the panel takes, and where Tab goes. No panel of the
// page opens a confirmation yet, so one over a panel is held here.
import { expect, test } from "bun:test";
import { Held, asks, beyond, layers } from "../src/modal";
import { Panels } from "../src/panels";

/** A key press: `key`, with `rest`. */
function press(key: string, rest: object = {}) {
  const plain = { ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  return { key, keyCode: 0, isComposing: false, ...plain, ...rest };
}

test("Escape closes, and Tab and Shift+Tab go on and back", () => {
  expect(asks(press("Escape"))).toBe("close");
  expect(asks(press("Tab"))).toBe("next");
  expect(asks(press("Tab", { shiftKey: true }))).toBe("previous");
  for (const key of ["Enter", " ", "a", "ArrowDown", "Shift"]) {
    expect(asks(press(key))).toBeUndefined();
    expect(asks(press(key, { shiftKey: true }))).toBeUndefined();
  }
  expect(asks(press("Escape", { shiftKey: true }))).toBeUndefined();
});

test("a key with Ctrl, Alt or Meta is the browser's, and one of an input method the input method's", () => {
  for (const key of ["Escape", "Tab"]) {
    for (const held of [{ ctrlKey: true }, { altKey: true }, { metaKey: true }]) {
      expect(asks(press(key, held))).toBeUndefined();
    }
    expect(asks(press(key, { isComposing: true }))).toBeUndefined();
    expect(asks(press(key, { keyCode: 229 }))).toBeUndefined();
  }
});

/** An element of a document, by its place in it. */
class Stop {
  constructor(readonly at: number) {}

  compareDocumentPosition(other: Stop): number {
    return other.at === this.at ? 0 : other.at > this.at ? 4 : 2;
  }
}

test("Tab goes from control to control in the document's order, and round either end", () => {
  const [a, b, c] = [new Stop(10), new Stop(20), new Stop(30)];
  const stops = [a, b, c];
  const walk = (from: Stop, back: boolean) => beyond(stops, from, back);
  expect([a, b, c].map((from) => walk(from, false))).toEqual([b, c, a]);
  expect([a, b, c].map((from) => walk(from, true))).toEqual([c, a, b]);
  // From what is no stop itself: the panel around them, a place between two, and one after them.
  expect([5, 15, 35].map((at) => walk(new Stop(at), false))).toEqual([a, b, a]);
  expect([5, 15, 35].map((at) => walk(new Stop(at), true))).toEqual([c, a, c]);
  expect(beyond([b], b, false)).toBe(b);
  expect(beyond([b], b, true)).toBe(b);
  expect(beyond([], b, false)).toBeUndefined();
  expect(beyond([], b, true)).toBeUndefined();
});

/** The parts of a view whose panels are a list, with tabs, and a confirmation. */
function view() {
  const part = () => ({ hidden: true, inert: false });
  const [terminal, list, confirmation] = [{ ...part(), hidden: false }, part(), part()];
  const panels = new Panels<"sessions" | "keys" | "confirmation", string>([
    ["sessions", "keys"],
    ["confirmation"],
  ]);
  const dialogs = { sessions: list, keys: list, confirmation };
  return {
    panels,
    /** What of each part can be seen, and what of it can be used. */
    now() {
      layers([terminal, list, confirmation], [list, confirmation], panels.open.map((one) => dialogs[one]));
      const told = { terminal, list, confirmation };
      const which = (is: (one: { hidden: boolean; inert: boolean }) => boolean) =>
        Object.entries(told).flatMap(([name, one]) => (is(one) ? [name] : []));
      return { seen: which(({ hidden }) => !hidden), used: which(({ hidden, inert }) => !hidden && !inert) };
    },
  };
}

test("a confirmation over a panel is the one part that can be used, and closes to the panel", () => {
  const { panels, now } = view();
  expect(now()).toEqual({ seen: ["terminal"], used: ["terminal"] });
  panels.show("sessions", "session");
  expect(now()).toEqual({ seen: ["terminal", "list"], used: ["list"] });
  panels.show("keys", "tab");
  expect(now()).toEqual({ seen: ["terminal", "list"], used: ["list"] });
  panels.show("confirmation", "row");
  expect(now()).toEqual({ seen: ["terminal", "list", "confirmation"], used: ["confirmation"] });
  expect(panels.close()).toBe("row");
  expect(now()).toEqual({ seen: ["terminal", "list"], used: ["list"] });
  expect(panels.close()).toBe("session");
  expect(now()).toEqual({ seen: ["terminal"], used: ["terminal"] });
});

test("a key that is held down does nothing more once another panel is on top", () => {
  const { panels } = view();
  const held = new Held();
  const goes = (repeat: boolean) => held.goes({ repeat }, panels.sheet);
  // Opened by a key: its repeats are not the panel's.
  expect(goes(false)).toBe(true);
  expect(goes(true)).toBe(true);
  panels.show("sessions", "session");
  expect(goes(true)).toBe(false);
  // The next press is, and so are its repeats, also from tab to tab.
  expect(goes(false)).toBe(true);
  panels.show("keys", "session");
  expect(goes(true)).toBe(true);
  panels.show("confirmation", "row");
  expect(goes(true)).toBe(false);
  // One press of Escape closes one panel, however long it is held.
  expect(goes(false)).toBe(true);
  panels.close();
  expect(goes(true)).toBe(false);
  expect(goes(false)).toBe(true);
  panels.close();
  // And the session gets nothing of it.
  expect(goes(true)).toBe(false);
  expect(goes(false)).toBe(true);
  expect(goes(true)).toBe(true);
});
