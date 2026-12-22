import { expect, test } from "bun:test";
import { checked } from "../src/checked";
import { unchecked } from "../src/unchecked";

test("checked", () => {
  expect(checked(2)).toBe("many");
  expect(checked(1)).toBe("few");
});

test("unchecked", () => {
  unchecked(1);
});
