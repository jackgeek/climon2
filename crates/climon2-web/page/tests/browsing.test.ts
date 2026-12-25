// WUI-05 of the web monitor acceptance documents in the page's logic: which
// row of the large sessions list is highlighted while the user searches and
// moves, and while the list changes under them (sessions-drawer.md, "Search"
// and "Live updates").
import { expect, test } from "bun:test";
import { Browsing, beside, heir, step, stepped } from "../src/browsing";
import { row } from "./row";

/** Rows in the monitor's order, each titled as its session is named. */
const rows = (...sessions: string[]) => sessions.map((title) => row(title, { title }));

/** A list of `sessions` that was just opened. */
function opened(selected: string | null, ...sessions: string[]) {
  const browsing = new Browsing();
  browsing.open(rows(...sessions), selected);
  return browsing;
}

test("it opens on the selected session, or on the first row", () => {
  expect(opened("b", "a", "b").highlighted).toBe("b");
  expect(opened(null, "a", "b").highlighted).toBe("a");
  // The selected session is not listed.
  expect(opened("x", "a", "b").highlighted).toBe("a");
  // The list arrives later: its first row is the first that can be chosen.
  const browsing = opened("b");
  expect(browsing.highlighted).toBeNull();
  browsing.told(rows("a", "b"));
  expect(browsing.highlighted).toBe("a");
});

test("a search lists the rows it finds in their order, and keeps a highlight that it finds", () => {
  const browsing = opened("bar", "foo", "bar", "baz");
  browsing.search("ba");
  expect(browsing.listed.map(({ session }) => session)).toEqual(["bar", "baz"]);
  expect(browsing.highlighted).toBe("bar");
  browsing.search("baz");
  expect(browsing.highlighted).toBe("baz");
  browsing.search("ba");
  expect(browsing.highlighted).toBe("baz");
  browsing.search("");
  expect(browsing.listed).toHaveLength(3);
  expect(browsing.highlighted).toBe("baz");
});

test("the first row that comes to match a search without a match is highlighted", () => {
  const browsing = opened("foo", "foo", "bar");
  browsing.search("zz");
  expect(browsing.listed).toEqual([]);
  expect(browsing.highlighted).toBeNull();
  browsing.told(rows("foo", "zza", "zzb"));
  expect(browsing.highlighted).toBe("zza");
});

test("the highlight stays on its session when rows move", () => {
  const browsing = opened("b", "a", "b", "c");
  browsing.told(rows("b", "c", "a"));
  expect(browsing.highlighted).toBe("b");
});

test("no neighbour takes the place of a highlighted row that is gone, until the user moves", () => {
  const browsing = opened("b", "a", "b", "c");
  browsing.told(rows("a", "c"));
  expect(browsing.highlighted).toBeNull();
  // It does not take the highlight back either.
  browsing.told(rows("a", "b", "c"));
  expect(browsing.highlighted).toBeNull();
  browsing.move(1);
  expect(browsing.highlighted).toBe("a");
  // Then it is as before: gone again, nothing takes its place.
  browsing.told(rows("b", "c"));
  expect(browsing.highlighted).toBeNull();
  browsing.told(rows("b", "c"));
  expect(browsing.highlighted).toBeNull();
  // A new search is a new start, and so is a list that is opened again.
  browsing.search("c");
  expect(browsing.highlighted).toBe("c");
  browsing.told([]);
  browsing.open([], null);
  expect(browsing.highlighted).toBeNull();
  browsing.told(rows("a", "c"));
  expect(browsing.highlighted).toBe("a");
  browsing.search("c");
  browsing.open(rows("a", "c"), null);
  expect(browsing.listed).toHaveLength(2);
});

test("#2211: a row that the user deleted leaves its place to the row that is there now, else to the one before it", () => {
  expect(heir(["a", "b", "c"], ["a", "c"], "b")).toBe("c");
  expect(heir(["a", "b", "c"], ["b", "c"], "a")).toBe("b");
  expect(heir(["a", "b", "c"], ["a", "b"], "c")).toBe("b");
  expect(heir(["a", "b", "c", "d"], ["a", "b", "c"], "d")).toBe("c");
  // The place counts, whatever else changed.
  expect(heir(["a", "b", "c"], ["c", "x", "a"], "b")).toBe("x");
  expect(heir(["a"], [], "a")).toBeNull();
});

