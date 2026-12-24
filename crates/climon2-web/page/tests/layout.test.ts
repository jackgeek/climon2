// WUI-02 of the web monitor acceptance documents in the page's logic: what
// each command does to the wide layout, and where the keyboard goes.
import { expect, test } from "bun:test";
import { Layout, SESSION_LEAST, SIDEBAR_LEAST } from "../src/layout";
import type { Preferences } from "../src/messages";
import { choices, preferences } from "./preferences";

/** A page wide enough for any sidebar here. */
const WIDE = 4000;

/** The layout of a user who chose `chosen`. */
function layout(chosen: Partial<Preferences> = {}) {
  const { choices: made, asked } = choices(chosen);
  const mine = new Layout(made);
  return {
    mine,
    asked,
    /** What shows: the sidebar, whether every drawer is hidden, and whether the list is open. */
    shows: () => [mine.sidebar, mine.hidden, mine.list],
    /** The web monitor tells that the preferences are `now`, by another web view's choice. */
    told(now: Partial<Preferences>) {
      made.tells(preferences(now));
      mine.told();
    },
  };
}

test("Open sessions drawer opens it, moves the keyboard in, and closes it", () => {
  const { mine, shows, asked } = layout({ sidebar: "closed" });
  expect(mine.sessions(false)).toBe("sidebar");
  expect(shows()).toEqual(["expanded", false, false]);
  expect(mine.sessions(false)).toBe("sidebar");
  expect(shows()).toEqual(["expanded", false, false]);
  expect(mine.sessions(true)).toBe("session");
  expect(shows()).toEqual(["closed", false, false]);
  expect(asked()).toEqual([
    ["sidebar", "expanded"],
    ["sidebar", "closed"],
  ]);
});

test("a sidebar that is opened again is as it was before it closed", () => {
  // Closed here, collapsed when the page was opened.
  const here = layout({ sidebar: "collapsed" });
  here.mine.sessions(true);
  here.mine.sessions(false);
  expect(here.shows()).toEqual(["collapsed", false, false]);
  // Collapsed here, and closed here.
  const both = layout();
  both.mine.collapse();
  both.mine.sessions(true);
  both.mine.sessions(false);
  expect(both.shows()).toEqual(["collapsed", false, false]);
  // Collapsed here, and closed in another web view.
  const there = layout();
  there.mine.collapse();
  there.told({ sidebar: "closed" });
  there.mine.sessions(false);
  // The choice to collapse is still under way, so it holds over the other.
  expect(there.shows()).toEqual(["collapsed", false, false]);
  // Collapsed and closed in another web view.
  const other = layout();
  other.told({ sidebar: "collapsed" });
  other.told({ sidebar: "closed" });
  expect(other.shows()).toEqual(["closed", false, false]);
  other.mine.sessions(false);
  expect(other.shows()).toEqual(["collapsed", false, false]);
});

test("the Collapse button swaps the expanded and the collapsed sidebar", () => {
  const { mine, shows, asked } = layout();
  mine.collapse();
  expect(shows()).toEqual(["collapsed", false, false]);
  mine.collapse();
  expect(shows()).toEqual(["expanded", false, false]);
  expect(asked()).toEqual([
    ["sidebar", "collapsed"],
    ["sidebar", "expanded"],
  ]);
});

test("Hide all drawers hides them and brings them back as they were", () => {
  for (const sidebar of ["expanded", "collapsed", "closed"] as const) {
    const { mine, shows, asked } = layout({ sidebar });
    expect(mine.drawers()).toBe("session");
    expect(shows()).toEqual([sidebar, true, false]);
    expect(mine.drawers()).toBe("session");
    expect(shows()).toEqual([sidebar, false, false]);
    expect(asked()).toEqual([
      ["drawers_hidden", true],
      ["drawers_hidden", false],
    ]);
  }
});

