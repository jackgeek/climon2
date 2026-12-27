// WUI-12 of the web monitor acceptance documents, in the page's logic: what
// each way of editing makes of the key row. Each expectation is written from
// that row, from resolution #1139, items 49 to 52, and from resolution
// #1142, items 32 to 35.
import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { DEFAULT_ROW, OUTSIDE, RowEditing, SLIP } from "../src/row-editing";

const [ALT, SETTINGS] = ["Alt", "web.settings"];
const SMALL = [ALT, "Esc", "Tab", "Ctrl", SETTINGS];

/** An editor of `row`, and the rows that it saved. */
function editor(row: readonly string[] = SMALL) {
  const saved: string[][] = [];
  const editing = new RowEditing((name) => `<${name}>`, (row) => saved.push(row));
  editing.told(row);
  /** Drags `name` over each of `over`, and holds it there. */
  const drags = (name: string, ...over: Parameters<RowEditing["holds"]>[0][]) => {
    editing.touches(1, name, 0, 0);
    expect(editing.drags(1, SLIP, 0)).toBe(true);
    over.forEach((one) => editing.holds(one));
  };
  return { editing, saved, drags };
}

test("the names are those of the registry of web view preferences, and Paste is none", () => {
  const names = JSON.parse(readFileSync(`${import.meta.dir}/key-row-names.json`, "utf8"));
  expect({ default: DEFAULT_ROW, outside: OUTSIDE }).toEqual(names);
  expect([...DEFAULT_ROW, ...OUTSIDE].filter((name) => /paste/i.test(name))).toEqual([]);
});

test("an editor that was told of no row yet has nothing to edit", () => {
  const editing = new RowEditing(String, () => {});
  expect([editing.row, editing.says, editing.dragged]).toEqual([[], "", undefined]);
  editing.lifts(1);
  editing.cancels(1);
  editing.holds("row");
  expect(editing.row).toEqual([]);
});

test("what is not in the row waits outside it, each key in one place", () => {
  expect(editor(DEFAULT_ROW).editing.spare).toEqual([...OUTSIDE]);
  const { editing } = editor([SETTINGS, "F5", ALT]);
  expect(editing.row).toEqual([SETTINGS, "F5", ALT]);
  expect(editing.spare).toEqual([
    ...OUTSIDE.filter((name) => name !== "F5"),
    ...DEFAULT_ROW.filter((name) => name !== ALT && name !== SETTINGS),
  ]);
});

test("a picked key takes the place of the one that is tapped next, either way", () => {
  for (const [pick, to, row] of [
    ["Esc", "Ctrl", [ALT, "Tab", "Ctrl", "Esc", SETTINGS]],
    ["Ctrl", "Esc", [ALT, "Ctrl", "Esc", "Tab", SETTINGS]],
    ["F5", "Tab", [ALT, "Esc", "F5", "Tab", "Ctrl", SETTINGS]],
    [ALT, SETTINGS, ["Esc", "Tab", "Ctrl", SETTINGS, ALT]],
    [SETTINGS, ALT, [SETTINGS, ALT, "Esc", "Tab", "Ctrl"]],
  ] as const) {
    const { editing, saved } = editor();
    editing.taps(pick, true);
    expect(editing.picked).toBe(pick);
    expect(saved).toEqual([]);
    editing.taps(to, true);
    expect(saved).toEqual([[...row]]);
    expect(editing.row).toEqual(row);
    expect(editing.picked).toBeUndefined();
    expect(editing.says).toBe(`<${pick}> is ${row.indexOf(pick as never) + 1} of ${row.length} in the row.`);
  }
});

test("a key is picked with words that say where it is, and tapped again it is not picked", () => {
  const { editing, saved } = editor();
  expect(editing.says).toBe("");
  for (const [name, says] of [
    ["Tab", "<Tab> is picked. It is 3 of 5 in the row."],
    ["F5", "<F5> is picked. It is not in the row."],
    [ALT, `<${ALT}> is picked. It is 1 of 5 in the row.`],
    [SETTINGS, `<${SETTINGS}> is picked. It is 5 of 5 in the row, and can move but not leave.`],
  ]) {
    editing.taps(name, false);
    expect([editing.picked, editing.says]).toEqual([name, says]);
    editing.taps(name, false);
    expect([editing.picked, editing.says]).toEqual([undefined, ""]);
  }
  // Another key outside the row is picked in place of the first.
  editing.taps("Tab", true);
  editing.taps("F5", true);
  expect(editing.picked).toBe("F5");
  expect(saved).toEqual([]);
});

