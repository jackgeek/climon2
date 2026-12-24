// WUI-01, WUI-02 and WUI-04 of the web monitor acceptance documents in the
// page's logic: which parts each layout shows, what each command does to
// them, and where the keyboard goes.
import { expect, test } from "bun:test";
import { Layout, SESSION_LEAST, SIDEBAR_LEAST } from "../src/layout";
import type { Preferences } from "../src/messages";
import { type Panel, Panels } from "../src/panels";
import { Spot } from "../src/spot";
import { choices, preferences } from "./preferences";

/** A page wide enough for any sidebar here. */
const WIDE = 4000;

/** Something that has the keyboard: a button, or one that is `gone` by the time a panel closes. */
function spot(gone = false): Spot {
  const matches = (selector: string) => selector.includes("button");
  return new Spot({ matches, getClientRects: () => ({ length: gone ? 0 : 1 }), focus() {} });
}

/** The layout of a user who chose `chosen`: the wide one, by a mouse, unless said otherwise. */
function layout(chosen: Partial<Preferences> = {}, wide = true, touch = false) {
  const { choices: made, asked } = choices(chosen);
  const mine = new Layout(made);
  mine.arranged(wide, touch);
  return {
    mine,
    asked,
    /** What shows: the sidebar, whether every drawer is hidden, and whether a panel is open. */
    shows: () => [mine.sidebar, mine.hidden, mine.panel !== undefined],
    /** The web monitor tells that the preferences are `now`, by another web view's choice. */
    told(now: Partial<Preferences>) {
      made.tells(preferences(now));
      mine.told();
    },
  };
}

test("until the page says otherwise the layout is the wide one, without a key row", () => {
  const { shown, home } = new Layout(choices().choices);
  expect([shown.header, shown.strip, shown.keyRow, home]).toEqual([true, false, false, "session"]);
});

test("Open sessions drawer opens it, moves the keyboard in, and closes it", () => {
  const { mine, shows, asked } = layout({ sidebar: "closed" });
  expect(mine.sessions(false, spot())).toBe("sidebar");
  expect(shows()).toEqual(["expanded", false, false]);
  expect(mine.sessions(false, spot())).toBe("sidebar");
  expect(shows()).toEqual(["expanded", false, false]);
  expect(mine.sessions(true, spot())).toBe("session");
  expect(shows()).toEqual(["closed", false, false]);
  expect(asked()).toEqual([
    ["sidebar", "expanded"],
    ["sidebar", "closed"],
  ]);
});

test("a sidebar that is opened again is as it was before it closed", () => {
  // Closed here, collapsed when the page was opened.
  const here = layout({ sidebar: "collapsed" });
  here.mine.sessions(true, spot());
  here.mine.sessions(false, spot());
  expect(here.shows()).toEqual(["collapsed", false, false]);
  // Collapsed here, and closed here.
  const both = layout();
  both.mine.collapse();
  both.mine.sessions(true, spot());
  both.mine.sessions(false, spot());
  expect(both.shows()).toEqual(["collapsed", false, false]);
  // Collapsed here, and closed in another web view.
  const there = layout();
  there.mine.collapse();
  there.told({ sidebar: "closed" });
  there.mine.sessions(false, spot());
  // The choice to collapse is still under way, so it holds over the other.
  expect(there.shows()).toEqual(["collapsed", false, false]);
  // Collapsed and closed in another web view.
  const other = layout();
  other.told({ sidebar: "collapsed" });
  other.told({ sidebar: "closed" });
  expect(other.shows()).toEqual(["closed", false, false]);
  other.mine.sessions(false, spot());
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
      expect(mine.sessions(within, spot())).toBe("sidebar");
      expect(shows()).toEqual([after, false, false]);
    }
  }
});

test("a panel closes to what had the keyboard, and no other command acts under it", () => {
  const { mine, shows, asked } = layout({ sidebar: "collapsed" });
  const before = spot();
  expect(mine.open("sessions", before)).toBe("panel");
  expect(mine.panel).toBe("sessions");
  expect(shows()).toEqual(["collapsed", false, true]);
  expect(mine.sessions(true, spot())).toBeUndefined();
  expect(mine.sessions(false, spot())).toBeUndefined();
  expect(mine.drawers()).toBeUndefined();
  expect(mine.open("sessions", spot())).toBe("panel");
  expect(shows()).toEqual(["collapsed", false, true]);
  expect(mine.close()).toBe(before);
  expect(shows()).toEqual(["collapsed", false, false]);
  expect(mine.close()).toBeUndefined();
  expect(asked()).toEqual([]);
});

