import { expect, test } from "bun:test";
import { width } from "../src/faults";

test("a unit test's types are checked, with what it imports", () => {
  expect(width("terminal")).toBe("1"); // fault: TS2345
});