test("#2211: the neighbour of a session that the user deleted is highlighted, of those that the search finds", () => {
  const deleted = (browsing: Browsing, session: string, ...left: string[]) => {
    browsing.told(rows(...left), new Set([session]));
    return browsing.highlighted;
  };
  expect(deleted(opened("b", "a", "b", "c"), "b", "a", "c")).toBe("c");
  expect(deleted(opened("c", "a", "b", "c"), "c", "a", "b")).toBe("b");
  // The highlight is on another row, and stays there.
  expect(deleted(opened("a", "a", "b", "c"), "b", "a", "c")).toBe("a");
  // Another session than the one that was deleted went.
  expect(deleted(opened("b", "a", "b", "c"), "x", "a", "c")).toBeNull();
  const browsing = opened("ba", "ba", "foo", "bb");
  browsing.search("b");
  expect(deleted(browsing, "ba", "foo", "bb")).toBe("bb");
  // With none left the list is as one that opens with none.
  expect(deleted(browsing, "bb", "foo")).toBeNull();
  browsing.told(rows("foo", "bz"));
  expect(browsing.highlighted).toBe("bz");
});

test("a highlighted row that the search finds no more is gone too", () => {
  const browsing = opened("a", "a", "b");
  browsing.search("idle");
  browsing.told([row("a", { title: "a", status: "Running" }), ...rows("b")]);
  expect(browsing.listed.map(({ session }) => session)).toEqual(["b"]);
  expect(browsing.highlighted).toBeNull();
});

test("a row that the user points at is highlighted, if it is listed", () => {
  const browsing = opened("a", "a", "b");
  browsing.point("b");
  expect(browsing.highlighted).toBe("b");
  browsing.point("x");
  expect(browsing.highlighted).toBe("b");
});

test("a list that is closed holds nothing", () => {
  const browsing = opened("b", "a", "b");
  browsing.search("b");
  browsing.close();
  expect(browsing).toEqual(new Browsing());
  expect(browsing.listed).toEqual([]);
  expect(browsing.highlighted).toBeNull();
});

test("the highlight moves by rows and stops at both ends", () => {
  const five = rows("a", "b", "c", "d", "e");
  expect(stepped(five, "b", 1)).toBe("c");
  expect(stepped(five, "b", -1)).toBe("a");
  expect(stepped(five, "a", -1)).toBe("a");
  expect(stepped(five, "d", 3)).toBe("e");
  expect(stepped(five, "d", -Infinity)).toBe("a");
  expect(stepped(five, "a", Infinity)).toBe("e");
  // With none highlighted, any move goes to the first.
  for (const by of [1, -1, 3, Infinity]) {
    expect(stepped(five, null, by)).toBe("a");
    expect(stepped(five, "x", by)).toBe("a");
    expect(stepped([], "a", by)).toBeNull();
  }
});

test("the arrows move a row and the page keys a page, without a modifier", () => {
  const press = { key: "ArrowUp", ctrlKey: false, altKey: false, metaKey: false, shiftKey: false };
  const by = (key: string) => step({ ...press, key }, 7);
  const toEnds = (key: string) => step({ ...press, key }, 7, true);
  expect(["ArrowUp", "ArrowDown", "PageUp", "PageDown"].map(by)).toEqual([-1, 1, -7, 7]);
  expect(["Home", "ArrowLeft", "Enter", "a", "constructor"].map(by)).toEqual(Array(5).fill(undefined));
  // Home and End are the search field's, and a list's that has none.
  expect(["Home", "End", "PageUp", "a"].map(toEnds)).toEqual([-Infinity, Infinity, -7, undefined]);
  expect(by("End")).toBeUndefined();
  for (const held of ["ctrlKey", "altKey", "metaKey", "shiftKey"]) {
    expect(step({ ...press, [held]: true }, 7, true)).toBeUndefined();
  }
});

test("the session beside the selected one, round both ends, and never the same one", () => {
  const listed = rows("a", "b", "c");
  const around = (at: string | null, of = listed) => [beside(of, at, 1), beside(of, at, -1)];
  expect(around("a")).toEqual(["b", "c"]);
  expect(around("b")).toEqual(["c", "a"]);
  expect(around("c")).toEqual(["a", "b"]);
  // With none selected, or one that is gone: the first, and the last.
  expect(around(null)).toEqual(["a", "c"]);
  expect(around("gone")).toEqual(["a", "c"]);
  expect(around("a", rows("a"))).toEqual([null, null]);
  expect(around(null, [])).toEqual([null, null]);
});
