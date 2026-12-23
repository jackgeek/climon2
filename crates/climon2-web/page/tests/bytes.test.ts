import { expect, test } from "bun:test";
import { base64url, joined, unbase64url } from "../src/bytes";
import { BASE_POINT, BASE_POINT_TEXT, bytes } from "./keys";

test("bytes are joined in order", () => {
  expect(joined()).toEqual(new Uint8Array());
  expect(joined(bytes("0102"), bytes(""), bytes("ff"))).toEqual(bytes("0102ff"));
});

test("bytes are written as base64url without padding, and read back", () => {
  expect(base64url(BASE_POINT)).toBe(BASE_POINT_TEXT);
  expect(unbase64url(BASE_POINT_TEXT)).toEqual(BASE_POINT);
  // The two characters that differ from base64, and each length of padding.
  for (const [hex, text] of [
    ["", ""],
    ["fb", "-w"],
    ["fbff", "-_8"],
    ["fbffbf", "-_-_"],
    ["fffefdfc", "__79_A"],
  ]) {
    expect(base64url(bytes(hex))).toBe(text);
    expect(unbase64url(text)).toEqual(bytes(hex));
  }
});

test("text that is not base64url is not read", () => {
  for (const text of ["+w", "/w", "-w==", "a b", "é"]) {
    expect(() => unbase64url(text)).toThrow("not base64url");
  }
  // A length that no bytes have.
  expect(() => unbase64url("a")).toThrow();
});