test("the buttons move the picked key one place, up to either end", () => {
  const { editing, saved } = editor();
  editing.moves("right");
  editing.moves("left");
  expect(saved).toEqual([]);
  editing.taps("Tab", true);
  editing.moves("left");
  expect(editing.says).toBe("<Tab> is 2 of 5 in the row.");
  editing.moves("left");
  expect(editing.can).toMatchObject({ left: false, right: true });
  editing.moves("left");
  expect(saved).toEqual([
    [ALT, "Tab", "Esc", "Ctrl", SETTINGS],
    ["Tab", ALT, "Esc", "Ctrl", SETTINGS],
  ]);
  for (let time = 0; time < 5; time += 1) {
    editing.moves("right");
  }
  expect(saved.length).toBe(6);
  expect(editing.row).toEqual([ALT, "Esc", "Ctrl", SETTINGS, "Tab"]);
  expect(editing.can).toMatchObject({ left: true, right: false });
  expect(editing.picked).toBe("Tab");
});

test("a button takes the picked key out, and adds one before Settings if that is the last", () => {
  const { editing, saved } = editor();
  editing.turns();
  expect(editing.adds).toBe(false);
  editing.taps("Esc", true);
  expect(editing.adds).toBe(false);
  editing.turns();
  expect(saved).toEqual([[ALT, "Tab", "Ctrl", SETTINGS]]);
  expect([editing.picked, editing.says]).toEqual([undefined, "<Esc> is out of the row."]);
  editing.taps("F5", true);
  expect(editing.adds).toBe(true);
  editing.turns();
  expect(saved.at(-1)).toEqual([ALT, "Tab", "Ctrl", "F5", SETTINGS]);
  // It stays picked, to be moved.
  expect([editing.picked, editing.says]).toEqual(["F5", "<F5> is 4 of 5 in the row."]);
  const other = editor([SETTINGS, ALT]);
  other.editing.taps("F5", true);
  other.editing.turns();
  expect(other.saved).toEqual([[SETTINGS, ALT, "F5"]]);
});

test("Settings leaves by no button and by no drag, and every other name does", () => {
  const { editing, saved, drags } = editor();
  editing.taps(SETTINGS, true);
  expect(editing.can.turn).toBe(false);
  editing.turns();
  // It goes back to where it was, whatever it was held over on the way.
  drags(SETTINGS, { key: "Tab" }, "spare");
  expect(editing.row).toEqual(SMALL);
  editing.lifts(1);
  expect(saved).toEqual([]);
  for (const name of [...DEFAULT_ROW, ...OUTSIDE].filter((name) => name !== SETTINGS)) {
    const other = editor([name, SETTINGS]);
    other.editing.taps(name, true);
    other.editing.turns();
    expect(other.saved).toEqual([[SETTINGS]]);
  }
});

test("the default row comes back, and only where the row is another", () => {
  const { editing, saved } = editor();
  editing.taps("Esc", true);
  expect(editing.can).toEqual({ left: true, right: true, turn: true, reset: true });
  editing.resets();
  expect(saved).toEqual([[...DEFAULT_ROW]]);
  expect([editing.picked, editing.says]).toEqual([undefined, "The key row is the default one."]);
  expect(editing.can).toEqual({ left: false, right: false, turn: false, reset: false });
  editing.resets();
  expect(saved.length).toBe(1);
});

test("a dragged key is where it is held, and is saved once it is let go", () => {
  for (const [name, over, row] of [
    ["Esc", [{ key: "Tab" }, { key: "Ctrl" }], [ALT, "Tab", "Ctrl", "Esc", SETTINGS]],
    ["Ctrl", [{ key: "Esc" }, "row"], [ALT, "Ctrl", "Esc", "Tab", SETTINGS]],
    ["F5", [{ key: "Tab" }], [ALT, "Esc", "F5", "Tab", "Ctrl", SETTINGS]],
    ["F5", ["row"], [ALT, "Esc", "Tab", "Ctrl", "F5", SETTINGS]],
    ["Tab", ["spare"], [ALT, "Esc", "Ctrl", SETTINGS]],
  ] as const) {
    const { editing, saved, drags } = editor();
    drags(name, ...over);
    expect(editing.row).toEqual(row);
    expect(editing.spare.includes(name)).toBe(!(row as readonly string[]).includes(name));
    expect(editing.dragged).toBe(name);
    expect(saved).toEqual([]);
    editing.lifts(1);
    expect(saved).toEqual([[...row]]);
    expect(editing.dragged).toBeUndefined();
    const at = (row as readonly string[]).indexOf(name) + 1;
    expect(editing.says).toBe(at ? `<${name}> is ${at} of ${row.length} in the row.` : `<${name}> is out of the row.`);
  }
});