test("the keyboard goes to the session where what had it is gone, and to rest on a touch device", () => {
  for (const touch of [false, true]) {
    for (const wide of [false, true]) {
      const { mine } = layout({}, wide, touch);
      mine.open("sessions", spot(true));
      expect(mine.close()).toBe(touch ? "rest" : "session");
      expect(mine.home).toBe(touch ? "rest" : "session");
      const before = spot();
      mine.open("sessions", before);
      expect(mine.close()).toBe(before);
    }
  }
});

test("a panel over another gives the keyboard back to that one, in it if what had it is gone", () => {
  const mine = new Layout(choices().choices, new Panels<Panel, Spot>([["sessions", "commands"], ["keys"]]));
  const [beside, within] = [spot(), spot()];
  mine.open("sessions", beside);
  mine.open("keys", within);
  expect(mine.panels.open).toEqual(["sessions", "keys"]);
  expect(mine.close()).toBe(within);
  mine.open("keys", spot(true));
  expect(mine.close()).toBe("panel");
  expect(mine.panel).toBe("sessions");
  expect(mine.close()).toBe(beside);
});

test("WUI-08: a confirmation lies over the panel it was asked for in, and closes alone", () => {
  for (const [panel, touch] of [["sessions", false], ["paired-browsers", true]] as const) {
    const { mine } = layout({}, !touch, touch);
    const [beside, within] = [spot(), spot()];
    mine.open(panel, beside);
    expect(mine.open("delete", within)).toBe("panel");
    expect(mine.panels.open).toEqual([panel, "delete"]);
    expect(mine.close()).toBe(within);
    expect(mine.panel).toBe(panel);
    expect(mine.close()).toBe(beside);
    // From the sidebar there is no panel under it.
    mine.open("delete", beside);
    expect(mine.panels.open).toEqual(["delete"]);
    expect(mine.close()).toBe(beside);
  }
});

test("the pairing's dialog opens over Settings, which is there again when it closes", () => {
  const { mine } = layout();
  const [beside, within] = [spot(), spot()];
  mine.open("paired-browsers", beside);
  expect(mine.open("pair", within)).toBe("panel");
  expect(mine.panels.open).toEqual(["paired-browsers", "pair"]);
  expect(mine.panels.has("pair")).toBe(true);
  expect(mine.close()).toBe(within);
  expect(mine.panels.open).toEqual(["paired-browsers"]);
  expect(mine.panels.has("pair")).toBe(false);
  expect(mine.close()).toBe(beside);
});

test("the panels of one sheet are its tabs", () => {
  const { mine } = layout({}, false);
  mine.open("sessions", spot());
  for (const panel of ["commands", "keys", "sessions"] as const) {
    expect(mine.open(panel, spot())).toBe("panel");
    expect(mine.panel).toBe(panel);
  }
  mine.close();
  expect(mine.panel).toBeUndefined();
});

test("a session that is chosen gets the keyboard, but not from a panel on a touch device", () => {
  for (const touch of [false, true]) {
    const { mine } = layout({}, true, touch);
    expect(mine.chose()).toBe("session");
    mine.open("sessions", spot());
    expect(mine.chose()).toBe(touch ? "rest" : "session");
    expect(mine.panel).toBeUndefined();
  }
});

const PARTS = ["sidebar", "header", "wayBack", "strip", "keyRow"] as const;

test("each layout has its parts, and touch alone adds the key row", () => {
  const parts = (chosen: Partial<Preferences>, wide: boolean, touch: boolean) => {
    const { shown } = layout(chosen, wide, touch).mine;
    return PARTS.filter((part) => shown[part]);
  };
  expect(parts({}, true, false)).toEqual(["sidebar", "header"]);
  expect(parts({}, true, true)).toEqual(["sidebar", "header", "keyRow"]);
  expect(parts({ sidebar: "collapsed" }, true, false)).toEqual(["sidebar", "header"]);
  expect(parts({ sidebar: "closed" }, true, false)).toEqual(["header"]);
  expect(parts({ drawers_hidden: true }, true, false)).toEqual(["wayBack"]);
  expect(parts({ drawers_hidden: true }, true, true)).toEqual(["wayBack", "keyRow"]);
  // Nothing that was saved of the wide layout has a part in the other.
  for (const chosen of [{}, { sidebar: "closed" }, { drawers_hidden: true }] as const) {
    expect(parts(chosen, false, false)).toEqual(["strip"]);
    expect(parts(chosen, false, true)).toEqual(["strip", "keyRow"]);
  }
});

test("crossing the threshold keeps the panel and chooses nothing", () => {
  const { mine, asked } = layout({ sidebar: "collapsed" });
  mine.open("sessions", spot());
  mine.arranged(false, false);
  expect(mine.panel).toBe("sessions");
  mine.arranged(true, true);
  expect(mine.panel).toBe("sessions");
  expect(mine.sidebar).toBe("collapsed");
  expect(asked()).toEqual([]);
});

