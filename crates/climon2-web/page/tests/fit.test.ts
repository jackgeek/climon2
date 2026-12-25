import { expect, test } from "bun:test";
import { type Entry, HEADER, type Kind, LEAST, STRIP, fit, need, takes } from "../src/fit";

const GAP = 10;

/** The items of `list` that stay on a row `room` wide, each with its width, where each text is as wide as `natural` says. */
function row(list: Entry[], natural: Partial<Record<Kind, number>>, room: number): [Kind, number][] {
  const needs = list.map((entry) => need(entry, natural[entry.item] ?? 0, room));
  return fit(needs, room, GAP).map((width, at) => [list[at].item, width]);
}

test("WUI-07: the lists that are unset", () => {
  expect(HEADER.map(({ item }) => item)).toEqual(["label", "status", "control", "key_mode", "error", "links"]);
  expect(STRIP.map(({ item }) => item)).toEqual(["label", "status", "control", "links"]);
  // Only what is wrong is cut to the rest, and no width is set.
  const kept = [...HEADER, ...STRIP].filter((entry) => entry.rest || entry.width !== undefined);
  expect(kept).toEqual([{ item: "error", rest: true }]);
});

test("an item with nothing to show takes no room, unless a width is set for it", () => {
  expect(takes({ item: "control" }, "Acquiring")).toBe(true);
  expect(takes({ item: "control" }, "")).toBe(false);
  expect(takes({ item: "control", width: 80 }, "")).toBe(true);
  // These two are not there at all without a relay or a key to name.
  for (const item of ["links", "palette_hint"] as const) {
    expect(takes({ item, width: 80 }, "")).toBe(false);
    expect(takes({ item, width: 80 }, "x")).toBe(true);
  }
});

test("WUI-07: a width is pixels, or a percentage of the row that is rounded down and at least a pixel", () => {
  const full = (width: number | string, room: number) => need({ item: "status", width }, 30, room);
  expect(full(200, 1000)).toEqual({ item: "status", least: 200, full: 200 });
  expect(full("40%", 1000)).toEqual({ item: "status", least: 400, full: 400 });
  expect(full("33%", 101).full).toBe(33);
  expect(full("100%", 77).full).toBe(77);
  expect(full("1%", 50).full).toBe(1);
  // A label and an error with a width are not cut any further.
  expect(need({ item: "label", width: 200 }, 900, 1000).least).toBe(200);
  expect(need({ item: "error", width: 200, rest: true }, 900, 1000).least).toBe(200);
});

const NATURAL = { label: 300, status: 80, control: 90, key_mode: 50 };
const PLAIN: Entry[] = [{ item: "label" }, { item: "status" }, { item: "control" }, { item: "key_mode" }];

test("WUI-07: the label is cut first, and then items are dropped from the end of the list", () => {
  const whole = 300 + 80 + 90 + 50 + 3 * GAP;
  const others: [Kind, number][] = [["status", 80], ["control", 90], ["key_mode", 50]];
  expect(row(PLAIN, NATURAL, whole + 500)).toEqual([["label", 300], ...others]);
  expect(row(PLAIN, NATURAL, whole)).toEqual([["label", 300], ...others]);
  expect(row(PLAIN, NATURAL, whole - 1)).toEqual([["label", 299], ...others]);
  // The narrowest row that has all four, and the label at its least.
  const all = whole - 300 + LEAST;
  expect(row(PLAIN, NATURAL, all)).toEqual([["label", LEAST], ...others]);
  // One goes, and the label has the room it leaves.
  expect(row(PLAIN, NATURAL, all - 1)).toEqual([["label", LEAST + 50 + GAP - 1], ...others.slice(0, 2)]);
  const two = LEAST + 80 + GAP;
  expect(row(PLAIN, NATURAL, two)).toEqual([["label", LEAST], ["status", 80]]);
  expect(row(PLAIN, NATURAL, two - 1)).toEqual([["label", two - 1]]);
});

test("the label is cut first wherever it is in the list", () => {
  const list: Entry[] = [{ item: "status" }, { item: "label" }, { item: "control" }];
  expect(row(list, NATURAL, 290)).toEqual([["status", 80], ["label", 100], ["control", 90]]);
  // The end goes first, even where it is the label.
  const last: Entry[] = [{ item: "status" }, { item: "control" }, { item: "label" }];
  expect(row(last, NATURAL, 180 + GAP + LEAST - 1)).toEqual([["status", 80], ["control", 90]]);
});

test("a label shorter than the least is never cut for the others", () => {
  const short = { ...NATURAL, label: 20 };
  expect(row(PLAIN.slice(0, 2), short, 110)).toEqual([["label", 20], ["status", 80]]);
  expect(row(PLAIN.slice(0, 2), short, 109)).toEqual([["label", 20]]);
});

test("the first item stays even alone, cut to the row", () => {
  const list: Entry[] = [{ item: "status", width: 200 }, { item: "label" }];
  expect(row(list, NATURAL, 150)).toEqual([["status", 150]]);
  expect(row(PLAIN, NATURAL, 40)).toEqual([["label", 40]]);
  expect(row([], NATURAL, 40)).toEqual([]);
});

test("what is wrong is cut after the label where it takes the rest, and is dropped whole in a list of the user's", () => {
  const texts = { label: 300, error: 400 };
  const taking: Entry[] = [{ item: "label" }, { item: "error", rest: true }];
  expect(row(taking, texts, 710)).toEqual([["label", 300], ["error", 400]]);
  expect(row(taking, texts, 700)).toEqual([["label", 290], ["error", 400]]);
  expect(row(taking, texts, LEAST + GAP + 400)).toEqual([["label", LEAST], ["error", 400]]);
  expect(row(taking, texts, LEAST + GAP + 399)).toEqual([["label", LEAST], ["error", 399]]);
  expect(row(taking, texts, 2 * LEAST + GAP)).toEqual([["label", LEAST], ["error", LEAST]]);
  expect(row(taking, texts, 2 * LEAST + GAP - 1)).toEqual([["label", 2 * LEAST + GAP - 1]]);
  const own: Entry[] = [{ item: "label" }, { item: "error" }];
  expect(row(own, texts, LEAST + GAP + 400)).toEqual([["label", LEAST], ["error", 400]]);
  expect(row(own, texts, LEAST + GAP + 399)).toEqual([["label", 300]]);
});

test("an item with a width keeps exactly that, and goes when it does not fit", () => {
  const list: Entry[] = [{ item: "label", width: 200 }, { item: "status", width: "25%" }, { item: "control" }];
  expect(row(list, NATURAL, 480)).toEqual([["label", 200], ["status", 120], ["control", 90]]);
  expect(row(list, NATURAL, 300)).toEqual([["label", 200], ["status", 75]]);
});