test("a key that is dragged and brought back is no change", () => {
  const { editing, saved, drags } = editor();
  drags("Esc", "spare", { key: "Tab" });
  editing.lifts(1);
  drags("F5", "row", "spare");
  editing.lifts(1);
  expect(saved).toEqual([]);
  expect(editing.says).toBe("");
});

test("a pointer drags once it went further than a tap may slip, and its click then picks nothing", () => {
  const { editing, saved } = editor();
  editing.taps("Tab", true);
  editing.touches(1, "Esc", 100, 100);
  // Another pointer has no part in it.
  expect(editing.drags(2, 300, 300)).toBe(false);
  expect(editing.drags(1, 105, 106)).toBe(false);
  editing.holds("spare");
  expect([editing.row, editing.picked]).toEqual([SMALL, "Tab"]);
  expect(editing.drags(1, 100, 100 - SLIP)).toBe(true);
  // What was picked is so no more.
  expect([editing.dragged, editing.picked, editing.says]).toEqual(["Esc", undefined, ""]);
  // It is still dragged on its way back.
  expect(editing.drags(1, 100, 100)).toBe(true);
  editing.lifts(2);
  editing.cancels(2);
  expect(editing.dragged).toBe("Esc");
  editing.lifts(1);
  expect(editing.drags(1, 300, 300)).toBe(false);
  editing.taps("Esc", true);
  expect(editing.picked).toBeUndefined();
  // A key press is no pointer's, and the next pointer begins anew.
  editing.taps("Esc", false);
  expect(editing.picked).toBe("Esc");
  editing.touches(1, "F5", 0, 0);
  editing.lifts(1);
  editing.taps("F5", true);
  expect(editing.picked).toBe("F5");
  expect(saved).toEqual([]);
});

test("a drag that the browser takes, or that another press follows, leaves the row as it was", () => {
  const { editing, saved, drags } = editor();
  drags("Esc", "spare");
  editing.cancels(1);
  expect([editing.row, editing.dragged]).toEqual([SMALL, undefined]);
  editing.lifts(1);
  drags("Esc", "spare");
  editing.touches(3, "Tab", 0, 0);
  expect([editing.row, editing.dragged]).toEqual([SMALL, undefined]);
  editing.lifts(3);
  expect(saved).toEqual([]);
});

test("a button that is pressed during a drag ends it", () => {
  const { editing, saved, drags } = editor();
  drags("Esc", "spare");
  editing.resets();
  expect(editing.row).toEqual(DEFAULT_ROW);
  editing.lifts(1);
  expect(saved.length).toBe(1);
});

test("a row that was changed elsewhere ends a drag and what was said, and the same row neither", () => {
  const { editing, saved, drags } = editor();
  editing.taps("Esc", true);
  editing.told([...SMALL]);
  expect(editing.says).not.toBe("");
  editing.told([ALT, "Esc", SETTINGS]);
  expect([editing.picked, editing.says]).toEqual(["Esc", ""]);
  editing.moves("right");
  expect(saved).toEqual([[ALT, SETTINGS, "Esc"]]);
  drags("Esc", "spare");
  editing.told([ALT, SETTINGS, "Esc"]);
  expect(editing.dragged).toBe("Esc");
  editing.told(SMALL);
  expect([editing.row, editing.dragged]).toEqual([SMALL, undefined]);
  editing.lifts(1);
  expect(saved.length).toBe(1);
});

test("nothing is picked, dragged or said once the editor is not shown", () => {
  const { editing, saved, drags } = editor();
  editing.taps("Esc", true);
  editing.leaves();
  expect([editing.picked, editing.says]).toEqual([undefined, ""]);
  drags("Esc", "spare");
  editing.leaves();
  expect([editing.row, editing.dragged]).toEqual([SMALL, undefined]);
  editing.lifts(1);
  expect(saved).toEqual([]);
});
