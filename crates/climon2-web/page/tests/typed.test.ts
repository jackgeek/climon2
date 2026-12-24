import { expect, test } from "bun:test";
import { KEYS, POINTER, typed } from "../src/typed";

// The protocol's own example is `00 00 00 01 00 6c 73 0d`: "ls" and Enter.
test("input is sent after its restoration number and its kind", () => {
  const keys = Uint8Array.of(0x6c, 0x73, 0x0d);
  expect(typed(1, KEYS, keys)).toEqual(Uint8Array.of(0, 0, 0, 1, 0, 0x6c, 0x73, 0x0d));
  expect(typed(0xfedcba98, POINTER, Uint8Array.of(0xff))).toEqual(
    Uint8Array.of(0xfe, 0xdc, 0xba, 0x98, 1, 0xff),
  );
});