test("Open sessions drawer brings every hidden drawer back, and the sidebar with them", () => {
  const states = [
    ["expanded", "expanded"],
    ["collapsed", "collapsed"],
    ["closed", "expanded"],
  ] as const;
  for (const [before, after] of states) {
    for (const within of [false, true]) {
      const { mine, shows } = layout({ sidebar: before, drawers_hidden: true });
      expect(mine.sessions(within)).toBe("sidebar");
      expect(shows()).toEqual([after, false, false]);
    }
  }
});

test("the large list closes to what was there, and no other command acts under it", () => {
  for (const from of ["session", "sidebar"] as const) {
    const { mine, shows, asked } = layout({ sidebar: "collapsed" });
    mine.openList(from);
    expect(shows()).toEqual(["collapsed", false, true]);
    expect(mine.sessions(true)).toBeUndefined();
    expect(mine.sessions(false)).toBeUndefined();
    expect(mine.drawers()).toBeUndefined();
    mine.openList(from === "session" ? "sidebar" : "session");
    expect(shows()).toEqual(["collapsed", false, true]);
    expect(mine.closeList()).toBe(from);
    expect(shows()).toEqual(["collapsed", false, false]);
    expect(mine.closeList()).toBeUndefined();
    expect(asked()).toEqual([]);
  }
});

test("the sidebar's width is kept within the page's limits, and what was saved is not", () => {
  const { mine, asked } = layout({ sidebar_width: 1000 });
  expect(mine.width(WIDE)).toBe(1000);
  expect(mine.width(1000 + SESSION_LEAST)).toBe(1000);
  expect(mine.width(999 + SESSION_LEAST)).toBe(999);
  expect(mine.width(SESSION_LEAST)).toBe(SIDEBAR_LEAST);
  expect(layout({ sidebar_width: 1 }).mine.width(WIDE)).toBe(SIDEBAR_LEAST);
  expect(asked()).toEqual([]);
});

test("a drag shows each width and chooses the last, once", () => {
  const { mine, asked } = layout();
  mine.drag(300.4, WIDE);
  expect(mine.width(WIDE)).toBe(300);
  mine.drag(12, WIDE);
  expect(mine.width(WIDE)).toBe(SIDEBAR_LEAST);
  mine.drag(900, 1000);
  expect(mine.width(WIDE)).toBe(1000 - SESSION_LEAST);
  expect(asked()).toEqual([]);
  mine.drop();
  expect(asked()).toEqual([["sidebar_width", 1000 - SESSION_LEAST]]);
  expect(mine.width(WIDE)).toBe(1000 - SESSION_LEAST);
});

test("a drag that chose nothing leaves the width to the next choice", () => {
  const { mine, asked, told } = layout();
  // A press on the edge without a move.
  mine.drop();
  mine.drag(300, WIDE);
  mine.cancel();
  expect(mine.width(WIDE)).toBe(250);
  mine.drop();
  expect(asked()).toEqual([]);
  mine.drag(300, WIDE);
  mine.drop();
  told({ sidebar_width: 400 });
  // Its own choice is under way still, and is no drag any more.
  expect(mine.width(WIDE)).toBe(300);
  mine.widen(16, WIDE);
  expect(mine.width(WIDE)).toBe(316);
});

test("the keys move the edge from where it is drawn, and only that of an expanded sidebar", () => {
  const { mine, asked } = layout({ sidebar_width: 1000 });
  mine.widen(-16, 1000);
  expect(asked()).toEqual([["sidebar_width", 1000 - SESSION_LEAST - 16]]);
  mine.widen(16, WIDE);
  expect(asked()).toEqual([["sidebar_width", 1000 - SESSION_LEAST]]);
  mine.widen(16, 1000);
  expect(asked()).toEqual([]);
  for (const sidebar of ["collapsed", "closed"] as const) {
    const other = layout({ sidebar });
    other.mine.widen(16, WIDE);
    expect(other.asked()).toEqual([]);
  }
});
