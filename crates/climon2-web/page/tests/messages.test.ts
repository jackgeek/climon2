import { expect, test } from "bun:test";
import { hello } from "../src/messages";

test("a hello has every field of the protocol", () => {
  expect(JSON.parse(hello(true, false))).toEqual({
    type: "hello",
    opened: "user",
    session: null,
    notification: null,
    report: {
      visible: true,
      focused: false,
      presence: "covered",
      size: null,
      scrolled: false,
      highlighted: null,
    },
  });
  expect(JSON.parse(hello(false, true)).report).toMatchObject({ visible: false, focused: true });
});
