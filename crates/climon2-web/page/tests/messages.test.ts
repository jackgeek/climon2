import { expect, test } from "bun:test";
import { type Report, hello } from "../src/messages";

test("a hello has every field of the protocol", () => {
  const report: Report = {
    visible: true,
    focused: false,
    presence: "viewed",
    size: { columns: 120, rows: 40 },
    scrolled: false,
    highlighted: null,
  };
  const rest = { type: "hello", notification: null, report };
  expect(JSON.parse(hello(report))).toEqual({ ...rest, opened: "user", session: null });
  // A page that has shown a web view connects again by itself, and names
  // the session it showed last.
  expect(JSON.parse(hello(report, { session: "1" }))).toEqual({
    ...rest,
    opened: "itself",
    session: "1",
  });
  expect(JSON.parse(hello(report, { session: null }))).toEqual({
    ...rest,
    opened: "itself",
    session: null,
  });
});
