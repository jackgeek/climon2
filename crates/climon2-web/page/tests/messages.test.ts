import { expect, test } from "bun:test";
import { type Report, hello, pageId } from "../src/messages";

test("a hello has every field of the protocol", () => {
  const report: Report = {
    visible: true,
    focused: false,
    presence: "viewed",
    size: { columns: 120, rows: 40 },
    scrolled: false,
    highlighted: null,
  };
  const page = "0123456789abcdef0123456789abcdef";
  const rest = { type: "hello", page, notification: null, report };
  expect(JSON.parse(hello(report, page))).toEqual({ ...rest, opened: "user", session: null });
  // A page that has shown a web view connects again by itself, and names
  // the session it showed last.
  expect(JSON.parse(hello(report, page, { session: "1" }))).toEqual({
    ...rest,
    opened: "itself",
    session: "1",
  });
  expect(JSON.parse(hello(report, page, { session: null }))).toEqual({
    ...rest,
    opened: "itself",
    session: null,
  });
  // One whose user had it connect says no more than one that was opened.
  for (const shown of [undefined, { session: "1" }]) {
    expect(JSON.parse(hello(report, page, shown, true))).toEqual({ ...rest, opened: "user", session: null });
  }
});

test("a page's identifier is 32 hexadecimal digits, and no two pages have the same", () => {
  expect(pageId(Uint8Array.from([0, 1, 15, 16, 255, ...Array(11).fill(0)]))).toBe(`00010f10ff${"0".repeat(22)}`);
  expect(pageId()).toMatch(/^[0-9a-f]{32}$/);
  expect(pageId()).not.toBe(pageId());
});
