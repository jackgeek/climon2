// Which panels are open, how they share a sheet, and how a row of tabs is
// walked by the keyboard.
import { expect, test } from "bun:test";
import { ALL, cleared, Panels, SHEETS, turned } from "../src/panels";

/** Panels of a page whose first sheet has three tabs. */
function panels() {
  return new Panels<string, string>([["a", "b", "c"], ["d"], ["e"]]);
}

test("the panels of the page are the tabs of two sheets, in their order", () => {
  expect(SHEETS).toEqual([
    ["sessions", "commands", "keys"],
    ["this-browser", "notifications", "key-row", "paired-browsers", "passkeys"],
  ]);
});

test("WUI-08: the composer, the copy panel, the annotations sheet, the links dialog and each confirmation have a sheet of their own, beside those of tabs, and the pairing of another browser one over all", () => {
  expect(ALL).toEqual([...SHEETS, ["compose"], ["copy"], ["annotations"], ["delete"], ["rebind"], ["links"], ["forget"], ["pair"]]);
});

test("a panel opens and closes, and gives back where the keyboard was", () => {
  const mine = panels();
  expect(mine.top).toBeUndefined();
  expect(mine.close()).toBeUndefined();
  mine.show("a", "sidebar");
  expect(mine.top).toBe("a");
  expect(mine.close()).toBe("sidebar");
  expect(mine.top).toBeUndefined();
  expect(mine.close()).toBeUndefined();
});

test("the tabs of a sheet take each other's place, and close together", () => {
  const mine = panels();
  mine.show("a", "sidebar");
  mine.show("c", "session");
  expect(mine.top).toBe("c");
  mine.show("c", "session");
  // The keyboard goes back to where it was before the sheet, not the tab.
  expect(mine.close()).toBe("sidebar");
  expect(mine.top).toBeUndefined();
});

test("a panel of another sheet lies over the first, and closes to it", () => {
  const mine = panels();
  mine.show("b", "session");
  mine.show("d", "sidebar");
  mine.show("e", "session");
  expect(mine.top).toBe("e");
  expect(mine.close()).toBe("session");
  expect(mine.top).toBe("d");
  expect(mine.close()).toBe("sidebar");
  expect(mine.top).toBe("b");
  // A tab of a sheet that others lie over closes those.
  mine.show("d", "session");
  mine.show("a", "session");
  expect(mine.top).toBe("a");
  mine.close();
  expect(mine.top).toBeUndefined();
});

test("the open panels are told from the lowest to the top one, and the sheet of the top one", () => {
  const mine = panels();
  expect([mine.open, mine.sheet]).toEqual([[], undefined]);
  mine.show("b", "session");
  const sheet = mine.sheet;
  expect([mine.open, sheet]).toEqual([["b"], ["a", "b", "c"]]);
  mine.show("e", "session");
  mine.show("d", "session");
  expect([mine.open, mine.sheet]).toEqual([["b", "e", "d"], ["d"]]);
  mine.show("c", "session");
  expect(mine.open).toEqual(["c"]);
  expect(mine.sheet).toBe(sheet);
});

test("a sheet is open whichever of its tabs shows, and also under another", () => {
  const mine = panels();
  const open = () => ["a", "b", "c", "d", "e"].filter((panel) => mine.has(panel));
  expect(open()).toEqual([]);
  mine.show("b", "session");
  expect(open()).toEqual(["a", "b", "c"]);
  mine.show("d", "session");
  expect(open()).toEqual(["a", "b", "c", "d"]);
  mine.close();
  mine.close();
  mine.show("e", "session");
  expect(open()).toEqual(["e"]);
});

test("the arrow keys walk the tabs round, and Home and End go to an end", () => {
  const tabs = ["a", "b", "c"];
  const from = (at: string) =>
    ["ArrowLeft", "ArrowRight", "Home", "End"].map((key) => turned(tabs, at, key));
  expect(from("a")).toEqual(["c", "b", "a", "c"]);
  expect(from("b")).toEqual(["a", "c", "a", "c"]);
  expect(from("c")).toEqual(["b", "a", "a", "c"]);
  for (const key of ["ArrowDown", "ArrowUp", "Enter", "x"]) {
    expect(turned(tabs, "b", key)).toBeUndefined();
  }
});

test("a sheet closes wherever it lies, and those over and under it stay as they are", () => {
  const mine = panels();
  mine.drops("a");
  expect(mine.open).toEqual([]);
  mine.show("b", "session");
  mine.show("d", "sidebar");
  mine.show("e", "button");
  mine.drops("d");
  expect(mine.open).toEqual(["b", "e"]);
  mine.drops("d");
  expect(mine.open).toEqual(["b", "e"]);
  expect(mine.close()).toBe("button");
  mine.show("d", "sidebar");
  mine.drops("b");
  expect(mine.open).toEqual(["d"]);
  mine.drops("d");
  expect([mine.open, mine.close()]).toEqual([[], undefined]);
});

test("making room closes the annotations and every panel but the dialog of a pairing, whatever a panel waits for", () => {
  const room = (open: string[]) => {
    const log: string[] = [];
    const layout = {
      get panel() {
        return open.at(-1);
      },
      close: () => void log.push(`close ${open.pop()}`),
    };
    const closed = cleared(layout, { leaves: () => void log.push("annotations") });
    return { closed, log, open };
  };
  expect(room(["sessions", "links", "forget"])).toEqual({ closed: true, log: ["annotations", "close forget", "close links", "close sessions"], open: [] });
  expect(room(["links", "pair"])).toEqual({ closed: false, log: ["annotations"], open: ["links", "pair"] });
  expect(room([])).toEqual({ closed: false, log: ["annotations"], open: [] });
});
