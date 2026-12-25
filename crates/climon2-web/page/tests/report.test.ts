import { expect, test } from "bun:test";
import { Reports, reported, room, tooSmall } from "../src/report";

test("the size to report is one a session can have, or none", () => {
  const sizes: [number, number, [number, number] | null][] = [
    [120, 40, [120, 40]],
    [5, 3, [5, 3]],
    [4, 3, null],
    [5, 2, null],
    [500, 200, [500, 200]],
    [501, 201, [500, 200]],
    [120, 5000, [120, 200]],
    [5000, 40, [500, 40]],
    // The fit addon's own least size, which it gives where nothing fits.
    [2, 1, null],
    [Number.NaN, 40, null],
    [120, Number.NaN, null],
  ];
  for (const [cols, rows, size] of sizes) {
    expect(room({ cols, rows })).toEqual(size && { columns: size[0], rows: size[1] });
  }
  expect(room(undefined)).toBeNull();
});

test("WTERM-09: less than five columns or three rows is too small, and what was not measured is not", () => {
  const sizes: [number, number, boolean][] = [
    [120, 40, false],
    [5, 3, false],
    [4, 3, true],
    [5, 2, true],
    [2, 1, true],
    [5000, 5000, false],
    [Number.NaN, Number.NaN, false],
  ];
  for (const [cols, rows, small] of sizes) {
    expect(tooSmall({ cols, rows }), `${cols} by ${rows}`).toBe(small);
  }
  expect(tooSmall(undefined)).toBe(false);
});

test("a page with room for a terminal shows as much of its session as nothing covers", () => {
  const seen = { visible: true, focused: false, size: { columns: 80, rows: 24 }, scrolled: true };
  for (const presence of ["viewed", "glanced", "covered"] as const) {
    expect(reported({ ...seen, presence })).toEqual({ ...seen, presence, highlighted: null });
    const none = { ...seen, presence, size: null };
    expect(reported(none)).toEqual({ ...none, presence: "covered", highlighted: null });
  }
});

const VIEWED = { visible: true, focused: true, presence: "viewed", scrolled: false } as const;

test("a report is sent when something of it changed, and only then", () => {
  const sent: unknown[] = [];
  const first = reported({ ...VIEWED, size: null });
  const reports = new Reports(first, (message) => sent.push(JSON.parse(message)));
  reports.now({ ...first });
  expect(sent).toEqual([]);
  const sized = reported({ ...VIEWED, size: { columns: 80, rows: 24 } });
  reports.now(sized);
  reports.now({ ...sized });
  expect(sent).toEqual([{ type: "report", ...sized }]);
  // Back to what it was is news again.
  reports.now(first);
  expect(sent).toEqual([
    { type: "report", ...sized },
    { type: "report", ...first },
  ]);
});

test("wtoast_02: a report can be sent again though nothing of it changed", () => {
  const sent: string[] = [];
  const first = reported({ visible: true, focused: true, presence: "viewed", size: null, scrolled: false });
  const reports = new Reports(first, (message) => sent.push(message));
  reports.now(first);
  expect(sent).toEqual([]);
  reports.again(first);
  expect(sent.map((text) => JSON.parse(text))).toEqual([{ type: "report", ...first }]);
  const other = { ...first, focused: false };
  reports.again(other);
  reports.now(other);
  expect(sent).toHaveLength(2);
});