test("in the phone layout both sessions commands open the one list, and the drawers stay as they are", () => {
  const { mine, asked } = layout({ sidebar: "closed", drawers_hidden: true }, false);
  expect(mine.drawers()).toBeUndefined();
  expect(mine.sessions(false, spot())).toBe("panel");
  expect(mine.panel).toBe("sessions");
  expect(mine.sessions(false, spot())).toBeUndefined();
  expect(mine.panel).toBe("sessions");
  expect(mine.close()).toBeInstanceOf(Spot);
  expect(asked()).toEqual([]);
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

test("WSEL-03: a page that opens with no session has the sessions list open, unless the sidebar shows it", () => {
  for (const [chosen, wide, opens] of [
    [{}, true, false],
    [{ sidebar: "collapsed" }, true, false],
    [{ sidebar: "closed" }, true, true],
    [{ drawers_hidden: true }, true, true],
    [{}, false, true],
  ] as const) {
    const { mine, asked } = layout(chosen, wide);
    expect(mine.begins(spot(true))).toBe(opens ? "panel" : undefined);
    expect(mine.panel).toBe(opens ? "sessions" : undefined);
    expect(asked()).toEqual([]);
  }
});

test("WSEL-03: the list that a page opened with goes once a session is shown, and one the user opened stays", () => {
  const { mine } = layout({}, false);
  mine.begins(spot(true));
  expect(mine.arrived(false)).toBe("session");
  expect(mine.panel).toBeUndefined();
  expect(mine.arrived(false)).toBeUndefined();

  // The user opened it: after they closed the first one, or on another tab.
  mine.sessions(false, spot(true));
  expect(mine.arrived(false)).toBeUndefined();
  expect(mine.panel).toBe("sessions");
  mine.close();
  mine.begins(spot(true));
  mine.close();
  mine.sessions(false, spot(true));
  expect(mine.arrived(false)).toBeUndefined();
  mine.close();
  mine.begins(spot(true));
  mine.chose();
  mine.sessions(false, spot(true));
  expect(mine.arrived(false)).toBeUndefined();
  mine.close();
  mine.begins(spot(true));
  mine.open("keys", spot(true));
  expect(mine.arrived(false)).toBeUndefined();
  expect(mine.panel).toBe("keys");
});

test("WSEL-03: the first session that a page has gets a keyboard that nothing has, but not on a touch device", () => {
  const { mine } = layout();
  expect(mine.arrived(true)).toBe("session");
  expect(mine.arrived(true)).toBeUndefined();
  expect(layout().mine.arrived(false)).toBeUndefined();
  expect(layout({}, true, true).mine.arrived(true)).toBeUndefined();
  const phone = layout({}, false, true).mine;
  phone.begins(spot(true));
  expect(phone.arrived(true)).toBe("rest");
});

test("WSEL-03: the keyboard goes to the session from the list a page opened with, also when a sidebar shows by then", () => {
  const { mine } = layout({}, false);
  mine.begins(spot(true));
  mine.arranged(true, false);
  expect(mine.shown.sidebar).toBe(true);
  expect(mine.arrived(false)).toBe("session");
});

test("WUI-13: each layout has a size of its own for the session's text", () => {
  const { mine, asked } = layout({ font_size_wide: 20, font_size_phone: 10 });
  expect(mine.fontSize).toBe(20);
  mine.enlarge(1);
  expect(mine.fontSize).toBe(21);
  mine.arranged(false, false);
  expect(mine.fontSize).toBe(10);
  mine.enlarge(-1);
  mine.enlarge(-1);
  expect(mine.fontSize).toBe(8);
  mine.arranged(true, false);
  expect(mine.fontSize).toBe(21);
  expect(asked()).toEqual([
    ["font_size_wide", 21],
    ["font_size_phone", 9],
    ["font_size_phone", 8],
  ]);
});

test("WUI-13: the size ends at 8 and at 40 pixels, and nothing more is asked there", () => {
  for (const [near, by, end] of [
    [9, -1, 8],
    [39, 1, 40],
  ] as const) {
    const { mine, asked } = layout({ font_size_wide: near });
    expect([mine.enlarges(by), mine.enlarges(by === 1 ? -1 : 1)]).toEqual([true, true]);
    mine.enlarge(by);
    expect([mine.enlarges(by), mine.enlarges(by === 1 ? -1 : 1)]).toEqual([false, true]);
    mine.enlarge(by);
    expect(mine.fontSize).toBe(end);
    expect(asked()).toEqual([["font_size_wide", end]]);
  }
});
