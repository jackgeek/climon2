import { expect, test } from "bun:test";
import { Reports, reported, room } from "../src/report";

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

test("a page with room for a terminal shows its session", () => {
  const seen = { visible: true, focused: false, size: { columns: 80, rows: 24 }, scrolled: true };
  expect(reported(seen)).toEqual({ ...seen, presence: "viewed", highlighted: null });
  const none = { ...seen, size: null };
  expect(reported(none)).toEqual({ ...none, presence: "covered", highlighted: null });
});

test("a report is sent when something of it changed, and only then", () => {
  const sent: unknown[] = [];
  const first = reported({ visible: true, focused: true, size: null, scrolled: false });
  const reports = new Reports(first, (message) => sent.push(JSON.parse(message)));
  reports.now({ ...first });
  expect(sent).toEqual([]);
  const sized = reported({ ...first, size: { columns: 80, rows: 24 } });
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
