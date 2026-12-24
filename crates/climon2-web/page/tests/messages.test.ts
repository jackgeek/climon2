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
  expect(JSON.parse(hello(report))).toEqual({
    type: "hello",
    opened: "user",
    session: null,
    notification: null,
    report,
  });
});
